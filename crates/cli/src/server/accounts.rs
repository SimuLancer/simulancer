//! The server's own accounts: who may sign in, and who has access to which
//! project.
//!
//! They live in `<data>/accounts.json`, readable only by the server's user:
//! a name, whether it's an administrator's and a password's Argon2id hash
//! each; the open sessions, by the hash of their token, so the file signs
//! nobody in; and each project's owner and who else opens its pages.
//! `simulancer
//! reset-password` writes the same file while the server runs, so every read
//! checks whether it changed and every change happens under a lock file.
//!
//! The first account is an administrator's, made on the sign-in page with a
//! code from the server's log, so nobody else on the network makes it first.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use argon2::password_hash::PasswordHasher;
use argon2::password_hash::phc::PasswordHash;
use argon2::{Algorithm, Argon2, Block, Params, Version};
use axum::http::StatusCode;
use blake2::{Blake2s256, Digest};
use clap::Args;
use serde::{Deserialize, Serialize};

use crate::server::access::May;

const FORMAT: &str = "simulancer-accounts/1";
/// How long a sign-in lasts.
pub const SESSION_DAYS: u64 = 30;
/// Sessions kept per account, the newest: a script that signs in every time
/// it runs doesn't grow the file forever.
const MOST_SESSIONS: usize = 50;
const SHORTEST_PASSWORD: usize = 10;
const LONGEST_PASSWORD: usize = 200;
const LONGEST_NAME: usize = 64;
/// Wrong passwords for one name from one address before it has to wait, and
/// how long it waits between tries from then on.
const FREE_TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(30);
const FORGET_TRIES: Duration = Duration::from_secs(15 * 60);
const MOST_TRIES_KEPT: usize = 10_000;

/// Why a request about accounts wasn't done.
#[derive(Debug)]
pub struct Refused(pub StatusCode, pub String);

fn refused<T>(status: StatusCode, message: impl Into<String>) -> Result<T, Refused> {
    Err(Refused(status, message.into()))
}

fn broken(message: impl Into<String>) -> Refused {
    Refused(StatusCode::INTERNAL_SERVER_ERROR, message.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Opens every project, and manages the accounts.
    Admin,
    /// Opens the projects they made and those opened to them.
    User,
}

/// Who opens a project. One without an owner, made before the accounts or by
/// an account that's gone, is the administrators' to give.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Access {
    owner: Option<String>,
    modeling: Vec<String>,
    simulation: Vec<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    name: String,
    role: Role,
    /// The Argon2id hash, with its salt and settings.
    password: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    /// The hash of the token the browser has.
    token: String,
    name: String,
    /// Seconds since 1970.
    expires: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Book {
    format: String,
    /// Names this server's cookie: browsers send a cookie to every port of a
    /// machine, so two servers on it would sign each other out.
    id: String,
    accounts: Vec<Account>,
    sessions: Vec<Session>,
    projects: BTreeMap<String, Access>,
}

impl Book {
    fn account(&self, name: &str) -> Option<usize> {
        let name = name.to_lowercase();
        self.accounts
            .iter()
            .position(|a| a.name.to_lowercase() == name)
    }

    fn known(&self, name: &str) -> Result<usize, Refused> {
        self.account(name).ok_or_else(|| {
            Refused(
                StatusCode::NOT_FOUND,
                format!("there's no account called `{name}`"),
            )
        })
    }

    fn sign_out(&mut self, name: &str) {
        self.sessions.retain(|s| s.name != name);
    }

    /// Someone has to be left to manage the accounts.
    fn keep_an_admin(&self) -> Result<(), Refused> {
        if self.accounts.iter().any(|a| a.role == Role::Admin) {
            return Ok(());
        }
        refused(
            StatusCode::CONFLICT,
            "this is the only administrator: make someone else one first",
        )
    }
}

/// Whoever a request comes from, once signed in.
#[derive(Clone)]
pub struct Person {
    pub name: String,
    pub admin: bool,
    /// The session's token, hashed.
    session: String,
    /// The accounts as they were when the request came.
    book: Arc<Book>,
}

impl Person {
    pub fn may(&self, project: &str) -> May {
        if self.admin {
            return May::ALL;
        }
        let access = self.book.projects.get(project);
        if access.is_some_and(|a| a.owner.as_ref() == Some(&self.name)) {
            return May::ALL;
        }
        May {
            modeling: access.is_some_and(|a| a.modeling.contains(&self.name)),
            simulation: access.is_some_and(|a| a.simulation.contains(&self.name)),
            manage: false,
        }
    }
}

/// Who opens a project, as its owner sees it and sends it back.
#[derive(Debug, Serialize, Deserialize)]
pub struct Sharing {
    pub owner: Option<String>,
    /// Everyone but the owner and the administrators, who open it anyway.
    pub people: Vec<Shared>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Shared {
    pub name: String,
    #[serde(default)]
    pub modeling: bool,
    #[serde(default)]
    pub simulation: bool,
}

/// Someone who just signed in, with the token for their browser.
#[derive(Debug)]
pub struct Welcome {
    pub name: String,
    pub role: Role,
    pub token: String,
}

/// An account as the Account page lists it.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub name: String,
    pub role: Role,
}

/// The accounts file, read again when it changes.
struct Store {
    file: PathBuf,
    read: Mutex<Option<(Stamp, Arc<Book>)>>,
}

type Stamp = (Option<SystemTime>, u64);

impl Store {
    fn new(data: &Path) -> Self {
        Store {
            file: data.join("accounts.json"),
            read: Mutex::new(None),
        }
    }

    fn book(&self) -> Result<Arc<Book>, String> {
        let mut read = self.read.lock().expect("accounts lock");
        let fail = |e: std::io::Error| format!("can't read {}: {e}", self.file.display());
        let meta = fs::metadata(&self.file).map_err(fail)?;
        let stamp = (meta.modified().ok(), meta.len());
        if let Some((last, book)) = &*read
            && *last == stamp
        {
            return Ok(Arc::clone(book));
        }
        let text = fs::read_to_string(&self.file).map_err(fail)?;
        let book: Book = serde_json::from_str(&text)
            .map_err(|e| format!("can't read {}: {e}", self.file.display()))?;
        if book.format != FORMAT {
            return Err(format!(
                "{}: unsupported format `{}` (this version reads `{FORMAT}`)",
                self.file.display(),
                book.format
            ));
        }
        let book = Arc::new(book);
        *read = Some((stamp, Arc::clone(&book)));
        Ok(book)
    }

    /// Changes the accounts, one change at a time, also between the server
    /// and `reset-password`. Nothing is written when `change` refuses.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut Book) -> Result<T, Refused>,
    ) -> Result<T, Refused> {
        let fail = |e: std::io::Error| broken(format!("can't save {}: {e}", self.file.display()));
        let lock = private()
            .create(true)
            .truncate(false)
            .open(self.file.with_extension("lock"))
            .map_err(fail)?;
        lock.lock().map_err(fail)?;
        let mut book = (*self.book().map_err(broken)?).clone();
        let answer = change(&mut book)?;
        self.write(&book).map_err(fail)?;
        *self.read.lock().expect("accounts lock") = None;
        Ok(answer)
    }

    fn write(&self, book: &Book) -> std::io::Result<()> {
        let temp = self.file.with_extension("tmp");
        let text = serde_json::to_string_pretty(book).map_err(std::io::Error::other)?;
        // A leftover could belong to someone else or be open to others.
        let _ = fs::remove_file(&temp);
        let mut file: File = private().create_new(true).open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        // `sudo simulancer reset-password` mustn't take the file from the
        // user the server runs as.
        #[cfg(unix)]
        if let Ok(old) = fs::metadata(&self.file) {
            use std::os::unix::fs::MetadataExt;
            let new = file.metadata()?;
            if (old.uid(), old.gid()) != (new.uid(), new.gid()) {
                std::os::unix::fs::chown(&temp, Some(old.uid()), Some(old.gid()))?;
            }
        }
        // Write then rename, so a crash never leaves half a file.
        fs::rename(&temp, &self.file)
    }
}

/// Opens files only their owner can read.
fn private() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

struct Tries {
    count: u32,
    last: Instant,
}

/// The server's sign-in: its accounts, and the guard against guessing.
pub struct Accounts {
    store: Store,
    /// What makes the first account, while there's none.
    code: Mutex<Option<String>>,
    tries: Mutex<HashMap<(String, Option<IpAddr>), Tries>>,
    /// What an unknown name's password is checked against, so it takes as
    /// long as a known one's.
    nobody: String,
    /// The 19 MB a check works in, kept: taking and giving them back at each
    /// one leaves hundreds of MB with the server when many come.
    memory: Mutex<Vec<Block>>,
}

impl Accounts {
    /// Opens a data folder's accounts; a new one has none yet.
    pub fn open(data: &Path) -> Result<Self, String> {
        let store = Store::new(data);
        if !store.file.exists() {
            let book = Book {
                format: FORMAT.into(),
                id: hex(&random::<4>()),
                accounts: Vec::new(),
                sessions: Vec::new(),
                projects: BTreeMap::new(),
            };
            store
                .write(&book)
                .map_err(|e| format!("can't write {}: {e}", store.file.display()))?;
        }
        let first = store.book()?.accounts.is_empty();
        Ok(Accounts {
            store,
            code: Mutex::new(first.then(|| words(3))),
            tries: Mutex::new(HashMap::new()),
            nobody: hash_password(&words(4)).map_err(|r| r.1)?,
            memory: Mutex::new(Vec::new()),
        })
    }

    /// The code that makes the first account, while there's none.
    pub fn code(&self) -> Option<String> {
        self.code.lock().expect("code lock").clone()
    }

    /// Whether the server still waits for its first account.
    pub fn is_new(&self) -> Result<bool, Refused> {
        Ok(self.store.book().map_err(broken)?.accounts.is_empty())
    }

    pub fn cookie(&self) -> Result<String, Refused> {
        let book = self.store.book().map_err(broken)?;
        Ok(format!("simulancer_{}", book.id))
    }

    /// Makes the first account, an administrator's, and signs it in.
    pub fn first(
        &self,
        code: &str,
        name: &str,
        password: &str,
        from: Option<IpAddr>,
    ) -> Result<Welcome, Refused> {
        // Names can't be empty, so the code has tries of its own.
        self.try_once("", from)?;
        let right = self
            .code()
            .is_some_and(|c| digest(&c) == digest(&typed(code)));
        if !right {
            return refused(
                StatusCode::FORBIDDEN,
                "that isn't the code: the server prints it in its log when it starts",
            );
        }
        self.forgive("", from);
        let name = check_name(name)?;
        check_password(password, name)?;
        let hash = hash_password(password)?;
        let signed_in = self.store.change(|book| {
            if !book.accounts.is_empty() {
                return refused(
                    StatusCode::CONFLICT,
                    "this server already has an administrator: sign in, or ask them for an account",
                );
            }
            book.accounts.push(Account {
                name: name.into(),
                role: Role::Admin,
                password: hash,
            });
            Ok(open_session(book, 0))
        })?;
        *self.code.lock().expect("code lock") = None;
        Ok(signed_in)
    }

    /// Signs someone in.
    pub fn sign_in(
        &self,
        name: &str,
        password: &str,
        from: Option<IpAddr>,
    ) -> Result<Welcome, Refused> {
        let name = name.trim();
        self.try_once(name, from)?;
        let book = self.store.book().map_err(broken)?;
        let account = book.account(name).map(|i| &book.accounts[i]);
        let hash = account.map_or(&self.nobody, |a| &a.password);
        let right = self.password_is(password, hash);
        let Some(account) = account.filter(|_| right) else {
            return refused(StatusCode::UNAUTHORIZED, "wrong name or password");
        };
        self.forgive(name, from);
        self.store.change(|book| {
            // Removed, or given another password, since it was checked.
            match book.account(&account.name) {
                Some(i) if book.accounts[i].password == account.password => {
                    Ok(open_session(book, i))
                }
                _ => refused(StatusCode::UNAUTHORIZED, "wrong name or password"),
            }
        })
    }

    /// Who a browser's token belongs to, if it's still good.
    pub fn who(&self, token: &str) -> Result<Option<Person>, Refused> {
        let book = self.store.book().map_err(broken)?;
        let token = digest(token);
        let session = book
            .sessions
            .iter()
            .find(|s| s.token == token && s.expires > now());
        Ok(session.and_then(|s| {
            let account = book.accounts.iter().find(|a| a.name == s.name)?;
            Some(Person {
                name: account.name.clone(),
                admin: account.role == Role::Admin,
                session: token,
                book: Arc::clone(&book),
            })
        }))
    }

    pub fn sign_out(&self, who: &Person) -> Result<(), Refused> {
        self.store.change(|book| {
            book.sessions.retain(|s| s.token != who.session);
            Ok(())
        })
    }

    /// Changes one's own password, and signs out one's other browsers.
    pub fn change_password(
        &self,
        who: &Person,
        current: &str,
        new: &str,
        from: Option<IpAddr>,
    ) -> Result<(), Refused> {
        self.try_once(&who.name, from)?;
        let book = self.store.book().map_err(broken)?;
        let checked = book.accounts[book.known(&who.name)?].password.clone();
        if !self.password_is(current, &checked) {
            return refused(
                StatusCode::FORBIDDEN,
                "the current password isn't right, so it wasn't changed",
            );
        }
        self.forgive(&who.name, from);
        check_password(new, &who.name)?;
        let hash = hash_password(new)?;
        self.store.change(|book| {
            let i = book.known(&who.name)?;
            if book.accounts[i].password != checked {
                return refused(
                    StatusCode::CONFLICT,
                    "the password was changed by someone else in the meantime",
                );
            }
            book.accounts[i].password = hash;
            book.sessions
                .retain(|s| s.name != who.name || s.token == who.session);
            Ok(())
        })
    }

    // --- what administrators do ---------------------------------------------

    pub fn list(&self) -> Result<Vec<Listed>, Refused> {
        let book = self.store.book().map_err(broken)?;
        let mut all: Vec<Listed> = book
            .accounts
            .iter()
            .map(|a| Listed {
                name: a.name.clone(),
                role: a.role,
            })
            .collect();
        all.sort_by_key(|a| a.name.to_lowercase());
        Ok(all)
    }

    /// Adds an account, and gives its first password.
    pub fn add(&self, name: &str, role: Role) -> Result<String, Refused> {
        let name = check_name(name)?;
        let password = words(4);
        let hash = hash_password(&password)?;
        self.store.change(|book| {
            if book.account(name).is_some() {
                return refused(
                    StatusCode::CONFLICT,
                    format!("there's already an account called `{name}`"),
                );
            }
            book.accounts.push(Account {
                name: name.into(),
                role,
                password: hash,
            });
            Ok(password)
        })
    }

    pub fn set_role(&self, name: &str, role: Role) -> Result<(), Refused> {
        self.store.change(|book| {
            let i = book.known(name)?;
            book.accounts[i].role = role;
            book.keep_an_admin()
        })
    }

    pub fn remove(&self, name: &str) -> Result<(), Refused> {
        self.store.change(|book| {
            let i = book.known(name)?;
            let gone = book.accounts.remove(i).name;
            book.sign_out(&gone);
            // Or a later account by that name would open their projects.
            for access in book.projects.values_mut() {
                access.owner.take_if(|o| *o == gone);
                access.modeling.retain(|n| *n != gone);
                access.simulation.retain(|n| *n != gone);
            }
            book.keep_an_admin()
        })
    }

    /// Gives an account a new password, and signs it out everywhere.
    pub fn reset(&self, name: &str) -> Result<String, Refused> {
        reset(&self.store, name)
    }

    fn password_is(&self, password: &str, hash: &str) -> bool {
        if password.chars().count() > LONGEST_PASSWORD {
            return false;
        }
        let mut memory = self.memory.lock().expect("memory lock");
        check(password, hash, &mut memory).unwrap_or(false)
    }

    // --- who opens which project ----------------------------------------------

    /// Gives a new project to who made it, and to nobody else yet.
    pub fn own(&self, project: &str, name: &str) -> Result<(), Refused> {
        self.store.change(|book| {
            let access = Access {
                owner: Some(name.into()),
                ..Access::default()
            };
            book.projects.insert(project.into(), access);
            Ok(())
        })
    }

    pub fn forget_project(&self, project: &str) -> Result<(), Refused> {
        self.store.change(|book| {
            book.projects.remove(project);
            Ok(())
        })
    }

    pub fn sharing(&self, project: &str) -> Result<Sharing, Refused> {
        let book = self.store.book().map_err(broken)?;
        let access = book.projects.get(project).cloned().unwrap_or_default();
        let mut people: Vec<Shared> = book
            .accounts
            .iter()
            .filter(|a| a.role == Role::User && access.owner.as_ref() != Some(&a.name))
            .map(|a| Shared {
                name: a.name.clone(),
                modeling: access.modeling.contains(&a.name),
                simulation: access.simulation.contains(&a.name),
            })
            .collect();
        people.sort_by_key(|p| p.name.to_lowercase());
        Ok(Sharing {
            owner: access.owner,
            people,
        })
    }

    /// Opens a project's pages to the people given, and closes them to
    /// everyone else. Only an administrator gives it another owner.
    pub fn share(&self, project: &str, by: &Person, new: &Sharing) -> Result<(), Refused> {
        self.store.change(|book| {
            let known = |name: &str| book.known(name).map(|i| book.accounts[i].name.clone());
            let owner = new.owner.as_deref().map(known).transpose()?;
            let before = book.projects.get(project).and_then(|a| a.owner.clone());
            if owner != before && !by.admin {
                return refused(
                    StatusCode::FORBIDDEN,
                    "only an administrator gives a project another owner",
                );
            }
            let mut access = Access {
                owner,
                ..Access::default()
            };
            for person in &new.people {
                let name = known(&person.name)?;
                if access.owner.as_ref() == Some(&name) {
                    continue;
                }
                if person.modeling && !access.modeling.contains(&name) {
                    access.modeling.push(name.clone());
                }
                if person.simulation && !access.simulation.contains(&name) {
                    access.simulation.push(name);
                }
            }
            book.projects.insert(project.into(), access);
            Ok(())
        })
    }

    // --- guessing -------------------------------------------------------------

    /// Counts a try before it's checked, so many at once don't all get one.
    fn try_once(&self, name: &str, from: Option<IpAddr>) -> Result<(), Refused> {
        let mut tries = self.tries.lock().expect("tries lock");
        tries.retain(|_, t| t.last.elapsed() < FORGET_TRIES);
        let key = tried(name, from);
        if !tries.contains_key(&key) && tries.len() >= MOST_TRIES_KEPT {
            let oldest = tries.iter().min_by_key(|(_, t)| t.last);
            if let Some(oldest) = oldest.map(|(k, _)| k.clone()) {
                tries.remove(&oldest);
            }
        }
        let t = tries.entry(key).or_insert(Tries {
            count: 0,
            last: Instant::now(),
        });
        if t.count >= FREE_TRIES && t.last.elapsed() < WAIT {
            let left = (WAIT - t.last.elapsed()).as_secs() + 1;
            return refused(
                StatusCode::TOO_MANY_REQUESTS,
                format!("too many wrong tries: wait {left} s and try again"),
            );
        }
        t.count += 1;
        t.last = Instant::now();
        Ok(())
    }

    fn forgive(&self, name: &str, from: Option<IpAddr>) {
        let mut tries = self.tries.lock().expect("tries lock");
        tries.remove(&tried(name, from));
    }
}

/// Tries are counted by name and address. An IPv6 machine has as many
/// addresses as it wants in its network, so the network counts.
fn tried(name: &str, from: Option<IpAddr>) -> (String, Option<IpAddr>) {
    let from = from.map(|ip| match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((v6.to_bits() >> 64 << 64).into()),
        v4 => v4,
    });
    let name = name.chars().take(LONGEST_NAME + 1).collect::<String>();
    (name.to_lowercase(), from)
}

fn reset(store: &Store, name: &str) -> Result<String, Refused> {
    let password = words(4);
    let hash = hash_password(&password)?;
    store.change(|book| {
        let i = book.known(name)?;
        book.accounts[i].password = hash;
        let name = book.accounts[i].name.clone();
        book.sign_out(&name);
        Ok(password)
    })
}

fn open_session(book: &mut Book, account: usize) -> Welcome {
    let token = hex(&random::<32>());
    let Account { name, role, .. } = book.accounts[account].clone();
    let now = now();
    book.sessions.retain(|s| s.expires > now);
    book.sessions.push(Session {
        token: digest(&token),
        name: name.clone(),
        expires: now + SESSION_DAYS * 24 * 3600,
    });
    let mut extra = book.sessions.iter().filter(|s| s.name == name).count();
    book.sessions.retain(|s| {
        let drop = s.name == name && extra > MOST_SESSIONS;
        extra -= usize::from(drop);
        !drop
    });
    Welcome { name, role, token }
}

fn check_name(name: &str) -> Result<&str, Refused> {
    let name = name.trim();
    let fine = name.starts_with(char::is_alphanumeric)
        && name.chars().count() <= LONGEST_NAME
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '@'));
    if fine {
        return Ok(name);
    }
    refused(
        StatusCode::BAD_REQUEST,
        format!(
            "a name takes letters, digits, `.`, `_`, `-` and `@`, starts with a letter or a digit and has at most {LONGEST_NAME} characters"
        ),
    )
}

fn check_password(password: &str, name: &str) -> Result<(), Refused> {
    let length = password.chars().count();
    if length < SHORTEST_PASSWORD {
        return refused(
            StatusCode::BAD_REQUEST,
            format!("a password needs at least {SHORTEST_PASSWORD} characters"),
        );
    }
    if length > LONGEST_PASSWORD {
        return refused(
            StatusCode::BAD_REQUEST,
            format!("a password has at most {LONGEST_PASSWORD} characters"),
        );
    }
    if password.to_lowercase() == name.to_lowercase() {
        return refused(
            StatusCode::BAD_REQUEST,
            "the password can't be the name itself",
        );
    }
    Ok(())
}

fn hash_password(password: &str) -> Result<String, Refused> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| broken(format!("can't hash the password: {e}")))
}

/// Whether a password gives a hash; `None` if the hash can't be read.
fn check(password: &str, hash: &str, memory: &mut Vec<Block>) -> Option<bool> {
    let hash = PasswordHash::new(hash).ok()?;
    let (salt, expected) = (hash.salt.as_ref()?, hash.hash.as_ref()?);
    let algorithm = Algorithm::try_from(hash.algorithm.as_str()).ok()?;
    let version = Version::try_from(hash.version?).ok()?;
    let params = Params::try_from(&hash).ok()?;
    if memory.len() < params.block_count() {
        memory.resize(params.block_count(), Block::default());
    }
    let mut found = vec![0; expected.as_bytes().len()];
    Argon2::new(algorithm, version, params)
        .hash_password_into_with_memory(password.as_bytes(), salt.as_ref(), &mut found, memory)
        .ok()?;
    // Compared by their hashes, so the time it takes tells nothing.
    Some(Blake2s256::digest(&found) == Blake2s256::digest(expected.as_bytes()))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(text: &str) -> String {
    hex(&Blake2s256::digest(text.as_bytes()))
}

/// Groups of four letters and digits that aren't mistaken for each other,
/// 20 random bits a group.
fn words(groups: usize) -> String {
    const LETTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let group = || -> String {
        random::<4>()
            .iter()
            .map(|b| char::from(LETTERS[usize::from(b % 32)]))
            .collect()
    };
    (0..groups).map(|_| group()).collect::<Vec<_>>().join("-")
}

/// A code as `words` writes it, however it was typed.
fn typed(code: &str) -> String {
    let code: Vec<char> = code
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect();
    code.chunks(4)
        .map(|c| c.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("-")
}

#[derive(Args)]
pub struct ResetPasswordArgs {
    /// The account's name.
    name: String,
    /// The server's data folder.
    #[arg(long, default_value = "data")]
    data: PathBuf,
}

/// `simulancer reset-password`: for an administrator who lost theirs.
pub fn reset_password(args: &ResetPasswordArgs) -> Result<(), String> {
    let store = Store::new(&args.data);
    if !store.file.exists() {
        return Err(format!(
            "{} has no accounts: give the server's data folder with --data",
            args.data.display()
        ));
    }
    let password = reset(&store, &args.name).map_err(|Refused(status, message)| {
        let names: Vec<String> = match store.book() {
            Ok(book) if status == StatusCode::NOT_FOUND => {
                book.accounts.iter().map(|a| a.name.clone()).collect()
            }
            _ => return message,
        };
        if names.is_empty() {
            return "there are no accounts yet: open the server's page to make the first".into();
        }
        format!("{message} (there are: {})", names.join(", "))
    })?;
    println!("New password for {}: {password}", args.name);
    println!("Its browsers were signed out. Change it on the Account page after signing in.");
    Ok(())
}

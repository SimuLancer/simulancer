//! Signing in: the HTTP side of the server's own accounts (`accounts`).
//!
//! A browser that signs in gets a session cookie its scripts can't read.
//! Every request without a good one is sent to the sign-in page, or answered
//! with a 401 if it's for the API; what's open to all is listed in
//! `open_to_all`, so a page or a route added later is closed until said
//! otherwise.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::extract::{ConnectInfo, DefaultBodyLimit, Path as UrlPath, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post, put};
use axum::{Extension, Json, Router};
use clap::ValueEnum;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::Semaphore;

use crate::server::AppState;
use crate::server::access::Viewer;
use crate::server::accounts::{Accounts, Person, Refused, Role, SESSION_DAYS, Sharing, Welcome};
use crate::server::errors::error;
use crate::server::pages::is_asset;

/// `serve --login`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LoginMode {
    Auto,
    Always,
    Never,
}

impl LoginMode {
    /// Whether people sign in here, given where the server listens and
    /// whether the proxy already says who's who.
    pub fn on(self, host: IpAddr, role_header: bool) -> Result<bool, String> {
        match self {
            LoginMode::Always if role_header => Err(
                "--login always and --role-header don't go together: either this server signs people in, or the proxy does".into(),
            ),
            LoginMode::Always => Ok(true),
            LoginMode::Never => Ok(false),
            LoginMode::Auto => Ok(!role_header && !host.to_canonical().is_loopback()),
        }
    }
}

/// The accounts, and whose turn it is: passwords are checked one at a time,
/// since each check takes 19 MB and some 20 ms of a core, on purpose.
pub struct Login {
    accounts: Arc<Accounts>,
    turn: Semaphore,
}

impl Login {
    pub fn new(accounts: Accounts) -> Self {
        Login {
            accounts: Arc::new(accounts),
            turn: Semaphore::new(1),
        }
    }

    pub fn accounts(&self) -> &Accounts {
        &self.accounts
    }

    /// Who sent a request, by its session cookie.
    pub fn who(&self, headers: &HeaderMap) -> Result<Option<Person>, Refused> {
        let name = self.accounts.cookie()?;
        for cookie in headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
        {
            if let Some((key, token)) = cookie.trim().split_once('=')
                && key == name
                && let Some(who) = self.accounts.who(token)?
            {
                return Ok(Some(who));
            }
        }
        Ok(None)
    }

    /// Runs work that hashes passwords or writes the file off the threads
    /// that answer requests, one at a time.
    async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Accounts) -> Result<T, Refused> + Send + 'static,
    ) -> Result<T, Refused> {
        let _turn = self.turn.acquire().await.expect("never closed");
        let accounts = Arc::clone(&self.accounts);
        tokio::task::spawn_blocking(move || work(&accounts))
            .await
            .unwrap_or_else(|_| {
                Err(Refused(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "something went wrong with the accounts: see the server's log".into(),
                ))
            })
    }
}

impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        error(self.0, self.1)
    }
}

/// What answers without signing in: the sign-in page with its styles and
/// scripts, signing in itself, and the health check for monitors.
pub fn open_to_all(method: &Method, path: &str) -> bool {
    match *method {
        Method::GET | Method::HEAD => {
            matches!(path, "/login" | "/api/v1/login" | "/api/v1/health") || is_asset(path)
        }
        Method::POST => matches!(path, "/api/v1/login" | "/api/v1/setup"),
        _ => false,
    }
}

/// The answer to a request from nobody known: pages go to the sign-in page,
/// which comes back to them, and the API says so.
pub fn sign_in_first(uri: &Uri) -> Response {
    let path = uri.path();
    if path.starts_with("/api/") {
        return error(
            StatusCode::UNAUTHORIZED,
            "you're not signed in: sign in on another tab, and what you haven't saved here stays",
        );
    }
    // Relative, since the server may be under a path of the proxy's.
    let page = path.trim_start_matches('/');
    let up = "../".repeat(path.matches('/').count().saturating_sub(1));
    let mut to = format!("{up}login");
    if !page.is_empty() {
        let query = uri.query().map_or(String::new(), |q| format!("?{q}"));
        to += "?next=";
        for b in format!("{page}{query}").bytes() {
            if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
                to.push(char::from(b));
            } else {
                to += &format!("%{b:02X}");
            }
        }
    }
    (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
}

pub fn routes() -> Router<Arc<AppState>> {
    Router::new()
        .route("/api/v1/login", get(state_of_login).post(sign_in))
        .route("/api/v1/setup", post(set_up))
        .route("/api/v1/logout", post(sign_out))
        .route("/api/v1/password", put(change_password))
        .route("/api/v1/accounts", get(list).post(add))
        .route("/api/v1/accounts/{name}", patch(change_role).delete(remove))
        .route("/api/v1/accounts/{name}/password", post(reset))
        .route("/api/v1/projects/{id}/access", get(sharing).put(share))
        // Anyone can send some of these, and they're all short.
        .layer(DefaultBodyLimit::max(64 * 1024))
}

fn login(state: &AppState) -> Result<Arc<Login>, Refused> {
    state.login().ok_or_else(|| {
        Refused(
            StatusCode::NOT_FOUND,
            "this server has no accounts: whoever reaches it can use it".into(),
        )
    })
}

/// The accounts, for an administrator's request only.
fn managed(state: &AppState, viewer: &Viewer) -> Result<Arc<Login>, Refused> {
    let login = login(state)?;
    if viewer.person().is_some_and(|p| p.admin) {
        return Ok(login);
    }
    Err(Refused(
        StatusCode::FORBIDDEN,
        "this needs an administrator".into(),
    ))
}

/// The cookie that signs a browser in, or out with an empty token. Only sent
/// over HTTPS if the page came that way: the proxy says so.
fn cookie(login: &Login, headers: &HeaderMap, token: &str) -> Result<String, Refused> {
    let https = headers
        .get("x-forwarded-proto")
        .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"https"));
    let age = if token.is_empty() {
        0
    } else {
        SESSION_DAYS * 24 * 3600
    };
    Ok(format!(
        "{}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={age}{}",
        login.accounts.cookie()?,
        if https { "; Secure" } else { "" }
    ))
}

fn welcome(login: &Login, headers: &HeaderMap, who: Welcome) -> Result<Response, Refused> {
    let cookie = cookie(login, headers, &who.token)?;
    let who = json!({ "name": who.name, "role": who.role });
    Ok(([(header::SET_COOKIE, cookie)], Json(who)).into_response())
}

type From = Option<Extension<ConnectInfo<SocketAddr>>>;

fn address(from: From) -> Option<IpAddr> {
    from.map(|Extension(ConnectInfo(a))| a.ip())
}

/// What the sign-in page shows: the first account's form, or signing in.
async fn state_of_login(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Result<Response, Refused> {
    let Some(login) = state.login() else {
        return Ok(
            Json(json!({ "login": false, "setup": false, "signed_in": true })).into_response(),
        );
    };
    Ok(Json(json!({
        "login": true,
        "setup": login.accounts.is_new()?,
        "signed_in": login.who(&headers)?.is_some(),
    }))
    .into_response())
}

#[derive(Deserialize)]
struct Credentials {
    name: String,
    password: String,
}

async fn sign_in(
    State(state): State<Arc<AppState>>,
    from: From,
    headers: HeaderMap,
    Json(c): Json<Credentials>,
) -> Result<Response, Refused> {
    let login = login(&state)?;
    let from = address(from);
    let signed_in = login
        .work(move |a| a.sign_in(&c.name, &c.password, from))
        .await?;
    welcome(&login, &headers, signed_in)
}

#[derive(Deserialize)]
struct FirstAccount {
    code: String,
    name: String,
    password: String,
}

async fn set_up(
    State(state): State<Arc<AppState>>,
    from: From,
    headers: HeaderMap,
    Json(f): Json<FirstAccount>,
) -> Result<Response, Refused> {
    let login = login(&state)?;
    let from = address(from);
    let signed_in = login
        .work(move |a| a.first(&f.code, &f.name, &f.password, from))
        .await?;
    welcome(&login, &headers, signed_in)
}

async fn sign_out(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    headers: HeaderMap,
) -> Result<Response, Refused> {
    let login = login(&state)?;
    if let Viewer::Person(who) = viewer {
        login.work(move |a| a.sign_out(&who)).await?;
    }
    let cookie = cookie(&login, &headers, "")?;
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[derive(Deserialize)]
struct NewPassword {
    current: String,
    new: String,
}

async fn change_password(
    State(state): State<Arc<AppState>>,
    from: From,
    Extension(viewer): Extension<Viewer>,
    Json(p): Json<NewPassword>,
) -> Result<StatusCode, Refused> {
    let login = login(&state)?;
    let Viewer::Person(who) = viewer else {
        return Err(Refused(StatusCode::UNAUTHORIZED, "sign in first".into()));
    };
    let from = address(from);
    login
        .work(move |a| a.change_password(&who, &p.current, &p.new, from))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
) -> Result<Response, Refused> {
    let login = managed(&state, &viewer)?;
    Ok(Json(json!({ "accounts": login.accounts.list()? })).into_response())
}

#[derive(Deserialize)]
struct NewAccount {
    name: String,
    role: Role,
}

async fn add(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    Json(new): Json<NewAccount>,
) -> Result<Response, Refused> {
    let login = managed(&state, &viewer)?;
    let name = new.name.trim().to_string();
    let password = login.work(move |a| a.add(&new.name, new.role)).await?;
    let made = json!({ "name": name, "role": new.role, "password": password });
    Ok((StatusCode::CREATED, Json(made)).into_response())
}

#[derive(Deserialize)]
struct NewRole {
    role: Role,
}

async fn change_role(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    UrlPath(name): UrlPath<String>,
    Json(new): Json<NewRole>,
) -> Result<StatusCode, Refused> {
    let login = managed(&state, &viewer)?;
    login.work(move |a| a.set_role(&name, new.role)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn remove(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    UrlPath(name): UrlPath<String>,
) -> Result<StatusCode, Refused> {
    let login = managed(&state, &viewer)?;
    login.work(move |a| a.remove(&name)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reset(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    UrlPath(name): UrlPath<String>,
) -> Result<Response, Refused> {
    let login = managed(&state, &viewer)?;
    let password = login.work(move |a| a.reset(&name)).await?;
    Ok(Json(json!({ "password": password })).into_response())
}

/// Who opens a project, for who manages it (see `access::need`).
async fn sharing(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Response, Refused> {
    let login = login(&state)?;
    known(&state, &id)?;
    Ok(Json(login.accounts.sharing(&id)?).into_response())
}

async fn share(
    State(state): State<Arc<AppState>>,
    Extension(viewer): Extension<Viewer>,
    UrlPath(id): UrlPath<String>,
    Json(new): Json<Sharing>,
) -> Result<Response, Refused> {
    let login = login(&state)?;
    let Viewer::Person(by) = viewer else {
        return Err(Refused(StatusCode::UNAUTHORIZED, "sign in first".into()));
    };
    known(&state, &id)?;
    let project = id.clone();
    login.work(move |a| a.share(&project, &by, &new)).await?;
    Ok(Json(login.accounts.sharing(&id)?).into_response())
}

fn known(state: &AppState, project: &str) -> Result<(), Refused> {
    state
        .project_exists(project)
        .map_err(|e| Refused(StatusCode::NOT_FOUND, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::Projects;
    use crate::projects::scenarios::Scenarios;
    use crate::server::router;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use serde_json::Value;
    use std::fs;
    use std::path::{Path, PathBuf};
    use tower::ServiceExt;

    const PASSWORD: &str = "correct horse";

    fn folder(name: &str) -> PathBuf {
        let root =
            std::env::temp_dir().join(format!("simulancer-login-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        root
    }

    /// A server with accounts over a data folder, and its first account's code.
    fn serve(root: &Path) -> (Router, Option<String>) {
        let accounts = Accounts::open(root).unwrap();
        let code = accounts.code();
        let state = AppState::start(
            Projects::new(root.join("projects")),
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        )
        .with_login(Some(Login::new(accounts)));
        (router(state), code)
    }

    /// Sends a request with a cookie: its status, headers and body.
    async fn send(
        app: &Router,
        cookie: &str,
        method: &str,
        uri: &str,
        body: Value,
    ) -> (StatusCode, HeaderMap, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::COOKIE, format!("theme=dark; {cookie}"))
            .body(match body {
                Value::Null => Body::empty(),
                body => Body::from(body.to_string()),
            })
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        (status, headers, body)
    }

    fn cookie_of(headers: &HeaderMap) -> String {
        let set = headers[header::SET_COOKIE].to_str().unwrap();
        assert!(set.contains("; HttpOnly; SameSite=Lax"), "{set}");
        set.split(';').next().unwrap().to_string()
    }

    async fn sign_in(app: &Router, name: &str, password: &str) -> Result<String, StatusCode> {
        let body = json!({ "name": name, "password": password });
        let (status, headers, _) = send(app, "", "POST", "/api/v1/login", body).await;
        if status == StatusCode::OK {
            Ok(cookie_of(&headers))
        } else {
            Err(status)
        }
    }

    /// A server whose administrator is `ana`, signed in.
    async fn with_ana(name: &str) -> (Router, PathBuf, String) {
        let root = folder(name);
        let (app, code) = serve(&root);
        let first = json!({ "code": code.unwrap(), "name": "ana", "password": PASSWORD });
        let (status, headers, body) = send(&app, "", "POST", "/api/v1/setup", first).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!({ "name": "ana", "role": "admin" }));
        (app, root, cookie_of(&headers))
    }

    #[test]
    fn when_people_sign_in() {
        let here: IpAddr = "127.0.0.1".parse().unwrap();
        let all: IpAddr = "0.0.0.0".parse().unwrap();
        assert_eq!(LoginMode::Auto.on(here, false), Ok(false));
        assert_eq!(LoginMode::Auto.on("::1".parse().unwrap(), false), Ok(false));
        assert_eq!(LoginMode::Auto.on(all, false), Ok(true));
        assert_eq!(LoginMode::Auto.on("::".parse().unwrap(), false), Ok(true));
        assert_eq!(LoginMode::Auto.on(all, true), Ok(false));
        assert_eq!(LoginMode::Always.on(here, false), Ok(true));
        assert!(LoginMode::Always.on(here, true).is_err());
        assert_eq!(LoginMode::Never.on(all, false), Ok(false));
    }

    #[tokio::test]
    async fn nothing_answers_a_stranger() {
        let (app, root, _) = with_ana("stranger").await;
        for (method, uri) in [
            ("GET", "/api/v1/me"),
            ("GET", "/api/v1/projects"),
            ("POST", "/api/v1/projects"),
            ("DELETE", "/api/v1/projects/x"),
            ("GET", "/api/v1/runs"),
            ("POST", "/api/v1/runs"),
            ("POST", "/api/v1/fit"),
            ("GET", "/api/v1/accounts"),
            ("POST", "/api/v1/accounts"),
            ("PATCH", "/api/v1/accounts/ana"),
            ("DELETE", "/api/v1/accounts/ana"),
            ("POST", "/api/v1/accounts/ana/password"),
            ("PUT", "/api/v1/password"),
            ("POST", "/api/v1/logout"),
            ("PUT", "/api/v1/login"),
            ("GET", "/api/v1/no-such-thing"),
            ("GET", "/api/v1/health/"),
            ("GET", "/api/v1/%68ealth/../projects"),
        ] {
            let good_name = "simulancer_00000000=0000";
            for cookie in ["", good_name] {
                let (status, _, _) = send(&app, cookie, method, uri, Value::Null).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri}");
            }
        }
        for (uri, to) in [
            ("/", "login"),
            (
                "/simulation?project=a&x=1",
                "login?next=simulation%3Fproject%3Da%26x%3D1",
            ),
            (
                "/docs/objects/servers/",
                "../../../login?next=docs/objects/servers/",
            ),
            ("/index.html", "login?next=index.html"),
            ("//evil.example/", "../../login?next=evil.example/"),
        ] {
            let (status, headers, _) = send(&app, "", "GET", uri, Value::Null).await;
            assert_eq!(status, StatusCode::FOUND, "{uri}");
            assert_eq!(headers[header::LOCATION], to);
        }
        for uri in ["/login", "/common.js", "/favicon.ico", "/api/v1/health"] {
            let (status, _, _) = send(&app, "", "GET", uri, Value::Null).await;
            assert_eq!(status, StatusCode::OK, "{uri}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_first_account_takes_the_code() {
        let root = folder("first");
        let (app, code) = serve(&root);
        let code = code.unwrap();
        let (_, _, state) = send(&app, "", "GET", "/api/v1/login", Value::Null).await;
        assert_eq!(
            state,
            json!({ "login": true, "setup": true, "signed_in": false })
        );
        let first = |code: &str, name: &str, password: &str| json!({ "code": code, "name": name, "password": password });
        for (body, status) in [
            (
                first("aaaa-bbbb-cccc", "ana", PASSWORD),
                StatusCode::FORBIDDEN,
            ),
            (first("", "ana", PASSWORD), StatusCode::FORBIDDEN),
            (first(&code, "", PASSWORD), StatusCode::BAD_REQUEST),
            (first(&code, "../ana", PASSWORD), StatusCode::BAD_REQUEST),
            (first(&code, "ana", "short"), StatusCode::BAD_REQUEST),
            (
                first(&code, "ana-long-name", "ANA-long-name"),
                StatusCode::BAD_REQUEST,
            ),
        ] {
            let (got, _, answer) = send(&app, "", "POST", "/api/v1/setup", body).await;
            assert_eq!(got, status, "{answer}");
        }
        // As typed from a phone: capitals, spaces.
        let sloppy = format!(" {} ", code.to_uppercase().replace('-', " "));
        let body = first(&sloppy, "ana", PASSWORD);
        let (status, headers, _) = send(&app, "", "POST", "/api/v1/setup", body.clone()).await;
        assert_eq!(status, StatusCode::OK);
        let cookie = cookie_of(&headers);
        // The code works once.
        let (status, _, _) = send(&app, "", "POST", "/api/v1/setup", body).await;
        assert_eq!(status, StatusCode::FORBIDDEN);

        // Neither the password nor the session's token is in the file, and
        // nobody else on the machine reads it.
        let file = root.join("accounts.json");
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains(PASSWORD) && text.contains("$argon2id$"));
        assert!(!text.contains(cookie.split_once('=').unwrap().1));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // A restart keeps the session, and asks for no code.
        let (app, code) = serve(&root);
        assert_eq!(code, None);
        let (status, _, me) = send(&app, &cookie, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(me, json!({ "role": "admin", "login": true, "name": "ana" }));
        let (status, _, _) = send(&app, &cookie, "POST", "/api/v1/logout", Value::Null).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _, _) = send(&app, &cookie, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        fs::remove_dir_all(root).unwrap();
    }

    /// Adds an account as `ana`, and signs it in.
    async fn join(app: &Router, ana: &str, name: &str) -> String {
        let new = json!({ "name": name, "role": "user" });
        let (status, _, made) = send(app, ana, "POST", "/api/v1/accounts", new).await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        sign_in(app, name, made["password"].as_str().unwrap())
            .await
            .unwrap()
    }

    async fn status(app: &Router, who: &str, method: &str, uri: &str, body: Value) -> StatusCode {
        send(app, who, method, uri, body).await.0
    }

    #[tokio::test]
    async fn administrators_manage_the_accounts() {
        let (app, root, ana) = with_ana("manage").await;
        let all = "/api/v1/accounts";
        let add = |name: &str, role: &str| json!({ "name": name, "role": role });
        let bob = join(&app, &ana, "Bob").await;
        for (body, answer) in [
            (add("bob", "user"), StatusCode::CONFLICT),
            (add("x/y", "user"), StatusCode::BAD_REQUEST),
            (add("eve", "modeler"), StatusCode::UNPROCESSABLE_ENTITY),
        ] {
            assert_eq!(status(&app, &ana, "POST", all, body).await, answer);
        }
        let (_, _, me) = send(&app, &bob, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(me, json!({ "role": "user", "login": true, "name": "Bob" }));

        for (method, uri, body) in [
            ("GET", all, Value::Null),
            ("POST", all, add("eve", "admin")),
            ("PATCH", "/api/v1/accounts/bob", json!({ "role": "admin" })),
            ("POST", "/api/v1/accounts/ana/password", Value::Null),
            ("DELETE", "/api/v1/accounts/ana", Value::Null),
        ] {
            let got = status(&app, &bob, method, uri, body).await;
            assert_eq!(got, StatusCode::FORBIDDEN, "{method} {uri}");
        }
        // The last administrator stays one; a second one counts at once.
        let ana_too = "/api/v1/accounts/ana";
        let demote = json!({ "role": "user" });
        assert_eq!(
            status(&app, &ana, "PATCH", ana_too, demote.clone()).await,
            StatusCode::CONFLICT
        );
        assert_eq!(
            status(&app, &ana, "DELETE", ana_too, Value::Null).await,
            StatusCode::CONFLICT
        );
        let promote = json!({ "role": "admin" });
        let bobs = "/api/v1/accounts/bob";
        assert_eq!(
            status(&app, &ana, "PATCH", bobs, promote).await,
            StatusCode::NO_CONTENT
        );
        let (_, _, list) = send(&app, &bob, "GET", all, Value::Null).await;
        assert_eq!(
            list["accounts"],
            json!([{ "name": "ana", "role": "admin" }, { "name": "Bob", "role": "admin" }])
        );
        assert_eq!(
            status(&app, &ana, "PATCH", bobs, demote).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            status(&app, &bob, "GET", all, Value::Null).await,
            StatusCode::FORBIDDEN
        );

        // A new password signs out who had the old one; so does a removal.
        let uri = "/api/v1/accounts/bob/password";
        let (_, _, new) = send(&app, &ana, "POST", uri, Value::Null).await;
        let me = "/api/v1/me";
        assert_eq!(
            status(&app, &bob, "GET", me, Value::Null).await,
            StatusCode::UNAUTHORIZED
        );
        // Names are the same in capitals or not.
        let bob = sign_in(&app, "BOB", new["password"].as_str().unwrap())
            .await
            .unwrap();
        assert_eq!(
            status(&app, &ana, "DELETE", bobs, Value::Null).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            status(&app, &bob, "GET", me, Value::Null).await,
            StatusCode::UNAUTHORIZED
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// Whoever makes a project opens its pages to others, one by one.
    #[tokio::test]
    async fn projects_open_to_who_their_owner_says() {
        let (app, root, ana) = with_ana("access").await;
        let bob = join(&app, &ana, "bob").await;
        let eve = join(&app, &ana, "eve").await;
        let new = json!({ "id": "line", "template": "two-cells" });
        assert_eq!(
            status(&app, &bob, "POST", "/api/v1/projects", new).await,
            StatusCode::CREATED
        );
        let run = json!({ "project": "line", "replications": 1 });
        let (_, _, working) = send(&app, &bob, "POST", "/api/v1/runs", run.clone()).await;
        let working = format!("/api/v1/runs/{}", working["id"].as_str().unwrap());
        let picks = json!({ "project": "line", "replications": 1,
            "scenarios": [{ "name": "Two", "decisions": { "inspectors": 2 } }] });
        let (_, _, c) = send(&app, &bob, "POST", "/api/v1/comparisons", picks.clone()).await;
        let comparison = format!("/api/v1/comparisons/{}", c["id"].as_str().unwrap());

        // (method, address, body, which page it takes)
        let post = |uri: &str, body: Value| ("POST", format!("/api/v1/{uri}"), body);
        let get = |uri: &str| ("GET", uri.to_string(), Value::Null);
        let modeling = [
            get("/modeling?project=line"),
            get("/api/v1/projects/line"),
            get("/api/v1/projects/line/data"),
            get("/api/v1/projects/line/images"),
            get(&working),
            get(&format!("{working}/files/summary.json")),
            post("projects/line/check", json!({ "changes": {} })),
            post(
                "projects/line/save",
                json!({ "message": "m", "changes": { "experiment.seed": 5 } }),
            ),
            post("projects/line/publish", json!({})),
            post("runs", run.clone()),
            post("projects", json!({ "id": "copy", "from": "line" })),
            (
                "PATCH",
                "/api/v1/projects/line".into(),
                json!({ "name": "The line" }),
            ),
        ];
        let simulation = [
            get("/simulation?project=line"),
            get("/api/v1/projects/line/scenarios"),
            get(&comparison),
            post(
                "projects/line/scenarios",
                json!({ "version": "v1", "name": "Two", "decisions": { "inspectors": 2 } }),
            ),
            post("comparisons", picks),
        ];
        let either = [
            get("/documentation?project=line"),
            get("/api/v1/projects/line?version=v1"),
            post(
                "runs",
                json!({ "project": "line", "version": "v1", "replications": 1 }),
            ),
        ];
        let manage = [
            get("/api/v1/projects/line/access"),
            (
                "PUT",
                "/api/v1/projects/line/access".into(),
                json!({ "owner": "bob", "people": [] }),
            ),
            post("projects/line/archive", Value::Null),
            post("projects/line/restore", Value::Null),
            ("DELETE", "/api/v1/projects/line".into(), Value::Null),
        ];
        let access = "/api/v1/projects/line/access";
        for (m, s) in [(false, false), (true, false), (false, true), (true, true)] {
            let people = json!([{ "name": "EVE", "modeling": m, "simulation": s }]);
            let body = json!({ "owner": "bob", "people": people });
            let (got, _, now) = send(&app, &bob, "PUT", access, body).await;
            assert_eq!(got, StatusCode::OK, "{now}");
            assert_eq!(
                now,
                json!({ "owner": "bob", "people": [{ "name": "eve", "modeling": m, "simulation": s }] })
            );
            for (group, open) in [
                (&modeling[..], m),
                (&simulation[..], s),
                (&either[..], m || s),
                (&manage[..], false),
            ] {
                for (method, uri, body) in group {
                    let got = status(&app, &eve, method, uri, body.clone()).await;
                    let refused = got == StatusCode::FORBIDDEN || got == StatusCode::NOT_FOUND;
                    // A file of a run that's still going isn't there yet.
                    let early = open && uri.ends_with("summary.json");
                    assert!(
                        refused != open || early,
                        "modeling {m}, simulation {s}: {method} {uri}: {got}"
                    );
                }
            }
            // The lists have what opens, and only that.
            let (_, _, list) = send(&app, &eve, "GET", "/api/v1/projects", Value::Null).await;
            let lines = list["projects"].as_array().unwrap();
            assert_eq!(lines.iter().any(|p| p["id"] == "line"), m || s);
            let (_, _, list) = send(&app, &eve, "GET", "/api/v1/comparisons", Value::Null).await;
            assert_eq!(!list["comparisons"].as_array().unwrap().is_empty(), s);
            let (_, _, list) = send(&app, &eve, "GET", "/api/v1/runs", Value::Null).await;
            let runs = list["runs"].as_array().unwrap();
            assert_eq!(
                runs.iter()
                    .any(|r| r["project"] == "line" && r["version"] == "working"),
                m
            );
            assert_eq!(runs.iter().any(|r| r["project"] == "line"), m || s);
        }
        // Not the owner's to give away, nor to someone unknown.
        for (body, answer) in [
            (
                json!({ "owner": "eve", "people": [] }),
                StatusCode::FORBIDDEN,
            ),
            (
                json!({ "owner": null, "people": [] }),
                StatusCode::FORBIDDEN,
            ),
            (
                json!({ "owner": "bob", "people": [{ "name": "zed", "modeling": true }] }),
                StatusCode::NOT_FOUND,
            ),
        ] {
            assert_eq!(status(&app, &bob, "PUT", access, body).await, answer);
        }
        // Administrators open everything, and may give it to someone else.
        assert_eq!(
            status(&app, &ana, "GET", "/api/v1/projects/line", Value::Null).await,
            StatusCode::OK
        );
        let body = json!({ "owner": "eve", "people": [{ "name": "bob", "simulation": true }] });
        assert_eq!(
            status(&app, &ana, "PUT", access, body).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, &eve, "GET", access, Value::Null).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, &bob, "GET", access, Value::Null).await,
            StatusCode::FORBIDDEN
        );

        // An account by the name of one that's gone doesn't get its projects.
        for name in ["bob", "eve"] {
            let uri = format!("/api/v1/accounts/{name}");
            assert_eq!(
                status(&app, &ana, "DELETE", &uri, Value::Null).await,
                StatusCode::NO_CONTENT
            );
            let again = join(&app, &ana, name).await;
            let got = status(
                &app,
                &again,
                "GET",
                "/api/v1/projects/line?version=v1",
                Value::Null,
            )
            .await;
            assert_eq!(got, StatusCode::FORBIDDEN);
        }
        let (_, _, now) = send(&app, &ana, "GET", access, Value::Null).await;
        assert_eq!(now["owner"], Value::Null);
        // The runs write into root until they finish.
        for _ in 0..600 {
            let (_, _, list) = send(&app, &ana, "GET", "/api/v1/runs", Value::Null).await;
            let runs = list["runs"].as_array().unwrap();
            if runs
                .iter()
                .all(|r| r["status"] == "done" || r["status"] == "failed")
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// A project made again under a deleted one's name starts closed.
    #[tokio::test]
    async fn a_deleted_projects_access_goes_with_it() {
        let (app, root, ana) = with_ana("again").await;
        let bob = join(&app, &ana, "bob").await;
        let line = "/api/v1/projects/line";
        let new = json!({ "id": "line" });
        assert_eq!(
            status(&app, &bob, "POST", "/api/v1/projects", new.clone()).await,
            StatusCode::CREATED
        );
        let archive = format!("{line}/archive");
        assert_eq!(
            status(&app, &bob, "POST", &archive, Value::Null).await,
            StatusCode::OK
        );
        assert_eq!(
            status(&app, &bob, "DELETE", line, Value::Null).await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            status(&app, &ana, "POST", "/api/v1/projects", new).await,
            StatusCode::CREATED
        );
        assert_eq!(
            status(&app, &bob, "GET", line, Value::Null).await,
            StatusCode::FORBIDDEN
        );
        // Making it again doesn't take it over.
        let taken = json!({ "id": "line" });
        assert_eq!(
            status(&app, &bob, "POST", "/api/v1/projects", taken).await,
            StatusCode::CONFLICT
        );
        assert_eq!(
            status(&app, &bob, "GET", line, Value::Null).await,
            StatusCode::FORBIDDEN
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn passwords_change() {
        let (app, root, here) = with_ana("password").await;
        let there = sign_in(&app, "ana", PASSWORD).await.unwrap();
        let uri = "/api/v1/password";
        let new = |current: &str, new: &str| json!({ "current": current, "new": new });
        let (status, _, _) = send(&app, &here, "PUT", uri, new("wrong", "battery staple")).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _, _) = send(&app, &here, "PUT", uri, new(PASSWORD, "short")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _, _) = send(&app, &here, "PUT", uri, new(PASSWORD, "battery staple")).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        // This browser stays signed in; the other one doesn't.
        let (status, _, _) = send(&app, &here, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send(&app, &there, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            sign_in(&app, "ana", PASSWORD).await,
            Err(StatusCode::UNAUTHORIZED)
        );

        // The command changes it while the server runs.
        let store = Accounts::open(&root).unwrap();
        let given = store.reset("ANA").unwrap();
        let (status, _, _) = send(&app, &here, "GET", "/api/v1/me", Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(sign_in(&app, "ana", &given).await.is_ok());

        // Accounts that can't be read let nobody in.
        let session = sign_in(&app, "ana", &given).await.unwrap();
        fs::write(root.join("accounts.json"), "{").unwrap();
        for cookie in ["", &session] {
            let (status, _, _) = send(&app, cookie, "GET", "/api/v1/projects", Value::Null).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        }
        assert!(Accounts::open(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    /// Guessing one name from one address gets five tries, also all at once;
    /// other names and addresses aren't held up.
    #[tokio::test]
    async fn guessing_is_slow() {
        let (app, root, _) = with_ana("guess").await;
        let tries = (0..12).map(|i| {
            let app = app.clone();
            tokio::spawn(async move { sign_in(&app, "ana", &format!("guess {i}")).await })
        });
        let mut answers = Vec::new();
        for t in tries.collect::<Vec<_>>() {
            answers.push(t.await.unwrap().unwrap_err());
        }
        let count = |s| answers.iter().filter(|a| **a == s).count();
        assert_eq!(count(StatusCode::UNAUTHORIZED), 5);
        assert_eq!(count(StatusCode::TOO_MANY_REQUESTS), 7);
        // The right one waits too, or it would say it's right.
        assert_eq!(
            sign_in(&app, "Ana", PASSWORD).await,
            Err(StatusCode::TOO_MANY_REQUESTS)
        );
        // A name nobody has answers the same as a wrong password.
        assert_eq!(
            sign_in(&app, "bob", PASSWORD).await,
            Err(StatusCode::UNAUTHORIZED)
        );

        let accounts = Accounts::open(&root).unwrap();
        let [a, same, other] = ["2001:db8::1", "2001:db8::2", "10.0.0.7"]
            .map(|ip| Some(ip.parse::<IpAddr>().unwrap()));
        for _ in 0..5 {
            assert!(accounts.sign_in("ana", "a wrong one", a).is_err());
        }
        assert!(accounts.sign_in("ana", PASSWORD, same).is_err());
        assert!(accounts.sign_in("ana", PASSWORD, other).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    /// Over HTTPS, the browser keeps the cookie to HTTPS.
    #[tokio::test]
    async fn the_cookie_stays_on_https() {
        let (app, root, _) = with_ana("https").await;
        let request = Request::post("/api/v1/login")
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-forwarded-proto", "https")
            .body(Body::from(
                json!({ "name": "ana", "password": PASSWORD }).to_string(),
            ))
            .unwrap();
        let response = app.oneshot(request).await.unwrap();
        let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(cookie.ends_with("; Secure"), "{cookie}");
        fs::remove_dir_all(root).unwrap();
    }

    /// Without accounts, the server works as before and has none to manage.
    #[tokio::test]
    async fn without_accounts() {
        let root = folder("none");
        let state = AppState::start(
            Projects::new(root.join("projects")),
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        );
        let app = router(state);
        let (status, _, _) = send(&app, "", "GET", "/api/v1/projects", Value::Null).await;
        assert_eq!(status, StatusCode::OK);
        let (_, _, state) = send(&app, "", "GET", "/api/v1/login", Value::Null).await;
        assert_eq!(state["login"], false);
        let add = json!({ "name": "eve", "role": "admin" });
        let (status, _, _) = send(&app, "", "POST", "/api/v1/accounts", add).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(!root.join("accounts.json").exists());
        fs::remove_dir_all(root).unwrap();
    }
}

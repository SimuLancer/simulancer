//! Projects: one folder per project, each a local git repository.
//!
//! ```text
//! projects/<id>/
//!   project.yaml        name, description, which file is the model
//!   model.yaml          the model
//!   model.layout.yaml   its layout (optional)
//!   README.md           its documentation's home page, in Markdown (optional)
//!   docs/*.md           the documentation's other pages (optional)
//!   docs/images/*       images the pages show (optional)
//!   data/*.csv          data files the model reads (`file:`, optional)
//! projects/.archive/<id>/   archived projects, the same way
//! ```
//!
//! `project.yaml` also says what managers may change and what they read
//! (`decisions` and `results`, see the `decisions` module).
//!
//! The engineer saves versions (git commits) and publishes them (tags `v1`,
//! `v2`, ...). Managers only see published versions, read straight from git
//! at their tag, so later edits never change what they're looking at.
//! Git is run as a command; the engineer never sees it.

pub mod decisions;
pub mod markdown;
pub mod scenarios;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const PROJECT_FORMAT: &str = "simulancer-project/1";
pub const PROJECT_FILE: &str = "project.yaml";
pub const DOCUMENTATION_FILE: &str = "README.md";
/// Where the documentation's pages other than the home page are: `docs/<page>.md`.
pub const DOCS_DIR: &str = "docs";
/// Where the images the pages show are: `docs/images/<name>`.
pub const IMAGES_DIR: &str = "docs/images";

/// An image's content type, if `name` is one the documentation can show: a
/// PNG, JPEG, GIF or WebP file named like `line-3.png` (lowercase letters,
/// digits, `-` and `_`), the extension in any case (`.PNG` as a camera
/// writes it). SVG isn't one: it can carry scripts.
pub fn image_type(name: &str) -> Option<&'static str> {
    let (stem, ext) = name.rsplit_once('.')?;
    let stem_ok = valid_id(stem);
    let kind = match ext.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    };
    stem_ok.then_some(kind)
}

/// Whether `bytes` are an image of `kind` (by their first bytes), so a file
/// named `.png` that isn't one is never served as one.
pub fn is_image(kind: &str, bytes: &[u8]) -> bool {
    match kind {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(&[0xFF, 0xD8, 0xFF]),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP",
        _ => false,
    }
}
/// Where the Modeling page keeps the data files a model reads (`file:`).
pub const DATA_DIR: &str = "data";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFile {
    pub format: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The model file, relative to the project folder.
    pub model: String,
    /// What managers may change: decision id -> decision.
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub decisions: Map<String, Value>,
    /// What managers read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Value>,
}

impl ProjectFile {
    /// As `project.yaml` text.
    pub fn to_text(&self) -> String {
        let tree = serde_json::to_value(self).expect("a project file is plain data");
        simulancer_model::to_yaml(&tree)
    }

    pub fn layout_file(&self) -> String {
        let stem = self.model.strip_suffix(".yaml").unwrap_or(&self.model);
        format!("{stem}.layout.yaml")
    }
}

/// A published version: a `vN` tag.
#[derive(Debug, Clone, Serialize)]
pub struct Version {
    pub name: String,
    pub number: u32,
    pub date: String,
    pub message: String,
    pub commit: String,
}

/// A saved version: a commit.
#[derive(Debug, Clone, Serialize)]
pub struct Commit {
    pub id: String,
    pub short: String,
    pub date: String,
    pub message: String,
    /// The `vN` tag on this commit, if it was published.
    pub published: Option<String>,
}

pub struct Projects {
    pub root: PathBuf,
    /// Held while a request reads a project, changes it and saves it.
    writing: Mutex<()>,
}

/// Project ids are folder names: lowercase letters, digits, `-` and `_`.
/// A documentation page's name: its file is `docs/<name>.md`. The home page,
/// `README.md`, is the empty name. Names are written like project ids.
pub fn valid_page(page: &str) -> bool {
    valid_id(page)
}

/// The file of a documentation page.
pub fn page_file(page: &str) -> String {
    if page.is_empty() {
        DOCUMENTATION_FILE.to_string()
    } else {
        format!("{DOCS_DIR}/{page}.md")
    }
}

/// The page a file is, if it's one: `README.md` is "", `docs/<name>.md` is
/// `<name>`.
pub fn page_of_file(file: &str) -> Option<String> {
    if file == DOCUMENTATION_FILE {
        return Some(String::new());
    }
    let name = file
        .strip_prefix(DOCS_DIR)?
        .strip_prefix('/')?
        .strip_suffix(".md")?;
    valid_page(name).then(|| name.to_string())
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl Projects {
    pub fn new(root: PathBuf) -> Projects {
        Projects {
            root,
            writing: Mutex::new(()),
        }
    }

    /// Whoever changes a project holds this from its first read to the end:
    /// saves at the same moment go one after the other, each on top of the last.
    pub fn writing(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Removes the locks git leaves in a repository when it's stopped halfway
    /// (a power cut, a killed container), which would refuse every later save.
    /// For when the server starts and runs no git of its own yet.
    pub fn clear_stale_locks(&self) {
        for root in [self.root.clone(), self.archive_root()] {
            for project in fs::read_dir(root).into_iter().flatten().flatten() {
                let git = project.path().join(".git");
                let mut folders = vec![git.join("refs")];
                let mut locks = vec![git.join("index.lock"), git.join("HEAD.lock")];
                while let Some(folder) = folders.pop() {
                    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                        let path = entry.path();
                        if path.is_dir() {
                            folders.push(path);
                        } else if path.extension().is_some_and(|e| e == "lock") {
                            locks.push(path);
                        }
                    }
                }
                for lock in locks {
                    if fs::remove_file(&lock).is_ok() {
                        println!("removed a lock git left behind: {}", lock.display());
                    }
                }
            }
        }
    }

    pub fn dir(&self, id: &str) -> Result<PathBuf, String> {
        if !valid_id(id) {
            return Err(format!(
                "`{id}` is not a project id (lowercase letters, digits, `-`, `_`)"
            ));
        }
        let dir = self.root.join(id);
        if dir.join(PROJECT_FILE).is_file() {
            Ok(dir)
        } else {
            Err(format!("no project `{id}`"))
        }
    }

    /// Project ids, sorted.
    pub fn ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|id| valid_id(id) && self.root.join(id).join(PROJECT_FILE).is_file())
            .collect();
        ids.sort();
        ids
    }

    /// Where archived projects go. Its name isn't a project id, so it's never listed as one.
    fn archive_root(&self) -> PathBuf {
        self.root.join(".archive")
    }

    fn archived_dir(&self, id: &str) -> Result<PathBuf, String> {
        let dir = self.archive_root().join(id);
        if valid_id(id) && dir.join(PROJECT_FILE).is_file() {
            Ok(dir)
        } else {
            Err(format!("no archived project `{id}`"))
        }
    }

    /// Archived project ids, sorted.
    pub fn archived_ids(&self) -> Vec<String> {
        let root = self.archive_root();
        let mut ids: Vec<String> = fs::read_dir(&root)
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|id| valid_id(id) && root.join(id).join(PROJECT_FILE).is_file())
            .collect();
        ids.sort();
        ids
    }

    /// An archived project's `project.yaml`.
    pub fn archived_project_file(&self, id: &str) -> Result<ProjectFile, String> {
        let dir = self.archived_dir(id)?;
        let text = fs::read_to_string(dir.join(PROJECT_FILE)).map_err(|e| e.to_string())?;
        parse_project_file(id, &text)
    }

    /// Hides a project from the list, keeping all its files and history.
    pub fn archive(&self, id: &str) -> Result<(), String> {
        let dir = self.dir(id)?;
        let target = self.archive_root().join(id);
        if target.exists() {
            return Err(format!("an archived project `{id}` already exists"));
        }
        fs::create_dir_all(self.archive_root()).map_err(|e| e.to_string())?;
        fs::rename(dir, target).map_err(|e| e.to_string())
    }

    /// Brings an archived project back to the list.
    pub fn restore(&self, id: &str) -> Result<(), String> {
        let dir = self.archived_dir(id)?;
        let target = self.root.join(id);
        if target.exists() {
            return Err(format!("a project `{id}` already exists"));
        }
        fs::rename(dir, target).map_err(|e| e.to_string())
    }

    /// Deletes an archived project for good. Only archived projects can be
    /// deleted, so deleting always takes two steps.
    pub fn delete_archived(&self, id: &str) -> Result<(), String> {
        let dir = self.archived_dir(id)?;
        fs::remove_dir_all(dir).map_err(|e| e.to_string())
    }

    /// Changes the project's name and description, saved as a new version.
    /// Returns false when they were already like that.
    pub fn set_details(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
    ) -> Result<bool, String> {
        let mut file = self.project_file(id, None)?;
        let mut what = Vec::new();
        if let Some(name) = name.map(str::trim) {
            if name.is_empty() {
                return Err("a project needs a name".into());
            }
            if name != file.name {
                file.name = name.to_string();
                what.push(format!("Renamed to {name}"));
            }
        }
        if let Some(description) = description.map(str::trim) {
            let description = (!description.is_empty()).then(|| description.to_string());
            if description != file.description {
                file.description = description;
                what.push("Changed the description".to_string());
            }
        }
        if what.is_empty() {
            return Ok(false);
        }
        self.save(
            id,
            &[(PROJECT_FILE, Some(&file.to_text()))],
            &what.join("; "),
        )?;
        Ok(true)
    }

    /// Creates a project from files and saves them as the first version.
    pub fn create<T: AsRef<[u8]>>(
        &self,
        id: &str,
        files: &[(String, T)],
        message: &str,
    ) -> Result<(), String> {
        if !valid_id(id) {
            return Err(format!(
                "`{id}` is not a project id (lowercase letters, digits, `-`, `_`)"
            ));
        }
        let dir = self.root.join(id);
        if dir.exists() {
            return Err(format!("a project `{id}` already exists"));
        }
        // Its scenarios are kept under the same id, so the id stays taken.
        if self.archive_root().join(id).exists() {
            return Err(format!(
                "a project `{id}` already exists in the archive; restore or delete it first"
            ));
        }
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let result = (|| {
            git(&dir, &["init", "-q", "-b", "main"])?;
            for (name, content) in files {
                let path = dir.join(name);
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                fs::write(path, content.as_ref()).map_err(|e| e.to_string())?;
            }
            git(&dir, &["add", "-A"])?;
            git(&dir, &["commit", "-q", "-m", message])?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_dir_all(&dir);
        }
        result
    }

    pub fn project_file(&self, id: &str, version: Option<&str>) -> Result<ProjectFile, String> {
        let text = self.read(id, version, PROJECT_FILE)?;
        parse_project_file(id, &text)
    }

    /// A file's text: from the working folder (`version` = None) or as
    /// published (`Some("v3")`). `Ok(None)` if the file doesn't exist there.
    pub fn read_optional(
        &self,
        id: &str,
        version: Option<&str>,
        file: &str,
    ) -> Result<Option<String>, String> {
        let dir = self.dir(id)?;
        match version {
            None => match fs::read_to_string(dir.join(file)) {
                Ok(text) => Ok(Some(text)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            Some(v) => {
                let tag = self.version_tag(id, v)?;
                match git(&dir, &["show", &format!("{tag}:{file}")]) {
                    Ok(text) => Ok(Some(text)),
                    Err(_) => Ok(None),
                }
            }
        }
    }

    /// The files of the working copy a model can read as data, wherever they
    /// are: their paths, as they are on disk (a workbook whole, not by sheet).
    pub fn data_paths(&self, id: &str) -> Result<Vec<String>, String> {
        let listed = git(
            &self.dir(id)?,
            &[
                "ls-files",
                "-z",
                "--cached",
                "--others",
                "--exclude-standard",
            ],
        )?;
        Ok(listed
            .split('\0')
            .filter(|path| simulancer_model::check_data_path(path).is_ok())
            .map(str::to_string)
            .collect())
    }

    /// A file of the working folder or of a published version, as bytes.
    pub fn read_optional_bytes(
        &self,
        id: &str,
        version: Option<&str>,
        file: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let dir = self.dir(id)?;
        match version {
            None => match fs::read(dir.join(file)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            Some(v) => {
                let tag = self.version_tag(id, v)?;
                Ok(git_bytes(&dir, &["show", &format!("{tag}:{file}")]).ok())
            }
        }
    }

    /// The data files in the working copy's `data/` folder: (path, contents),
    /// by name.
    pub fn data_files(&self, id: &str) -> Result<Vec<(String, String)>, String> {
        let dir = self.dir(id)?.join(DATA_DIR);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut files: Vec<(String, String)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let path = format!("{DATA_DIR}/{}", e.file_name().to_str()?);
                simulancer_model::check_data_path(&path).ok()?;
                // A workbook is listed a sheet at a time: `data/plant.xlsx#Times`.
                if crate::workbook::is_workbook(&path) {
                    let sheets = crate::workbook::sheets(&fs::read(e.path()).ok()?).ok()?;
                    return Some(
                        sheets
                            .into_iter()
                            .map(|(sheet, text)| (format!("{path}#{sheet}"), text))
                            .collect(),
                    );
                }
                Some(vec![(path, fs::read_to_string(e.path()).ok()?)])
            })
            .flatten()
            .collect();
        files.sort();
        Ok(files)
    }

    /// The documentation's pages other than the home page: (name, text), by
    /// name, from the working folder or as published.
    pub fn doc_pages(
        &self,
        id: &str,
        version: Option<&str>,
    ) -> Result<Vec<(String, String)>, String> {
        let dir = self.dir(id)?;
        let files: Vec<String> = match version {
            None => match fs::read_dir(dir.join(DOCS_DIR)) {
                Ok(entries) => entries
                    .filter_map(Result::ok)
                    .filter_map(|e| Some(format!("{DOCS_DIR}/{}", e.file_name().to_str()?)))
                    .collect(),
                Err(_) => Vec::new(),
            },
            Some(v) => {
                let tag = self.version_tag(id, v)?;
                git(
                    &dir,
                    &["ls-tree", "--name-only", &tag, &format!("{DOCS_DIR}/")],
                )
                .unwrap_or_default()
                .lines()
                .map(str::to_string)
                .collect()
            }
        };
        let mut pages = Vec::new();
        for file in files {
            let Some(page) = page_of_file(&file).filter(|p| !p.is_empty()) else {
                continue;
            };
            if let Some(text) = self.read_optional(id, version, &file)? {
                pages.push((page, text));
            }
        }
        pages.sort();
        Ok(pages)
    }

    /// A file's bytes, from the working folder or as published, as
    /// `read_optional` reads text.
    pub fn read_bytes(
        &self,
        id: &str,
        version: Option<&str>,
        file: &str,
    ) -> Result<Option<Vec<u8>>, String> {
        let dir = self.dir(id)?;
        match version {
            None => match fs::read(dir.join(file)) {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e.to_string()),
            },
            Some(v) => {
                let tag = self.version_tag(id, v)?;
                Ok(git_bytes(&dir, &["show", &format!("{tag}:{file}")]).ok())
            }
        }
    }

    /// The images in the working copy's `docs/images/`: (name, size in
    /// bytes), by name.
    pub fn images(&self, id: &str) -> Result<Vec<(String, u64)>, String> {
        let dir = self.dir(id)?.join(IMAGES_DIR);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Ok(Vec::new());
        };
        let mut images: Vec<(String, u64)> = entries
            .filter_map(Result::ok)
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                image_type(&name)?;
                Some((name, e.metadata().ok()?.len()))
            })
            .collect();
        images.sort();
        Ok(images)
    }

    pub fn read(&self, id: &str, version: Option<&str>, file: &str) -> Result<String, String> {
        self.read_optional(id, version, file)?
            .ok_or_else(|| format!("project `{id}` has no `{file}`"))
    }

    /// Writes files and saves them as a new version (a commit). A file
    /// with no content (`None`) is removed.
    pub fn save(
        &self,
        id: &str,
        files: &[(&str, Option<&str>)],
        message: &str,
    ) -> Result<Commit, String> {
        let files: Vec<(&str, Option<&[u8]>)> = files
            .iter()
            .map(|(name, content)| (*name, content.map(str::as_bytes)))
            .collect();
        self.save_files(id, &files, message)
    }

    /// `save`, for files that may not be text (images).
    pub fn save_files(
        &self,
        id: &str,
        files: &[(&str, Option<&[u8]>)],
        message: &str,
    ) -> Result<Commit, String> {
        let dir = self.dir(id)?;
        let before: Vec<Option<Vec<u8>>> = files
            .iter()
            .map(|(name, _)| fs::read(dir.join(name)).ok())
            .collect();
        let saved = write_files(&dir, files).and_then(|()| commit_all(&dir, message));
        if let Err(e) = saved {
            // Not saved: the files go back to what they were, so the next save
            // doesn't take this one's changes along.
            let back: Vec<(&str, Option<&[u8]>)> = files
                .iter()
                .zip(&before)
                .map(|((name, _), content)| (*name, content.as_deref()))
                .collect();
            let _ = write_files(&dir, &back);
            let _ = git(&dir, &["reset", "-q"]);
            return Err(if e.contains(".lock") {
                "another program is using the project's git repository, so nothing was saved: \
                 try again in a moment, or restart the server if it goes on"
                    .into()
            } else {
                e
            });
        }
        Ok(self.history(id)?.remove(0))
    }

    /// Publishes the last saved version as `v<next>`. Without a message, the
    /// version is described by the saved version's own message, which is
    /// what the engineer wrote about the change.
    pub fn publish(&self, id: &str, message: &str) -> Result<Version, String> {
        let dir = self.dir(id)?;
        if !git(&dir, &["status", "--porcelain"])?.trim().is_empty() {
            return Err("the project has unsaved changes on disk; save them first".into());
        }
        let versions = self.versions(id)?;
        let head = git(&dir, &["rev-parse", "HEAD"])?.trim().to_string();
        if let Some(v) = versions.iter().find(|v| v.commit == head) {
            return Err(format!(
                "the last saved version is already published as {}",
                v.name
            ));
        }
        let next = versions.iter().map(|v| v.number).max().unwrap_or(0) + 1;
        let name = format!("v{next}");
        let message = if message.trim().is_empty() {
            git(&dir, &["log", "-1", "--format=%s"])?.trim().to_string()
        } else {
            message.to_string()
        };
        git(&dir, &["tag", "-a", &name, "-m", &message])?;
        self.versions(id)?
            .into_iter()
            .find(|v| v.name == name)
            .ok_or_else(|| "the new version tag wasn't found".into())
    }

    /// Published versions, newest first.
    pub fn versions(&self, id: &str) -> Result<Vec<Version>, String> {
        let dir = self.dir(id)?;
        let out = git(
            &dir,
            &[
                "for-each-ref",
                "refs/tags/v*",
                "--format=%(refname:short)%1f%(creatordate:iso-strict)%1f%(contents:subject)%1f%(*objectname)%(objectname)",
            ],
        )?;
        let mut versions: Vec<Version> = out
            .lines()
            .filter_map(|line| {
                let f: Vec<&str> = line.split('\u{1f}').collect();
                let number = f.first()?.strip_prefix('v')?.parse().ok()?;
                // Annotated tags give the commit (%(*objectname)) then the tag id; keep the commit.
                let commit = f.get(3)?.get(..40)?.to_string();
                Some(Version {
                    name: f[0].to_string(),
                    number,
                    date: f.get(1)?.to_string(),
                    message: f.get(2)?.to_string(),
                    commit,
                })
            })
            .collect();
        versions.sort_by_key(|v| std::cmp::Reverse(v.number));
        Ok(versions)
    }

    pub fn latest_version(&self, id: &str) -> Result<Option<Version>, String> {
        Ok(self.versions(id)?.into_iter().next())
    }

    /// The tag for a version name: `v3`, or `latest` for the newest.
    pub fn version_tag(&self, id: &str, version: &str) -> Result<String, String> {
        let versions = self.versions(id)?;
        let found = if version == "latest" {
            versions.first()
        } else {
            versions.iter().find(|v| v.name == version)
        };
        found.map(|v| v.name.clone()).ok_or_else(|| match version {
            "latest" => format!("project `{id}` has no published version yet"),
            _ => format!("project `{id}` has no version `{version}`"),
        })
    }

    /// Saved versions, newest first.
    pub fn history(&self, id: &str) -> Result<Vec<Commit>, String> {
        let dir = self.dir(id)?;
        let versions = self.versions(id)?;
        let out = git(
            &dir,
            &["log", "--format=%H%x1f%h%x1f%aI%x1f%s", "-n", "200"],
        )?;
        Ok(out
            .lines()
            .filter_map(|line| {
                let f: Vec<&str> = line.split('\u{1f}').collect();
                let id = f.first()?.to_string();
                Some(Commit {
                    published: versions
                        .iter()
                        .find(|v| v.commit == id)
                        .map(|v| v.name.clone()),
                    short: f.get(1)?.to_string(),
                    date: f.get(2)?.to_string(),
                    message: f.get(3)?.to_string(),
                    id,
                })
            })
            .collect())
    }
}

fn parse_project_file(id: &str, text: &str) -> Result<ProjectFile, String> {
    let file: ProjectFile =
        serde_saphyr::from_str(text).map_err(|e| format!("{id}/{PROJECT_FILE}: {e}"))?;
    if file.format != PROJECT_FORMAT {
        return Err(format!(
            "{id}/{PROJECT_FILE}: unsupported format `{}` (this version reads `{PROJECT_FORMAT}`)",
            file.format
        ));
    }
    Ok(file)
}

/// Writes files in a project's folder; one with no content is removed.
fn write_files(dir: &Path, files: &[(&str, Option<&[u8]>)]) -> Result<(), String> {
    for (name, content) in files {
        let path = dir.join(name);
        let result = match content {
            Some(content) => path
                .parent()
                .map_or(Ok(()), fs::create_dir_all)
                .and_then(|()| fs::write(&path, content)),
            None => match fs::remove_file(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                other => other,
            },
        };
        result.map_err(|e| format!("can't write {name}: {e}"))?;
    }
    Ok(())
}

/// Saves everything in a project's folder as a version (a commit).
fn commit_all(dir: &Path, message: &str) -> Result<(), String> {
    git(dir, &["add", "-A"])?;
    if git(dir, &["status", "--porcelain"])?.trim().is_empty() {
        return Err("nothing changed since the last saved version".into());
    }
    let message = if message.trim().is_empty() {
        "Saved from the builder"
    } else {
        message
    };
    git(dir, &["commit", "-q", "-m", message])?;
    Ok(())
}

/// Runs git in `dir` with a fixed identity and no user configuration
/// (hooks, signing) getting in the way.
pub fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_bytes(dir, args).map(|out| String::from_utf8_lossy(&out).into_owned())
}

/// `git`, for output that may not be text (`git show` of an image).
pub fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=simulancer",
            "-c",
            "user.email=simulancer@localhost",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
            // Files are stored as written, also on Windows.
            "-c",
            "core.autocrlf=false",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| format!("can't run git (is it installed?): {e}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// A blank project's files: a simple line (source, server, sink) to build on.
/// (An empty model isn't valid: a model needs a source and a sink.)
pub fn blank(id: &str, name: &str) -> Vec<(String, String)> {
    let project = ProjectFile {
        format: PROJECT_FORMAT.into(),
        name: name.into(),
        description: None,
        model: "model.yaml".into(),
        decisions: Map::new(),
        results: Vec::new(),
    };
    vec![
        (PROJECT_FILE.into(), project.to_text()),
        (
            "model.yaml".into(),
            include_str!("../../../examples/blank.yaml")
                .replace("name: new-line", &format!("name: {id}")),
        ),
        (
            "model.layout.yaml".into(),
            include_str!("../../../examples/blank.layout.yaml")
                .replace("model: blank.yaml", "model: model.yaml"),
        ),
    ]
}

mod built {
    include!(concat!(env!("OUT_DIR"), "/template_files.rs"));
}

/// What a template is for (#267).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TemplateKind {
    /// The smallest model that explains one idea.
    Concept,
    /// A system as real and detailed as we can make it.
    Complete,
}

/// A project shipped with the program that new projects can start from: a
/// folder of `examples/templates/`, built in. The template itself never
/// changes: a project gets a copy of every file.
pub struct Template {
    pub id: &'static str,
    pub kind: TemplateKind,
    tags: &'static [String],
    files: &'static [(&'static str, &'static [u8])],
}

/// `template.yaml`: where the gallery shows the template. Not copied into
/// the project.
const CATALOG_FILE: &str = "template.yaml";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogEntry {
    kind: TemplateKind,
    tags: Vec<String>,
}

/// The templates, in the gallery's order: concepts, then complete projects,
/// each by name.
pub static TEMPLATES: std::sync::LazyLock<Vec<Template>> = std::sync::LazyLock::new(|| {
    let mut templates: Vec<Template> = built::TEMPLATE_FILES
        .iter()
        .map(|(id, files)| {
            let text = files
                .iter()
                .find(|(p, _)| *p == CATALOG_FILE)
                .and_then(|(_, bytes)| std::str::from_utf8(bytes).ok())
                .unwrap_or_else(|| panic!("examples/templates/{id} has a {CATALOG_FILE}"));
            let entry: CatalogEntry = serde_saphyr::from_str(text)
                .unwrap_or_else(|e| panic!("examples/templates/{id}/{CATALOG_FILE}: {e}"));
            Template {
                id,
                kind: entry.kind,
                tags: Box::leak(entry.tags.into_boxed_slice()),
                files,
            }
        })
        .collect();
    templates.sort_by_cached_key(|t| (t.kind, t.project_file().name));
    templates
});

impl Template {
    /// Its `project.yaml`, as written.
    pub fn project_file(&self) -> ProjectFile {
        parse_project_file(self.id, self.text(PROJECT_FILE).unwrap_or_default())
            .expect("the shipped templates are valid")
    }

    /// What it's about and what it shows, for searching the gallery.
    pub fn tags(&self) -> &'static [String] {
        self.tags
    }

    /// The files a project made from it gets: paths inside the project,
    /// and contents.
    pub fn files(&self) -> impl Iterator<Item = &'static (&'static str, &'static [u8])> {
        self.files.iter().filter(|(p, _)| *p != CATALOG_FILE)
    }

    /// One of its text files.
    pub fn text(&self, path: &str) -> Option<&'static str> {
        self.files()
            .find(|(p, _)| *p == path)
            .and_then(|(_, bytes)| std::str::from_utf8(bytes).ok())
    }
}

/// Creates a project from a template, saved and published as v1 so its
/// Simulation page works right away. `name` replaces the template's.
pub fn create_from_template(
    projects: &Projects,
    id: &str,
    template: &str,
    name: Option<&str>,
) -> Result<(), String> {
    let template = TEMPLATES
        .iter()
        .find(|t| t.id == template)
        .ok_or_else(|| format!("no template `{template}`"))?;
    let mut file = template.project_file();
    let message = format!("Started from the {} template", file.name);
    let files: Vec<(String, Vec<u8>)> = template
        .files()
        .map(|(path, bytes)| match (*path, name) {
            (PROJECT_FILE, Some(name)) => {
                file.name = name.to_string();
                (path.to_string(), file.to_text().into_bytes())
            }
            _ => (path.to_string(), bytes.to_vec()),
        })
        .collect();
    projects.create(id, &files, &message)?;
    projects.publish(id, "First version")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> Projects {
        let root =
            std::env::temp_dir().join(format!("simulancer-projects-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Projects::new(root)
    }

    #[test]
    fn image_names_take_the_extension_in_any_case() {
        assert_eq!(image_type("plan.png"), Some("image/png"));
        assert_eq!(image_type("plan.PNG"), Some("image/png"));
        assert_eq!(image_type("photo.JpG"), Some("image/jpeg"));
        assert_eq!(image_type("Plan.png"), None);
        assert_eq!(image_type("plan.SVG"), None);
    }

    #[test]
    fn every_template_is_in_the_catalog_with_tags() {
        assert_eq!(TEMPLATES.len(), built::TEMPLATE_FILES.len());
        for t in TEMPLATES.iter() {
            assert!(!t.tags().is_empty(), "{} has tags", t.id);
            t.project_file();
            for needed in [
                PROJECT_FILE,
                "model.yaml",
                "model.layout.yaml",
                DOCUMENTATION_FILE,
            ] {
                assert!(t.text(needed).is_some(), "{} has {needed}", t.id);
            }
            for (path, _) in t.files() {
                assert!(
                    [
                        PROJECT_FILE,
                        "model.yaml",
                        "model.layout.yaml",
                        DOCUMENTATION_FILE
                    ]
                    .contains(path)
                        || path.starts_with("docs/") && path.ends_with(".md")
                        || path.starts_with("docs/images/")
                        || path.starts_with("data/"),
                    "{}: `{path}` has no place in a template (#267)",
                    t.id
                );
            }
        }
    }

    /// Every page of every template's documentation (#267): its links go to
    /// pages that exist and to objects the model has, its images are there,
    /// and every image and page is used.
    #[test]
    fn template_documentation_holds_together() {
        use pulldown_cmark::{Event, Parser, Tag};
        for t in TEMPLATES.iter() {
            let model: serde_json::Value =
                serde_saphyr::from_str(t.text("model.yaml").unwrap()).unwrap();
            let pages: Vec<&str> = t
                .files()
                .map(|(p, _)| *p)
                .filter(|p| page_of_file(p).is_some())
                .collect();
            let mut linked = std::collections::BTreeSet::new();
            let mut shown = std::collections::BTreeSet::new();
            for from in &pages {
                let text = t.text(from).unwrap();
                assert!(
                    crate::projects::markdown::title(text).is_some(),
                    "{}/{from} starts with a title",
                    t.id
                );
                let rendered =
                    crate::projects::markdown::render(text, from, Some(&|n: &str| n.to_string()));
                for page in rendered.links {
                    assert!(
                        t.text(&page_file(&page)).is_some(),
                        "{}/{from} links to a page that isn't there: `{page}`",
                        t.id
                    );
                    linked.insert(page_file(&page));
                }
                for image in rendered.images {
                    let path = format!("{IMAGES_DIR}/{image}");
                    assert!(
                        t.files().any(|(p, _)| *p == path),
                        "{}/{from} shows an image that isn't there: `{path}`",
                        t.id
                    );
                    shown.insert(path);
                }
                for event in Parser::new(text) {
                    if let Event::Start(Tag::Link { dest_url, .. }) = event
                        && let Some((section, name)) =
                            crate::projects::markdown::model_link(&dest_url)
                    {
                        let found = if section == "decisions" {
                            t.project_file().decisions.contains_key(name)
                        } else {
                            !model[section][name].is_null()
                        };
                        assert!(
                            found,
                            "{}/{from} links to `{section}.{name}`, which the model doesn't have",
                            t.id
                        );
                    }
                }
            }
            for (path, _) in t.files() {
                if path.starts_with("docs/images/") {
                    assert!(
                        shown.contains(*path),
                        "{}: `{path}` is shown on no page",
                        t.id
                    );
                }
                if path.starts_with("docs/") && path.ends_with(".md") {
                    assert!(
                        linked.contains(*path),
                        "{}: no page links to `{path}`",
                        t.id
                    );
                }
            }
        }
    }

    #[test]
    fn rename_archive_restore_and_delete() {
        let p = temp("archive");
        for id in ["bike-assembly", "conveyor-line", "two-cells"] {
            create_from_template(&p, id, id, None).unwrap();
        }

        // Name and description are saved as a version; nothing changed, nothing saved.
        assert!(
            p.set_details("two-cells", Some(" Two mills "), Some("New text"))
                .unwrap()
        );
        let file = p.project_file("two-cells", None).unwrap();
        assert_eq!(
            (file.name.as_str(), file.description.as_deref()),
            ("Two mills", Some("New text"))
        );
        assert_eq!(
            p.history("two-cells").unwrap()[0].message,
            "Renamed to Two mills; Changed the description"
        );
        assert!(!p.set_details("two-cells", Some("Two mills"), None).unwrap());
        assert!(p.set_details("two-cells", Some("  "), None).is_err());
        assert!(p.set_details("two-cells", None, Some("")).unwrap());
        assert_eq!(p.project_file("two-cells", None).unwrap().description, None);

        // Archived: off the list, but kept, and its id stays taken.
        p.archive("two-cells").unwrap();
        assert_eq!(p.ids(), ["bike-assembly", "conveyor-line"]);
        assert_eq!(p.archived_ids(), ["two-cells"]);
        assert_eq!(
            p.archived_project_file("two-cells").unwrap().name,
            "Two mills"
        );
        assert!(p.dir("two-cells").is_err());
        assert!(
            p.create("two-cells", &blank("two-cells", "Again"), "x")
                .unwrap_err()
                .contains("in the archive")
        );
        // Only archived projects can be deleted.
        assert!(p.delete_archived("conveyor-line").is_err());

        p.restore("two-cells").unwrap();
        assert_eq!(p.ids(), ["bike-assembly", "conveyor-line", "two-cells"]);
        assert_eq!(p.history("two-cells").unwrap().len(), 3);
        assert!(p.restore("two-cells").is_err());

        p.archive("conveyor-line").unwrap();
        p.delete_archived("conveyor-line").unwrap();
        assert!(p.archived_ids().is_empty());
        assert_eq!(p.ids(), ["bike-assembly", "two-cells"]);
        fs::remove_dir_all(&p.root).unwrap();
    }

    #[test]
    fn save_publish_and_read_versions() {
        let p = temp("versions");
        create_from_template(&p, "two-cells", "two-cells", None).unwrap();
        assert_eq!(p.ids(), ["two-cells"]);
        assert_eq!(
            p.history("two-cells").unwrap()[0].message,
            "Started from the Two cells template"
        );
        let v1 = p.latest_version("two-cells").unwrap().unwrap();
        assert_eq!(
            (v1.name.as_str(), v1.message.as_str()),
            ("v1", "First version")
        );

        // Publishing again without saving is refused.
        assert!(
            p.publish("two-cells", "")
                .unwrap_err()
                .contains("already published as v1")
        );

        // Save a change: the working copy changes, v1 doesn't.
        let original = p.read("two-cells", None, "model.yaml").unwrap();
        let changed = original.replace(
            "interarrival: \"exponential(1 min)\"",
            "interarrival: \"exponential(2 min)\"",
        );
        assert_ne!(changed, original);
        let commit = p
            .save(
                "two-cells",
                &[("model.yaml", Some(&changed))],
                "Slower arrivals",
            )
            .unwrap();
        assert_eq!(commit.message, "Slower arrivals");
        assert_eq!(commit.published, None);
        assert!(
            p.save("two-cells", &[("model.yaml", Some(&changed))], "again")
                .unwrap_err()
                .contains("nothing changed")
        );
        assert_eq!(
            p.read("two-cells", Some("v1"), "model.yaml").unwrap(),
            original
        );
        assert_eq!(p.read("two-cells", None, "model.yaml").unwrap(), changed);

        let v2 = p.publish("two-cells", "").unwrap();
        // No message: the saved version's message describes it.
        assert_eq!(
            (v2.name.as_str(), v2.message.as_str()),
            ("v2", "Slower arrivals")
        );
        assert_eq!(
            p.read("two-cells", Some("latest"), "model.yaml").unwrap(),
            changed
        );
        let history = p.history("two-cells").unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].published.as_deref(), Some("v2"));
        assert_eq!(history[1].published.as_deref(), Some("v1"));

        // Files that only exist in some versions.
        assert_eq!(
            p.read_optional("two-cells", Some("v1"), "nope.yaml")
                .unwrap(),
            None
        );
        assert!(
            p.read("two-cells", Some("v9"), "model.yaml")
                .unwrap_err()
                .contains("no version `v9`")
        );
        fs::remove_dir_all(&p.root).unwrap();
    }

    #[test]
    fn project_files_round_trip() {
        for text in [
            include_str!("../../../examples/templates/two-cells/project.yaml"),
            include_str!("../../../examples/templates/conveyor-line/project.yaml"),
            include_str!("../../../examples/templates/bike-assembly/project.yaml"),
        ] {
            let file: ProjectFile = serde_saphyr::from_str(text).unwrap();
            let again: ProjectFile = serde_saphyr::from_str(&file.to_text()).unwrap();
            assert_eq!(
                serde_json::to_value(&file).unwrap(),
                serde_json::to_value(&again).unwrap(),
                "{}",
                file.to_text()
            );
        }
    }

    #[test]
    fn ids_are_checked() {
        let p = temp("ids");
        for bad in ["", "../x", "Two", "a/b", ".hidden"] {
            assert!(p.dir(bad).is_err(), "{bad}");
            assert!(p.create::<String>(bad, &[], "x").is_err(), "{bad}");
        }
        assert!(p.dir("missing").unwrap_err().contains("no project"));
        fs::remove_dir_all(&p.root).unwrap();
    }
}

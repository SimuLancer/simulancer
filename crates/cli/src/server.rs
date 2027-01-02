//! `simulancer serve`: the web application and its HTTP API.
//!
//! Three audiences, three interfaces over the same API:
//! - engineers build and version models (`/modeling`),
//! - managers compare scenarios on published versions (`/simulation`),
//! - developers use the HTTP API directly (docs/api.md).
//!
//! The web pages use only the public API. Simulations run on the server, one
//! run at a time on all cores; later runs wait in a queue. Projects are git
//! repositories in `<data>/projects`; managers' scenarios are in
//! `<data>/scenarios`; each run's results go to `<data>/runs/<id>`, with a
//! `run.json` that brings the run back after a restart, and each comparison to
//! `<data>/runs/comparisons/<id>.json`.

use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::{DefaultBodyLimit, Path as UrlPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use simulancer_model::{DataFiles, Diagnostic, Layout, Model, ScenarioError};
use tower_http::compression::CompressionLayer;

use crate::access::{Door, Need, Viewer, need};
use crate::accounts::Accounts;
use crate::compare::compare_pair;
use crate::decisions::{self, Better, Exposed, Target};
use crate::docs_site;
use crate::fit;
use crate::guard::{self, Hosts};
use crate::login::{self, Login, LoginMode};
use crate::markdown;
use crate::measures::{self, Measure};
use crate::output::layout_json;
use crate::plain;
use crate::precision::KeyResult;
use crate::projects::{
    self, DATA_DIR, DOCUMENTATION_FILE, IMAGES_DIR, PROJECT_FILE, ProjectFile, Projects,
    image_type, is_image, page_file, valid_page,
};
use crate::roles::{Role, Roles};
use crate::runner::{self, RunOptions};
use crate::scenarios::Scenarios;
use crate::thread_count;

#[derive(Args)]
pub struct ServeArgs {
    /// Data folder: `projects/` (one git repository per project), `scenarios/`
    /// (managers' scenarios) and `runs/`.
    /// Created if missing. A new one starts with no projects.
    #[arg(long, default_value = "data")]
    data: PathBuf,
    /// Address to listen on. The default only accepts connections from this
    /// machine; use 0.0.0.0 to serve other machines, which then have to sign
    /// in (see `--login`).
    #[arg(long, default_value = "127.0.0.1")]
    host: IpAddr,
    /// Whether people sign in with an account of this server. `auto`: when it
    /// listens to other machines and `--role-header` doesn't say who's who.
    /// `always`: also on this machine only, for a proxy that adds HTTPS and
    /// no logins. `never`: whoever reaches the server can do everything.
    #[arg(long, value_enum, default_value_t = LoginMode::Auto, value_name = "WHEN")]
    login: LoginMode,
    /// A name people reach the server by, such as the proxy's public name
    /// (repeat it, or separate names with commas). The server answers only
    /// requests for its IP address, `localhost` and these names, so a page on
    /// another site can't reach it by pointing a name of its own at it.
    #[arg(long, value_name = "NAME", value_delimiter = ',')]
    allowed_host: Vec<String>,
    #[arg(long, default_value_t = 8080)]
    port: u16,
    /// Threads per run [default: all CPU cores].
    #[arg(short, long)]
    threads: Option<usize>,
    /// Turns roles on: the header the reverse proxy sets with the user's
    /// groups (e.g. `X-Forwarded-Groups`). Users in a modeler group can build
    /// and publish models; everyone else only builds and compares scenarios.
    /// The proxy signs people in then, not this server.
    #[arg(long)]
    role_header: Option<String>,
    /// The groups, in the role header, of people who build models
    /// (comma-separated).
    #[arg(long, default_value = "modeler", value_delimiter = ',')]
    modelers: Vec<String>,
    /// The most replications a run may ask for, resampling included; a
    /// bigger one is refused, so a typo can't hold the server for days.
    #[arg(long, default_value_t = 10_000, value_name = "N")]
    max_replications: u32,
    /// The longest a replication may simulate, warm-up included, in days.
    #[arg(long, default_value_t = 3650.0, value_name = "DAYS")]
    max_simulated_days: f64,
    /// The most parts in a model at once: a run that passes it stops with an
    /// error, before parts piling up without end take all the memory.
    #[arg(long, default_value_t = simulancer_engine::MOST_PARTS, value_name = "N")]
    max_parts: u64,
}

/// How big a run the server takes: see `--max-replications`,
/// `--max-simulated-days` and `--max-parts`.
#[derive(Clone, Copy)]
pub struct Limits {
    pub replications: u32,
    pub simulated_days: f64,
    pub parts: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            replications: 10_000,
            simulated_days: 3650.0,
            parts: simulancer_engine::MOST_PARTS,
        }
    }
}

/// A run's folder name: `<seconds>-<n>`. Returns `n`.
fn run_number(name: &str) -> Option<u64> {
    let (a, b) = name.split_once('-')?;
    (!a.is_empty() && a.chars().all(|c| c.is_ascii_digit()))
        .then(|| b.parse().ok())
        .flatten()
}

/// The finished runs and the comparisons an earlier start left in `runs`, and
/// the next free id number. A run folder without a `run.json` (it was queued or
/// running when the server stopped) is removed. One this version can't read
/// (written by another one, or damaged) is kept, out of the list: its results
/// are still good. Anything not named like a run is left alone.
fn restore(runs: &Path, projects: &Projects) -> (Vec<Job>, Vec<ComparisonJob>, u64) {
    let mut jobs = Vec::new();
    let mut removed = 0;
    let mut unreadable = Vec::new();
    let mut next = 1;
    for entry in fs::read_dir(runs).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(n) = entry.file_name().to_str().and_then(run_number) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        // Only a missing record says it's unfinished: one that can't be looked
        // at now (a folder's permissions, say) may be there.
        if matches!(path.join(RUN_RECORD).try_exists(), Ok(false)) {
            if fs::remove_dir_all(&path).is_ok() {
                removed += 1;
            }
            continue;
        }
        next = next.max(n + 1);
        match read_run(&path) {
            Ok(job) => jobs.push((job.queued_at, n, job)),
            Err(e) => unreadable.push(format!("{}: {e}", path.display())),
        }
    }
    if removed > 0 {
        let runs = if removed == 1 { "run" } else { "runs" };
        println!("removed {removed} unfinished {runs} from an earlier start");
    }
    if !unreadable.is_empty() {
        unreadable.sort();
        eprintln!("finished runs this version can't read, kept on disk but out of the list:");
        for run in &unreadable {
            eprintln!("  {run}");
        }
    }
    jobs.sort_by_key(|(at, n, _)| (*at, *n));
    let jobs: Vec<Job> = jobs.into_iter().map(|(_, _, job)| job).collect();

    let mut comparisons = Vec::new();
    for entry in fs::read_dir(runs.join(COMPARISONS_DIR))
        .into_iter()
        .flatten()
        .flatten()
    {
        let Some(stored) = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| serde_json::from_str::<StoredComparison>(&text).ok())
        else {
            continue;
        };
        let Some(n) = stored
            .id
            .strip_prefix('c')
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        // What the version exposes is read again; a deleted project's comparisons stay out.
        let Ok((exposed, _)) = exposed_in(projects, &stored.project, Some(&stored.version)) else {
            continue;
        };
        next = next.max(n + 1);
        comparisons.push((
            n,
            ComparisonJob {
                id: stored.id,
                project: stored.project,
                version: stored.version,
                exposed,
                items: stored.items,
            },
        ));
    }
    comparisons.sort_by_key(|(n, _)| *n);
    let comparisons = comparisons.into_iter().map(|(_, c)| c).collect();
    (jobs, comparisons, next)
}

/// Keeps the model a run ran, and the data files it read (under
/// `inputs/`, at their paths), next to its results.
fn write_model(dir: &Path, job: &Job) -> std::io::Result<()> {
    fs::write(dir.join("model.yaml"), &job.model_text)?;
    for (path, text) in &job.data {
        let file = dir.join(RUN_INPUTS).join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file, text)?;
    }
    Ok(())
}

/// A finished run as its `run.json`, model and results describe it, or why it
/// can't be read.
fn read_run(dir: &Path) -> Result<Job, String> {
    let read = |file: &str| {
        fs::read_to_string(dir.join(file)).map_err(|e| format!("can't read {file}: {e}"))
    };
    let stored: StoredRun =
        serde_json::from_str(&read(RUN_RECORD)?).map_err(|e| format!("{RUN_RECORD}: {e}"))?;
    let model_text = read("model.yaml")?;
    let inputs = crate::files::KeptData(dir.join(RUN_INPUTS));
    let model = simulancer_model::load_with_data(&model_text, &inputs).map_err(|errors| {
        let first = errors.diagnostics().first();
        let why = first.map_or_else(|| "it has errors".to_string(), |d| d.message.clone());
        format!("model.yaml: {why}")
    })?;
    let (measures, done) = match stored.status {
        Status::Done => (
            Some(Arc::new(
                read_measures(&model, &dir.join("replications.csv"))
                    .ok_or("replications.csv doesn't have the model's measures")?,
            )),
            stored.total,
        ),
        Status::Failed => (None, 0),
        Status::Queued | Status::Running => {
            return Err(format!("{RUN_RECORD}: the run isn't finished"));
        }
    };
    Ok(Job {
        id: stored.id,
        label: stored.label,
        project: stored.project,
        version: stored.version,
        model,
        layout: None,
        model_text,
        data: Vec::new(),
        replications: stored.replications,
        total: stored.total,
        progress: Arc::new(AtomicU32::new(done)),
        cancel: Arc::new(AtomicBool::new(false)),
        status: stored.status,
        error: stored.error,
        files: stored.files,
        queued_at: stored.queued_at,
        measures,
        simulancer_version: stored.simulancer_version,
    })
}

/// A run's measures, one value per replication, from its `replications.csv`
/// (values there are written exactly, so comparisons come out the same).
fn read_measures(model: &Model, csv: &Path) -> Option<Vec<Measure>> {
    let mut measures = measures::collect(&model.spec, &model.outputs, &[]);
    let text = fs::read_to_string(csv).ok()?;
    for line in text.lines().skip(1) {
        let [replication, object_type, object, name, _, value] =
            <[&str; 6]>::try_from(line.split(',').collect::<Vec<_>>()).ok()?;
        let measure = measures
            .iter_mut()
            .find(|m| m.object_type == object_type && m.object == object && m.name == name)?;
        if replication.parse::<usize>().ok()? != measure.values.len() + 1 {
            return None;
        }
        measure.values.push(if value.is_empty() {
            f64::NAN
        } else {
            value.parse().ok()?
        });
    }
    Some(measures)
}

pub fn serve(args: &ServeArgs) -> Result<(), String> {
    projects::git(std::path::Path::new("."), &["--version"])
        .map_err(|e| format!("simulancer serve needs git to version projects: {e}"))?;
    let projects_dir = args.data.join("projects");
    let runs_dir = args.data.join("runs");
    // A new data folder starts empty: projects start from templates or blank.
    for dir in [&projects_dir, &runs_dir] {
        fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
    }
    let projects = Projects::new(projects_dir);
    let scenarios = Scenarios::new(args.data.join("scenarios"));
    let roles = match &args.role_header {
        None => None,
        Some(name) => Some(Roles {
            header: name
                .parse()
                .map_err(|_| format!("`{name}` isn't a valid header name"))?,
            modelers: args
                .modelers
                .iter()
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .collect(),
        }),
    };
    if let Some(r) = &roles {
        println!(
            "roles on: modelers are the groups {} in {}",
            r.modelers.join(", "),
            r.header
        );
    }
    let login = if args.login.on(args.host, roles.is_some())? {
        Some(Login::new(Accounts::open(&args.data)?))
    } else {
        None
    };
    let code = login.as_ref().and_then(|l| l.accounts().code());
    let hosts = Hosts::new(&args.allowed_host)?;
    if !hosts.names().is_empty() {
        println!("also answering to {}", hosts.names().join(", "));
    }
    let state = AppState::start(projects, scenarios, runs_dir, thread_count(args.threads))
        .with_roles(roles)
        .with_login(login)
        .with_hosts(hosts)
        .with_limits(Limits {
            replications: args.max_replications,
            simulated_days: args.max_simulated_days,
            parts: args.max_parts,
        });
    let address = SocketAddr::new(args.host, args.port);
    let runtime = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind(address)
            .await
            .map_err(|e| format!("can't listen on {address}: {e}"))?;
        println!("serving {} on http://{address}", args.data.display());
        if let Some(code) = code {
            println!(
                "no accounts yet: open the page and make the administrator's with the code {code}"
            );
        }
        let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
        axum::serve(listener, app)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .map_err(|e| e.to_string())
    })
}

/// Ctrl+C, or SIGTERM (what systemd and Docker send to stop a service).
async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    println!("shutting down");
}

pub fn router(state: Arc<AppState>) -> Router {
    // The pages' scripts, styles and icons, each at its own name.
    let assets = WEB
        .iter()
        .filter(|(name, _, _)| !name.ends_with(".html"))
        .fold(Router::new(), |router, (name, _, _)| {
            router.route(&format!("/{name}"), get(asset(name)))
        });
    assets
        .route("/", get(page("index.html")))
        .route("/modeling", get(page("modeling.html")))
        .route("/simulation", get(page("simulation.html")))
        .route("/documentation", get(page("documentation.html")))
        .route("/login", get(page("login.html")))
        .route("/account", get(page("account.html")))
        .route("/favicon.ico", get(asset("favicon-32.png")))
        .route("/docs", get(docs_folder))
        .route("/docs/", get(docs_home))
        .route("/docs/{*path}", get(docs_page))
        .route("/api/v1/health", get(health))
        .route("/api/v1/me", get(me))
        .merge(login::routes())
        .route("/api/v1/projects", get(list_projects).post(create_project))
        .route("/api/v1/templates", get(list_templates))
        .route(
            "/api/v1/projects/{id}",
            get(get_project)
                .patch(update_project)
                .delete(delete_project),
        )
        .route("/api/v1/projects/{id}/archive", post(archive_project))
        .route("/api/v1/projects/{id}/restore", post(restore_project))
        .route("/api/v1/projects/{id}/check", post(check))
        .route("/api/v1/projects/{id}/save", post(save))
        .route("/api/v1/projects/{id}/publish", post(publish))
        .route("/api/v1/projects/{id}/pages/rename", post(rename_page))
        .route("/api/v1/projects/{id}/images", get(list_images))
        .route(
            "/api/v1/projects/{id}/images/{name}",
            get(get_image)
                .put(put_image)
                .delete(delete_image)
                .layer(DefaultBodyLimit::max(2 * IMAGE_LIMIT)),
        )
        .route(
            "/api/v1/projects/{id}/data",
            get(list_data)
                .post(add_data)
                .layer(DefaultBodyLimit::max(FIT_LIMIT)),
        )
        .route(
            "/api/v1/projects/{id}/data/{name}",
            axum::routing::delete(delete_data),
        )
        .route(
            "/api/v1/projects/{id}/scenarios",
            get(list_scenarios).post(create_scenario),
        )
        .route(
            "/api/v1/projects/{id}/scenarios/{scenario}",
            axum::routing::put(update_scenario).delete(delete_scenario),
        )
        .route(
            "/api/v1/comparisons",
            get(list_comparisons).post(start_comparison),
        )
        .route("/api/v1/comparisons/{id}", get(get_comparison))
        .route(
            "/api/v1/comparisons/{id}/results.xlsx",
            get(comparison_workbook),
        )
        .route("/api/v1/select", post(select_step))
        .route("/api/v1/runs", get(list_runs).post(start_run))
        .route("/api/v1/runs/{id}", get(get_run).delete(delete_run))
        .route("/api/v1/runs/{id}/files/{name}", get(get_run_file))
        .route(
            "/api/v1/fit",
            post(fit_data).layer(DefaultBodyLimit::max(FIT_LIMIT)),
        )
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&state),
            enforce_access,
        ))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&state),
            keep_other_sites_out,
        ))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// Answers only requests for a name the server knows, takes changes only
/// from its own pages, and lets no other site frame them (see `guard`).
async fn keep_other_sites_out(
    State(state): State<Arc<AppState>>,
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let authority = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(str::to_string)
        .or_else(|| request.uri().authority().map(|a| a.to_string()));
    let refused = {
        let hosts = state.hosts.lock().expect("hosts lock");
        guard::refusal(
            &hosts,
            request.method(),
            authority.as_deref(),
            request.headers(),
        )
    };
    let mut response = match refused {
        Some(message) => error(StatusCode::FORBIDDEN, message),
        None => next.run(request).await,
    };
    guard::protect(response.headers_mut());
    response
}

/// With accounts on, answers only who's signed in. Keeps everyone to the
/// projects and pages they have access to, and tells handlers who's asking.
async fn enforce_access(
    State(state): State<Arc<AppState>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let viewer = match state.login() {
        None => match state.role(request.headers()) {
            Role::Modeler => Viewer::Anyone,
            Role::Decider => Viewer::Decider,
        },
        Some(_) if login::open_to_all(request.method(), request.uri().path()) => {
            return next.run(request).await;
        }
        Some(login) => match login.who(request.headers()) {
            Ok(Some(who)) => Viewer::Person(who),
            Ok(None) => return login::sign_in_first(request.uri()),
            Err(refused) => return refused.into_response(),
        },
    };
    if let Err(refusal) = state.lets(&viewer, request.method(), request.uri()) {
        return refusal;
    }
    request.extensions_mut().insert(viewer);
    next.run(request).await
}

/// Who's asking, for the pages. What they may do in a project comes with it.
async fn me(axum::Extension(viewer): axum::Extension<Viewer>) -> Response {
    Json(match viewer {
        Viewer::Anyone => json!({ "role": "modeler", "login": false }),
        Viewer::Decider => json!({ "role": "decider", "login": false }),
        Viewer::Person(p) => {
            json!({ "role": if p.admin { "admin" } else { "user" }, "login": true, "name": p.name })
        }
    })
    .into_response()
}

fn no_project(id: &str, pages: &str) -> String {
    format!("there's no project `{id}`, or you don't have access to {pages}: ask whoever made it")
}

// --- the documentation, from the folder next to the binary --------------------

/// `/docs` without its slash: the site's links are relative to `/docs/`.
async fn docs_folder() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "docs/")]).into_response()
}

async fn docs_home(State(state): State<Arc<AppState>>, uri: axum::http::Uri) -> Response {
    let docs = state.docs.lock().expect("docs lock").clone();
    docs_site::serve(docs.as_deref(), "", uri.query())
}

async fn docs_page(
    State(state): State<Arc<AppState>>,
    UrlPath(path): UrlPath<String>,
    uri: axum::http::Uri,
) -> Response {
    let docs = state.docs.lock().expect("docs lock").clone();
    docs_site::serve(docs.as_deref(), &path, uri.query())
}

// --- web pages: plain HTML/CSS/JS and the icon, compiled into the binary -----

/// Files of `web/`: (name, media type, contents).
macro_rules! web_files {
    ($($media:ident: $($name:literal),+;)+) => {
        &[$($(($name, $media, include_bytes!(concat!("web/", $name))),)+)+]
    };
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const PNG: &str = "image/png";

const WEB: &[(&str, &str, &[u8])] = web_files! {
    HTML:
        "index.html",
        "modeling.html",
        "simulation.html",
        "documentation.html",
        "login.html",
        "account.html";
    CSS:
        "common.css";
    JS:
        "art.js",
        "common.js",
        "theme.js",
        "index.js",
        "login.js",
        "account.js",
        "modeling/state.js",
        "modeling/project.js",
        "modeling/runs.js",
        "modeling/page.js",
        "modeling/objects.js",
        "modeling/doc-links.js",
        "modeling/layout.js",
        "modeling/diagram.js",
        "modeling/zoom.js",
        "modeling/drag.js",
        "modeling/fields.js",
        "modeling/distributions.js",
        "modeling/formulas.js",
        "modeling/data.js",
        "modeling/properties.js",
        "modeling/sources.js",
        "modeling/servers.js",
        "modeling/queues.js",
        "modeling/routing.js",
        "modeling/costs.js",
        "modeling/part-types.js",
        "modeling/attributes.js",
        "modeling/resources.js",
        "modeling/vehicles.js",
        "modeling/schedules.js",
        "modeling/measures.js",
        "modeling/definitions.js",
        "modeling/decisions.js",
        "modeling/start.js",
        "simulation.js",
        "documentation.js";
    PNG:
        "favicon-32.png",
        "icon-180.png";
};

/// Whether a path is one of the pages' scripts, styles or pictures: the
/// same for everyone, so the sign-in page can use them.
pub fn is_asset(path: &str) -> bool {
    path.strip_prefix('/').is_some_and(|name| {
        name == "favicon.ico"
            || (!name.ends_with(".html") && WEB.iter().any(|(known, _, _)| *known == name))
    })
}

fn serve_web(name: &str) -> Response {
    let (_, media_type, body) = WEB.iter().find(|(n, _, _)| *n == name).expect("known file");
    (
        [
            (header::CONTENT_TYPE, *media_type),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        *body,
    )
        .into_response()
}

fn page(name: &'static str) -> impl Fn() -> std::future::Ready<Response> + Clone {
    move || std::future::ready(serve_web(name))
}

fn asset(name: &'static str) -> impl Fn() -> std::future::Ready<Response> + Clone {
    page(name)
}

// --- state and the run queue -------------------------------------------------

pub struct AppState {
    projects: Projects,
    scenarios: Scenarios,
    runs: PathBuf,
    threads: usize,
    jobs: Mutex<Vec<Job>>,
    comparisons: Mutex<Vec<ComparisonJob>>,
    queue: mpsc::Sender<String>,
    next_id: AtomicU64,
    /// Who may change models, when the proxy says (`--role-header`).
    roles: Mutex<Option<Roles>>,
    /// The server's own accounts, when people sign in here.
    login: Mutex<Option<Arc<Login>>>,
    /// The built documentation next to the binary, served at `/docs/`.
    docs: Mutex<Option<PathBuf>>,
    limits: Mutex<Limits>,
    /// The names it answers to besides addresses and `localhost`.
    hosts: Mutex<Hosts>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Queued,
    Running,
    Done,
    Failed,
}

#[derive(Clone)]
struct Job {
    id: String,
    label: String,
    project: String,
    /// `working` (the engineer's current model) or a published version.
    version: String,
    model: Model,
    layout: Option<Layout>,
    /// The exact model text that ran, kept with the results.
    model_text: String,
    /// The data files it read (path, contents), kept with the results too.
    data: Vec<(String, String)>,
    replications: Option<u32>,
    total: u32,
    progress: Arc<AtomicU32>,
    /// Set by `DELETE /runs/{id}` to stop a running run.
    cancel: Arc<AtomicBool>,
    status: Status,
    error: Option<String>,
    files: Vec<String>,
    /// When it was asked for, in seconds since 1970 (shown as a date).
    queued_at: u64,
    /// Once done: every measure, one value per replication (for comparisons).
    measures: Option<Arc<Vec<Measure>>>,
    /// The SimuLancer version that ran it (None: before runs kept it).
    simulancer_version: Option<String>,
}

/// This SimuLancer's version, which each run keeps.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// A finished run's file that brings it back after a restart.
const RUN_RECORD: &str = "run.json";
/// Where comparisons are kept, inside the runs folder.
const COMPARISONS_DIR: &str = "comparisons";

/// What `run.json` keeps of a run; the model and the measures are read back
/// from `model.yaml` and `replications.csv` next to it.
#[derive(Serialize, Deserialize)]
struct StoredRun {
    id: String,
    label: String,
    project: String,
    version: String,
    replications: Option<u32>,
    total: u32,
    status: Status,
    error: Option<String>,
    files: Vec<String>,
    queued_at: u64,
    #[serde(default)]
    simulancer_version: Option<String>,
}

impl Job {
    /// Whether it ran a published version, not someone's work in progress.
    fn published(&self) -> bool {
        self.version != "working"
    }

    fn stored(&self) -> StoredRun {
        StoredRun {
            id: self.id.clone(),
            label: self.label.clone(),
            project: self.project.clone(),
            version: self.version.clone(),
            replications: self.replications,
            total: self.total,
            status: self.status,
            error: self.error.clone(),
            files: self.files.clone(),
            queued_at: self.queued_at,
            simulancer_version: self.simulancer_version.clone(),
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "project": self.project,
            "version": self.version,
            "status": self.status,
            "progress": { "done": self.progress.load(Ordering::Relaxed), "total": self.total },
            "error": self.error,
            "files": self.files,
            "queued_at": self.queued_at,
        })
    }
}

impl AppState {
    /// Creates the state and starts the worker thread that runs queued jobs.
    pub fn start(
        projects: Projects,
        scenarios: Scenarios,
        runs: PathBuf,
        threads: usize,
    ) -> Arc<AppState> {
        let (queue, jobs_ready) = mpsc::channel::<String>();
        projects.clear_stale_locks();
        let (jobs, comparisons, next_id) = restore(&runs, &projects);
        let state = Arc::new(AppState {
            projects,
            scenarios,
            runs,
            threads,
            jobs: Mutex::new(jobs),
            comparisons: Mutex::new(comparisons),
            queue,
            next_id: AtomicU64::new(next_id),
            roles: Mutex::new(None),
            login: Mutex::new(None),
            docs: Mutex::new(docs_site::beside_executable()),
            limits: Mutex::new(Limits::default()),
            hosts: Mutex::new(Hosts::default()),
        });
        let worker = Arc::clone(&state);
        thread::spawn(move || {
            for id in jobs_ready {
                worker.run_job(&id);
            }
        });
        state
    }

    /// Whether a run of the project is queued or running.
    fn has_unfinished_runs(&self, project: &str) -> bool {
        self.jobs
            .lock()
            .expect("jobs lock")
            .iter()
            .any(|j| j.project == project && matches!(j.status, Status::Queued | Status::Running))
    }

    /// Removes the finished runs and the comparisons of a project that no
    /// longer exists, from the lists and from disk, so a new project with the
    /// same id starts with none. Comparison files are read from disk, since a
    /// restart leaves an archived project's comparisons out of the list.
    fn forget_project(&self, project: &str) -> Result<(), String> {
        self.comparisons
            .lock()
            .expect("comparisons lock")
            .retain(|c| c.project != project);
        let runs: Vec<String> = {
            let mut jobs = self.jobs.lock().expect("jobs lock");
            let (gone, kept) = std::mem::take(&mut *jobs).into_iter().partition(|j| {
                j.project == project && matches!(j.status, Status::Done | Status::Failed)
            });
            *jobs = kept;
            gone.into_iter().map(|j: Job| j.id).collect()
        };
        let mut problems = Vec::new();
        for id in runs {
            match fs::remove_dir_all(self.runs.join(&id)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    problems.push(format!("run `{id}`: {e}"));
                }
                _ => {}
            }
        }
        for entry in fs::read_dir(self.runs.join(COMPARISONS_DIR))
            .into_iter()
            .flatten()
            .flatten()
        {
            let theirs = fs::read_to_string(entry.path())
                .ok()
                .and_then(|text| serde_json::from_str::<StoredComparison>(&text).ok())
                .is_some_and(|c| c.project == project);
            if theirs && let Err(e) = fs::remove_file(entry.path()) {
                problems.push(format!("{}: {e}", entry.path().display()));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "can't remove all of project `{project}`'s results: {}",
                problems.join("; ")
            ))
        }
    }

    /// Sets how big a run may be.
    pub fn with_limits(self: Arc<Self>, limits: Limits) -> Arc<Self> {
        *self.limits.lock().expect("limits lock") = limits;
        self
    }

    /// Whether a run fits the server's limits; if not, why, in the model's terms.
    fn within_limits(&self, model: &Model, replications: Option<u32>) -> Result<(), String> {
        let limits = *self.limits.lock().expect("limits lock");
        let e = &model.spec.experiment;
        let asked = replications.unwrap_or(e.replications);
        let total = u64::from(asked) * (1 + u64::from(e.input_resamples.unwrap_or(0)));
        if total > u64::from(limits.replications) {
            let resampling = if total > u64::from(asked) {
                format!(" ({asked} for each of the data's resamples and the run itself)")
            } else {
                String::new()
            };
            return Err(format!(
                "this run asks for {total} replications{resampling}; this server runs at most {} (`--max-replications`)",
                limits.replications
            ));
        }
        let days = (e.warmup.as_secs_f64() + e.run_length.as_secs_f64()) / 86_400.0;
        if days > limits.simulated_days {
            return Err(format!(
                "each replication would simulate {} days, warm-up included; this server simulates at most {} (`--max-simulated-days`)",
                days.round(),
                limits.simulated_days
            ));
        }
        Ok(())
    }

    /// Turns roles on (or off, with None).
    pub fn with_hosts(self: Arc<Self>, hosts: Hosts) -> Arc<Self> {
        *self.hosts.lock().expect("hosts lock") = hosts;
        self
    }

    pub fn with_login(self: Arc<Self>, login: Option<Login>) -> Arc<Self> {
        *self.login.lock().expect("login lock") = login.map(Arc::new);
        self
    }

    pub fn login(&self) -> Option<Arc<Login>> {
        self.login.lock().expect("login lock").clone()
    }

    pub fn with_roles(self: Arc<Self>, roles: Option<Roles>) -> Arc<Self> {
        *self.roles.lock().expect("roles lock") = roles;
        self
    }

    /// Serves the documentation from another folder (tests).
    #[cfg(test)]
    fn with_docs(self: Arc<Self>, docs: Option<PathBuf>) -> Arc<Self> {
        *self.docs.lock().expect("docs lock") = docs;
        self
    }

    pub fn project_exists(&self, id: &str) -> Result<(), String> {
        self.projects.dir(id).map(|_| ())
    }

    /// Whether a request goes through, or the answer that refuses it.
    fn lets(
        &self,
        viewer: &Viewer,
        method: &axum::http::Method,
        uri: &axum::http::Uri,
    ) -> Result<(), Response> {
        // A run or a comparison one can't see answers as if it weren't there.
        let gone = |what: &str, id: &str| error(StatusCode::NOT_FOUND, format!("no {what} `{id}`"));
        match need(method, uri.path(), uri.query()) {
            Need::Nothing => Ok(()),
            Need::Unlisted if viewer.may_all() => Ok(()),
            Need::Unlisted => Err(error(StatusCode::NOT_FOUND, "there's nothing here")),
            Need::Project(id, door) if viewer.may(id).open(door) => Ok(()),
            Need::Project(id, door) => {
                let pages = match door {
                    Door::Modeling => "its Modeling page",
                    Door::Simulation => "its Simulation page",
                    Door::Either => "it",
                    Door::Manage => "managing it",
                };
                let message = no_project(id, pages);
                if uri.path().starts_with("/api/") {
                    return Err(error(StatusCode::FORBIDDEN, message));
                }
                Err((
                    StatusCode::FORBIDDEN,
                    [(header::CONTENT_TYPE, HTML)],
                    format!(
                        "<!doctype html><meta charset=utf-8><title>SimuLancer</title>\
                         <p style=\"font: 16px system-ui; margin: 40px\">{} \
                         <a href=\"./\">Back to the projects</a></p>",
                        message.replace('&', "&amp;").replace('<', "&lt;")
                    ),
                )
                    .into_response())
            }
            Need::Run(id, remove) => {
                let jobs = self.jobs.lock().expect("jobs lock");
                let Some(job) = jobs.iter().find(|j| j.id == id) else {
                    return Err(gone("run", id));
                };
                let may = viewer.may(&job.project);
                if !may.see(job.published()) {
                    return Err(gone("run", id));
                }
                if remove && !may.modeling {
                    return Err(error(
                        StatusCode::FORBIDDEN,
                        no_project(&job.project, "its Modeling page"),
                    ));
                }
                Ok(())
            }
            Need::Comparison(id) => {
                let comparisons = self.comparisons.lock().expect("comparisons lock");
                let project = comparisons.iter().find(|c| c.id == id).map(|c| &c.project);
                match project {
                    Some(p) if viewer.may(p).simulation => Ok(()),
                    _ => Err(gone("comparison", id)),
                }
            }
        }
    }

    fn role(&self, headers: &axum::http::HeaderMap) -> Role {
        self.roles
            .lock()
            .expect("roles lock")
            .as_ref()
            .map_or(Role::Modeler, |r| r.role(headers))
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Job)) {
        let mut jobs = self.jobs.lock().expect("jobs lock");
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            f(job);
        }
    }

    fn run_job(&self, id: &str) {
        let Some(job) = self
            .jobs
            .lock()
            .expect("jobs lock")
            .iter()
            .find(|j| j.id == id)
            .cloned()
        else {
            return;
        };
        self.update(id, |j| j.status = Status::Running);
        let out_dir = self.runs.join(id);
        // The results the project shows on the Simulation page are key results too.
        let version = (job.version != "working").then_some(job.version.as_str());
        let key_results: Vec<KeyResult> = exposed_in(&self.projects, &job.project, version)
            .map(|(exposed, _)| exposed.results)
            .unwrap_or_default()
            .into_iter()
            .map(|r| KeyResult {
                label: r.label,
                object: r.object,
                measure: r.measure,
            })
            .collect();
        let data = crate::files::MemData(&job.data);
        let resample = |b: u32| crate::files::resampled(&job.model_text, &data, b);
        // A bug the run hits fails that run, not the queue: the worker goes on to the next.
        let result = caught(|| {
            runner::execute(
                &job.model,
                &RunOptions {
                    replications: job.replications,
                    threads: self.threads,
                    log_replication: 1,
                    layout: job.layout.as_ref(),
                    progress: Some(&job.progress),
                    limits: simulancer_engine::Limits {
                        parts: self.limits.lock().expect("limits lock").parts,
                        cancel: Some(&job.cancel),
                    },
                    key_results: &key_results,
                    resampled: Some(&resample),
                },
                &out_dir,
            )
        })
        .and_then(|outcome| {
            write_model(&out_dir, &job).map_err(|e| format!("can't write the model: {e}"))?;
            Ok(outcome)
        });
        if job.cancel.load(Ordering::Relaxed) {
            // Cancelled: `DELETE /runs/{id}` took it off the list; its folder goes too.
            remove_cancelled(id, &out_dir);
            return;
        }
        if result.is_err() {
            // A failed run keeps its model too, so it can be listed after a restart.
            let _ = fs::create_dir_all(&out_dir).and_then(|()| write_model(&out_dir, &job));
        }
        let mut finished = job;
        match result {
            Ok(outcome) => {
                finished.status = Status::Done;
                finished.files = outcome
                    .files
                    .iter()
                    .filter_map(|f| f.file_name()?.to_str().map(String::from))
                    .chain(["model.yaml".to_string()])
                    .collect();
                finished.measures = Some(Arc::new(
                    outcome.measures.into_iter().map(|(m, _)| m).collect(),
                ));
            }
            Err(error) => {
                finished.status = Status::Failed;
                finished.error = Some(error);
            }
        }
        self.finish(finished, &out_dir);
    }

    /// Lists a run as finished once everything it keeps is on disk, `run.json`
    /// last: whoever sees it finished can delete it, or stop the server.
    fn finish(&self, finished: Job, out_dir: &Path) {
        let id = finished.id.clone();
        let text =
            serde_json::to_string_pretty(&finished.stored()).expect("a run record is plain data");
        if let Err(e) = fs::write(out_dir.join(RUN_RECORD), text) {
            eprintln!("run {id} won't be kept after a restart: can't write {RUN_RECORD}: {e}");
        }
        let mut deleted = true;
        self.update(&id, |j| {
            *j = finished;
            deleted = false;
        });
        if deleted {
            // Deleted while its results were being written.
            remove_cancelled(&id, out_dir);
        }
    }
}

/// Removes what a cancelled run wrote.
fn remove_cancelled(id: &str, out_dir: &Path) {
    if let Err(e) = fs::remove_dir_all(out_dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("can't remove cancelled run {id}'s folder: {e}");
    }
}

// --- errors ------------------------------------------------------------------

/// Runs `f`, turning a panic (a bug in SimuLancer) into an error that says so.
fn caught<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| Err(internal_error(p.as_ref())))
}

/// The message of a run that stopped on a bug in SimuLancer, from the panic's payload.
fn internal_error(payload: &(dyn std::any::Any + Send)) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    format!(
        "the run stopped on an error in SimuLancer itself ({detail}); please report it with the model at https://github.com/castle-suite/SimuLancer/issues"
    )
}

pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

fn not_found_or_bad(message: String) -> Response {
    let status = if message.starts_with("no project") || message.contains("has no version") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    error(status, message)
}

/// A problem with a model: the change it comes from (if any), or the file and line.
fn problem(change: Option<&str>, file: Option<&str>, d: &Diagnostic) -> Value {
    json!({
        "change": change,
        "file": file,
        "line": d.position.map(|p| p.line),
        "column": d.position.map(|p| p.column),
        "message": d.message.strip_prefix("with this change: ").unwrap_or(&d.message),
    })
}

fn invalid(errors: Vec<Value>) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "ok": false, "error": "the model has errors", "errors": errors })),
    )
        .into_response()
}

// --- loading a project's model -------------------------------------------------

/// A project's model at a version, with changes applied and checked.
struct Loaded {
    project: ProjectFile,
    model: Model,
    /// The model as YAML: the file itself, or the file with the changes applied.
    text: String,
    layout: Option<Layout>,
    /// The data files the model read: path and contents.
    data: Vec<(String, String)>,
}

/// Reads the data files a project's model names (`file:`), at a version or
/// from the working copy, and keeps what it read: a run stores them with
/// its results.
pub(crate) struct ProjectData<'a> {
    projects: &'a Projects,
    id: &'a str,
    version: Option<&'a str>,
    read: std::cell::RefCell<BTreeMap<String, String>>,
}

impl<'a> ProjectData<'a> {
    fn new(projects: &'a Projects, id: &'a str, version: Option<&'a str>) -> Self {
        ProjectData {
            projects,
            id,
            version,
            read: Default::default(),
        }
    }

    /// The files read: path and contents.
    fn files(self) -> Vec<(String, String)> {
        self.read.into_inner().into_iter().collect()
    }
}

impl DataFiles for ProjectData<'_> {
    fn read(&self, path: &str) -> Result<String, String> {
        simulancer_model::check_data_path(path)?;
        if let Some(text) = self.read.borrow().get(path) {
            return Ok(text.clone());
        }
        let (file, _) = crate::workbook::split(path);
        let bytes = self
            .projects
            .read_optional_bytes(self.id, self.version, file)?
            .ok_or_else(|| format!("the project has no data file `{file}`"))?;
        let text = crate::workbook::read_data(path, bytes)?;
        self.read.borrow_mut().insert(path.into(), text.clone());
        Ok(text)
    }
}

/// Where a run keeps the data files its model read, at their paths.
const RUN_INPUTS: &str = "inputs";

/// Why a project's model couldn't be loaded.
enum LoadProblem {
    /// The request can't be served (no such project or version): a message.
    Request(String),
    /// The model has errors.
    Invalid(Vec<Value>),
}

impl LoadProblem {
    fn into_response(self) -> Response {
        match self {
            LoadProblem::Request(message) => not_found_or_bad(message),
            LoadProblem::Invalid(problems) => invalid(problems),
        }
    }
}

/// Loads `id` at `version` (`None`: the working copy) with `changes` applied.
fn load(
    state: &AppState,
    id: &str,
    version: Option<&str>,
    changes: &Map<String, Value>,
) -> Result<Loaded, LoadProblem> {
    load_with(state, id, version, changes, None)
}

/// Like [`load`], with a whole new layout (as JSON) instead of the saved one.
fn load_with(
    state: &AppState,
    id: &str,
    version: Option<&str>,
    changes: &Map<String, Value>,
    layout: Option<&Value>,
) -> Result<Loaded, LoadProblem> {
    let fail = |e: String| Err(LoadProblem::Request(e));
    let project = match state.projects.project_file(id, version) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let base = match state.projects.read(id, version, &project.model) {
        Ok(text) => text,
        Err(e) => return fail(e),
    };
    let model_file = project.model.clone();
    let data = ProjectData::new(&state.projects, id, version);
    let (model, text) = if changes.is_empty() {
        match simulancer_model::load_with_data(&base, &data) {
            Ok(model) => (model, base),
            Err(e) => {
                return Err(LoadProblem::Invalid(
                    e.diagnostics()
                        .iter()
                        .map(|d| problem(None, Some(&model_file), d))
                        .collect(),
                ));
            }
        }
    } else {
        apply_changes(&base, &model_file, changes, &data).map_err(LoadProblem::Invalid)?
    };
    // Expected results and observed values that can't be read are model errors too.
    let unreadable = [
        crate::expect::resolve(&model).err(),
        crate::observed::resolve(&model).err(),
    ];
    if let Some(problems) = unreadable.into_iter().flatten().reduce(|mut a, b| {
        a.extend(b);
        a
    }) {
        return Err(LoadProblem::Invalid(
            problems
                .into_iter()
                .map(|message| {
                    json!({ "change": null, "file": model_file, "line": null, "column": null, "message": message })
                })
                .collect(),
        ));
    }
    let layout_source = match layout {
        Some(tree) => Ok(Some(layout_text(tree, &project.model))),
        None => state
            .projects
            .read_optional(id, version, &project.layout_file()),
    };
    let layout = match layout_source {
        Ok(None) => None,
        Ok(Some(source)) => match simulancer_model::load_layout(&source, &model) {
            Ok((layout, _warnings)) => Some(layout),
            Err(e) => {
                let file = project.layout_file();
                return Err(LoadProblem::Invalid(
                    e.diagnostics()
                        .iter()
                        .map(|d| problem(None, Some(&file), d))
                        .collect(),
                ));
            }
        },
        Err(e) => return fail(e),
    };
    Ok(Loaded {
        project,
        model,
        text,
        layout,
        data: data.files(),
    })
}

/// A layout given as JSON (as `layout.json` or the file's own shape) as
/// layout file text.
fn layout_text(tree: &Value, model_file: &str) -> String {
    let mut tree = tree.clone();
    if let Some(map) = tree.as_object_mut() {
        // First in the file, as in every other.
        map.shift_remove("format");
        map.shift_insert(0, "format".into(), json!(simulancer_model::LAYOUT_FORMAT));
        map.insert("model".into(), json!(model_file));
        map.entry("units").or_insert(json!("m"));
        // Drop empty fields (`"model": null` on objects), and a fleet with
        // nothing to say.
        for section in ["objects", "conveyors", "vehicles", "entities", "resources"] {
            if let Some(items) = map.get_mut(section).and_then(Value::as_object_mut) {
                for item in items.values_mut().filter_map(Value::as_object_mut) {
                    item.retain(|_, v| !v.is_null());
                }
                items.retain(|_, v| v.as_object().is_none_or(|o| !o.is_empty()));
            }
        }
        for section in ["vehicles", "entities", "resources"] {
            if map
                .get(section)
                .and_then(Value::as_object)
                .is_some_and(|v| v.is_empty())
            {
                map.remove(section);
            }
        }
    }
    simulancer_model::to_yaml(&tree)
}

/// Applies changes (dotted path -> value) to a model's source. Errors name
/// the change they come from, so a UI can mark the right field.
fn apply_changes(
    base: &str,
    model_file: &str,
    changes: &Map<String, Value>,
    data: &dyn DataFiles,
) -> Result<(Model, String), Vec<Value>> {
    let one = |message: String| vec![json!({ "change": null, "file": null, "message": message })];
    if let Some(key) = changes.keys().find(|k| {
        k.is_empty()
            || !k
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
    }) {
        return Err(one(format!(
            "`{key}` is not a change path (names separated by dots)"
        )));
    }
    // The model keeps its own name: a scenario named after it.
    let name = simulancer_model::to_tree(base)
        .ok()
        .and_then(|t| t.get("name").and_then(Value::as_str).map(String::from))
        .unwrap_or_else(|| "model".into());
    let mut text = format!(
        "format: {}\nname: {}\nbase: {}\nchanges:\n",
        simulancer_model::SCENARIO_FORMAT,
        json!(name),
        json!(model_file)
    );
    let first_change_line = text.lines().count() as u64 + 1;
    // Quoted, since a period of the day (`...capacity.11:00-14:00`) has
    // colons in it.
    for (path, value) in changes {
        text += &format!("  {}: {value}\n", json!(path));
    }
    let keys: Vec<&String> = changes.keys().collect();
    let located = |diagnostics: &[Diagnostic]| -> Vec<Value> {
        diagnostics
            .iter()
            .map(|d| {
                let change = d
                    .position
                    .and_then(|p| p.line.checked_sub(first_change_line))
                    .and_then(|i| keys.get(i as usize))
                    .map(|k| k.as_str());
                let mut problem = problem(change, None, &Diagnostic::new(None, d.message.clone()));
                problem["path"] = json!(d.path);
                problem["span"] =
                    json!(d.span.map(|s| json!({ "start": s.start, "length": s.len })));
                problem
            })
            .collect()
    };
    let scenario = simulancer_model::parse_scenario(&text).map_err(|e| located(e.diagnostics()))?;
    match simulancer_model::load_scenario_with_data(&scenario, base, data) {
        Ok(model) => {
            let merged =
                simulancer_model::merge(&scenario, base).map_err(|e| located(e.diagnostics()))?;
            Ok((model, merged.text))
        }
        Err(ScenarioError::Scenario(e)) => Err(located(e.diagnostics())),
        Err(ScenarioError::Base(e)) => Err(e
            .diagnostics()
            .iter()
            .map(|d| problem(None, Some(model_file), d))
            .collect()),
    }
}

/// What a project exposes to managers at a version, and the problems with it.
fn exposed(
    state: &AppState,
    id: &str,
    version: Option<&str>,
) -> Result<(Exposed, Vec<String>), String> {
    exposed_in(&state.projects, id, version)
}

fn exposed_in(
    projects: &Projects,
    id: &str,
    version: Option<&str>,
) -> Result<(Exposed, Vec<String>), String> {
    let project = projects.project_file(id, version)?;
    let source = projects.read(id, version, &project.model)?;
    let (exposed, problems, _) =
        read_exposed(&project, &source, &ProjectData::new(projects, id, version));
    Ok((exposed, problems))
}

/// What a project file exposes for a model's source, the problems with it,
/// and the measures the model reports (none if the model has errors).
fn read_exposed(
    project: &ProjectFile,
    source: &str,
    data: &dyn DataFiles,
) -> (Exposed, Vec<String>, Vec<Measure>) {
    let model = simulancer_model::load_with_data(source, data).ok();
    let measures = model
        .as_ref()
        .map(|m| measures::collect(&m.spec, &m.outputs, &[]));
    let try_changes = |changes: &Map<String, Value>| -> Result<(), String> {
        apply_changes(source, &project.model, changes, data)
            .map(|_| ())
            .map_err(|errors| {
                errors
                    .iter()
                    .map(|e| match (e["change"].as_str(), e["message"].as_str()) {
                        (Some(change), Some(message)) => format!("`{change}`: {message}"),
                        (None, Some(message)) => message.to_string(),
                        _ => e.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
    };
    let words = model.as_ref().map(|m| m.words.clone()).unwrap_or_default();
    let target = measures.as_ref().map(|measures| Target {
        source,
        measures,
        try_changes: &try_changes,
        words: &words,
    });
    let (exposed, problems) =
        decisions::read(&project.decisions, &project.results, target.as_ref());
    (exposed, problems, measures.unwrap_or_default())
}

/// The measures a model reports, for picking results.
fn measures_json(measures: &[Measure]) -> Value {
    json!(
        measures
            .iter()
            .map(|m| json!({ "object_type": m.object_type, "object": m.object, "measure": m.name, "unit": m.unit }))
            .collect::<Vec<_>>()
    )
}

/// Problems in project.yaml, in the shape of model errors.
fn project_problems(problems: &[String]) -> Vec<Value> {
    problems
        .iter()
        .map(|message| json!({ "change": null, "file": PROJECT_FILE, "line": null, "column": null, "message": message }))
        .collect()
}

// --- fitting observed data --------------------------------------------------------

/// The largest CSV the Modeling page may send to be fitted.
const FIT_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
struct FitRequest {
    /// The file's name, for messages.
    #[serde(default)]
    name: Option<String>,
    /// The file's contents: CSV, or one value per line.
    #[serde(default)]
    text: String,
    /// An Excel workbook's bytes in base64, in place of `text`.
    #[serde(default)]
    base64: Option<String>,
    /// The workbook's sheet; needed with several sheets of data.
    #[serde(default)]
    sheet: Option<String>,
    /// A header name or a 1-based position; needed with several columns.
    #[serde(default)]
    column: Option<String>,
    /// The unit the values are in: s, min, h or d.
    #[serde(default = "default_fit_unit")]
    unit: String,
}

fn default_fit_unit() -> String {
    "min".into()
}

/// `simulancer fit` for the Modeling page: the file's columns, and once one
/// is chosen (or there's only one), the ranked candidates.
async fn fit_data(Json(mut request): Json<FitRequest>) -> Response {
    if !["s", "min", "h", "d"].contains(&request.unit.as_str()) {
        return error(
            StatusCode::BAD_REQUEST,
            format!("the unit is s, min, h or d, got `{}`", request.unit),
        );
    }
    let name = request.name.as_deref().unwrap_or("the file");
    // A workbook: the sheet asked for, or the only one with data; with
    // several, the page asks which.
    let mut sheets: Option<(Vec<String>, String)> = None;
    if let Some(b64) = &request.base64 {
        let all =
            match crate::workbook::decode_base64(b64).and_then(|b| crate::workbook::sheets(&b)) {
                Ok(all) => all,
                Err(e) => return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name}: {e}")),
            };
        let with_data: Vec<(String, String)> = all
            .into_iter()
            .filter(|(_, t)| !t.trim().is_empty())
            .collect();
        let names: Vec<String> = with_data.iter().map(|(n, _)| n.clone()).collect();
        let picked = match &request.sheet {
            Some(s) => with_data.into_iter().find(|(n, _)| n == s),
            None if with_data.len() == 1 => with_data.into_iter().next(),
            None if with_data.is_empty() => {
                return error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("{name} has no sheet with data"),
                );
            }
            None => {
                return Json(
                    json!({ "sheets": names, "sheet": null, "columns": [], "column": null }),
                )
                .into_response();
            }
        };
        let Some((sheet, text)) = picked else {
            return error(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(
                    "{name} has no sheet `{}` with data",
                    request.sheet.unwrap_or_default()
                ),
            );
        };
        request.text = text;
        sheets = Some((names, sheet));
    }
    let columns = fit::columns(&request.text);
    if columns.is_empty() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name} is empty"));
    }
    let column = match request.column {
        Some(c) => c,
        None if columns.len() == 1 => columns[0].clone(),
        // Let the page ask which column.
        None => {
            let mut answer = json!({ "columns": columns, "column": null });
            if let Some((names, sheet)) = &sheets {
                answer["sheets"] = json!(names);
                answer["sheet"] = json!(sheet);
            }
            return Json(answer).into_response();
        }
    };
    let values = match fit::parse_column(&request.text, name, Some(&column)) {
        Ok(values) => values,
        Err(message) => return error(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let unit = &request.unit;
    let (mean, sd, min, max) = fit::describe(&values);
    let candidates: Vec<Value> = fit::fit(&values, unit)
        .iter()
        .map(|c| {
            json!({
                "expression": c.expression,
                "ks": c.ks,
                "p": c.p,
                "mean": format!("{} {unit}", fit::short(c.mean)),
                "sd": format!("{} {unit}", fit::short(c.sd)),
            })
        })
        .collect();
    let t = |v: f64| format!("{} {unit}", fit::short(v));
    let mut answer = json!({
        "columns": columns,
        "column": column,
        "count": values.len(),
        "mean": t(mean),
        "sd": t(sd),
        "min": t(min),
        "max": t(max),
        "candidates": candidates,
        "empirical": (values.len() <= fit::EMPIRICAL_MAX).then(|| fit::empirical(&values, unit)),
        "empirical_max": fit::EMPIRICAL_MAX,
    });
    if let Some((names, sheet)) = sheets {
        answer["sheets"] = json!(names);
        answer["sheet"] = json!(sheet);
    }
    Json(answer).into_response()
}

// --- health ----------------------------------------------------------------------

/// For load balancers and monitoring: 200 while the server and its run
/// queue are up.
async fn health(State(state): State<Arc<AppState>>) -> Response {
    let jobs = state.jobs.lock().expect("jobs lock");
    let count = |s: Status| jobs.iter().filter(|j| j.status == s).count();
    Json(json!({
        "status": "ok",
        "version": VERSION,
        "runs": { "queued": count(Status::Queued), "running": count(Status::Running) },
    }))
    .into_response()
}

// --- projects --------------------------------------------------------------------

#[derive(Deserialize)]
struct ListProjectsQuery {
    #[serde(default)]
    archived: bool,
}

async fn list_projects(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Query(query): Query<ListProjectsQuery>,
) -> Response {
    if query.archived {
        let projects: Vec<Value> = state
            .projects
            .archived_ids()
            .iter()
            .filter(|id| viewer.may(id).manage)
            .filter_map(|id| {
                let file = state.projects.archived_project_file(id).ok()?;
                Some(json!({ "id": id, "name": file.name, "description": file.description }))
            })
            .collect();
        return Json(json!({ "projects": projects })).into_response();
    }
    // One that can't be opened (another version's format, say) is listed as
    // such, not left out as if it were gone.
    let mut unreadable: Vec<Value> = Vec::new();
    let projects: Vec<Value> = state
        .projects
        .ids()
        .iter()
        .map(|id| (id, viewer.may(id)))
        .filter(|(_, may)| may.open(Door::Either))
        .filter_map(|(id, may)| {
            let file = state
                .projects
                .project_file(id, None)
                .map_err(|e| {
                    if may.modeling {
                        unreadable.push(json!({ "id": id, "error": e }));
                    }
                })
                .ok()?;
            let latest = state.projects.latest_version(id).ok().flatten();
            // The rest is still the work of who builds the model.
            if !may.see(latest.is_some()) {
                return None;
            }
            Some(json!({
                "access": may,
                "id": id,
                "name": file.name,
                "description": file.description,
                "published": latest.map(|v| json!({ "name": v.name, "date": v.date, "message": v.message })),
            }))
        })
        .collect();
    Json(json!({ "projects": projects, "unreadable": unreadable })).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectDetails {
    name: Option<String>,
    /// Empty removes the description.
    description: Option<String>,
}

async fn update_project(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<ProjectDetails>,
) -> Response {
    let _writing = state.projects.writing();
    match state
        .projects
        .set_details(&id, body.name.as_deref(), body.description.as_deref())
    {
        Ok(saved) => {
            let file = match state.projects.project_file(&id, None) {
                Ok(f) => f,
                Err(e) => return not_found_or_bad(e),
            };
            Json(json!({ "id": id, "name": file.name, "description": file.description, "saved": saved }))
                .into_response()
        }
        Err(e) => not_found_or_bad(e),
    }
}

async fn archive_project(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let _writing = state.projects.writing();
    match state.projects.archive(&id) {
        Ok(()) => Json(json!({ "id": id, "archived": true })).into_response(),
        Err(e) if e.contains("already exists") => error(StatusCode::CONFLICT, e),
        Err(e) => not_found_or_bad(e),
    }
}

async fn restore_project(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let _writing = state.projects.writing();
    match state.projects.restore(&id) {
        Ok(()) => Json(json!({ "id": id, "archived": false })).into_response(),
        Err(e) if e.contains("already exists") => error(StatusCode::CONFLICT, e),
        Err(e) if e.starts_with("no archived project") => error(StatusCode::NOT_FOUND, e),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

/// Deletes an archived project with its scenarios, runs and comparisons. A
/// project on the list has to be archived first, and its runs finished.
async fn delete_project(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let _writing = state.projects.writing();
    if state.projects.dir(&id).is_ok() {
        return error(
            StatusCode::CONFLICT,
            format!("project `{id}` isn't archived; archive it before deleting it"),
        );
    }
    if state.has_unfinished_runs(&id) {
        return error(
            StatusCode::CONFLICT,
            format!("project `{id}` has runs that haven't finished; delete it when they're done"),
        );
    }
    match state.projects.delete_archived(&id) {
        Ok(()) => match state
            .scenarios
            .remove_all(&id)
            .and_then(|()| state.forget_project(&id))
            .and_then(|()| match state.login() {
                Some(login) => login.accounts().forget_project(&id).map_err(|r| r.1),
                None => Ok(()),
            }) {
            Ok(()) => StatusCode::NO_CONTENT.into_response(),
            Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
        },
        Err(e) if e.starts_with("no archived project") => error(StatusCode::NOT_FOUND, e),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateProject {
    id: String,
    name: Option<String>,
    /// An existing project to start from (its working copy). Without it
    /// or `template`, the project starts blank: a simple line to build on.
    from: Option<String>,
    /// A template to start from (`GET /api/v1/templates`); the project
    /// starts with it saved and published as v1.
    template: Option<String>,
}

/// The templates a project can start from.
async fn list_templates() -> Response {
    let templates: Vec<Value> = projects::TEMPLATES
        .iter()
        .map(|t| {
            let file = t.project_file();
            json!({ "id": t.id, "kind": t.kind, "name": file.name, "description": file.description, "tags": t.tags() })
        })
        .collect();
    Json(json!({ "templates": templates })).into_response()
}

async fn create_project(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(body): Json<CreateProject>,
) -> Response {
    if !viewer.may_create() {
        return error(StatusCode::FORBIDDEN, "making projects needs a modeler");
    }
    if let Some(from) = &body.from
        && !viewer.may(from).modeling
    {
        return error(StatusCode::FORBIDDEN, no_project(from, "its Modeling page"));
    }
    let _writing = state.projects.writing();
    if let Some(template) = &body.template {
        if body.from.is_some() {
            return error(
                StatusCode::BAD_REQUEST,
                "give `from` or `template`, not both",
            );
        }
        if !projects::TEMPLATES.iter().any(|t| t.id == template) {
            return error(StatusCode::NOT_FOUND, format!("no template `{template}`"));
        }
        return match projects::create_from_template(
            &state.projects,
            &body.id,
            template,
            body.name.as_deref(),
        ) {
            Ok(()) => created(&state, &body.id, &viewer),
            Err(e) if e.contains("already exists") => error(StatusCode::CONFLICT, e),
            Err(e) => error(StatusCode::BAD_REQUEST, e),
        };
    }
    let name = body.name.clone().unwrap_or_else(|| body.id.clone());
    let (files, message) = match &body.from {
        None => (
            projects::blank(&body.id, &name),
            "Started blank".to_string(),
        ),
        Some(from) => {
            let source = match state.projects.project_file(from, None) {
                Ok(p) => p,
                Err(e) => return not_found_or_bad(e),
            };
            let mut project = source.clone();
            project.name = name;
            let mut files = vec![(PROJECT_FILE.to_string(), project.to_text())];
            for file in [
                source.model.clone(),
                source.layout_file(),
                DOCUMENTATION_FILE.into(),
            ] {
                if let Ok(Some(text)) = state.projects.read_optional(from, None, &file) {
                    files.push((file, text));
                }
            }
            for (page, text) in state.projects.doc_pages(from, None).unwrap_or_default() {
                files.push((page_file(&page), text));
            }
            (files, format!("Created from {from}"))
        }
    };
    let mut files: Vec<(String, Vec<u8>)> = files
        .into_iter()
        .map(|(name, text)| (name, text.into_bytes()))
        .collect();
    // A copy shows the same images.
    if let Some(from) = &body.from {
        for (name, _) in state.projects.images(from).unwrap_or_default() {
            let file = format!("{IMAGES_DIR}/{name}");
            if let Ok(Some(bytes)) = state.projects.read_bytes(from, None, &file) {
                files.push((file, bytes));
            }
        }
        // And its model reads the same data.
        let data = match state.projects.data_paths(from) {
            Ok(paths) => paths,
            Err(e) => return not_found_or_bad(e),
        };
        for file in data {
            match state.projects.read_bytes(from, None, &file) {
                Ok(Some(bytes)) => files.push((file, bytes)),
                Ok(None) => {}
                Err(e) => return not_found_or_bad(e),
            }
        }
    }
    match state.projects.create(&body.id, &files, &message) {
        Ok(()) => created(&state, &body.id, &viewer),
        Err(e) if e.contains("already exists") => error(StatusCode::CONFLICT, e),
        Err(e) => error(StatusCode::BAD_REQUEST, e),
    }
}

/// A new project's answer. Results still kept under its id belong to a project
/// deleted before deleting took them along, so they go.
fn created(state: &AppState, id: &str, viewer: &Viewer) -> Response {
    if let Err(e) = state.forget_project(id) {
        eprintln!("{e}");
    }
    if let (Some(login), Some(who)) = (state.login(), viewer.person())
        && let Err(refused) = login.accounts().own(id, &who.name)
    {
        return refused.into_response();
    }
    (StatusCode::CREATED, Json(json!({ "id": id }))).into_response()
}

#[derive(Deserialize)]
struct VersionQuery {
    /// `latest`, `v3`, or absent for the engineer's working copy.
    version: Option<String>,
}

async fn get_project(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<VersionQuery>,
) -> Response {
    let version = query.version.as_deref();
    let may = viewer.may(&id);
    if !may.see(version.is_some()) {
        return error(
            StatusCode::FORBIDDEN,
            "the working copy is for who builds the model: ask for a published version, like `?version=latest`",
        );
    }
    let resolved = match version {
        None => None,
        Some(v) => match state.projects.version_tag(&id, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
    };
    let project = match state.projects.project_file(&id, resolved.as_deref()) {
        Ok(p) => p,
        Err(e) => return not_found_or_bad(e),
    };
    let source = state
        .projects
        .read(&id, resolved.as_deref(), &project.model)
        .unwrap_or_default();
    // The name and description are the project's, whichever version is shown.
    let current = match &resolved {
        Some(_) => state
            .projects
            .project_file(&id, None)
            .unwrap_or_else(|_| project.clone()),
        None => project.clone(),
    };
    let mut body = json!({
        "id": id,
        "access": may,
        "name": current.name,
        "description": current.description,
        "version": resolved.clone().unwrap_or_else(|| "working".into()),
        "model_file": project.model,
        "source": source,
        "tree": simulancer_model::to_tree(&source).unwrap_or(Value::Null),
        "versions": state.projects.versions(&id).unwrap_or_default(),
    });
    if resolved.is_none() {
        body["history"] = json!(state.projects.history(&id).unwrap_or_default());
    }
    let documentation = state
        .projects
        .read_optional(&id, resolved.as_deref(), DOCUMENTATION_FILE)
        .ok()
        .flatten()
        .unwrap_or_default();
    body["documentation_html"] = json!(markdown::to_html(&documentation));
    body["documentation"] = json!(documentation);
    body["pages"] = pages_json(&state, &id, resolved.as_deref());
    let (exposed, problems, measures) = read_exposed(
        &project,
        &source,
        &ProjectData::new(&state.projects, &id, resolved.as_deref()),
    );
    body["project_file"] = json!(project);
    body["measures"] = measures_json(&measures);
    body["decisions"] = json!(exposed.decisions);
    body["results"] = json!(exposed.results);
    body["decision_problems"] = json!(problems);
    match load(&state, &id, resolved.as_deref(), &Map::new()) {
        Ok(loaded) => {
            body["valid"] = json!(true);
            body["errors"] = json!([]);
            body["layout"] = loaded.layout.as_ref().map_or(Value::Null, layout_json);
        }
        Err(LoadProblem::Request(e)) => return not_found_or_bad(e),
        Err(LoadProblem::Invalid(problems)) => {
            body["valid"] = json!(false);
            body["errors"] = json!(problems);
            body["layout"] = Value::Null;
        }
    }
    Json(body).into_response()
}

/// The documentation's pages: the home page (`README.md`, even when there's
/// none yet), then the others by title.
fn pages_json(state: &AppState, id: &str, version: Option<&str>) -> Value {
    let home = state
        .projects
        .read_optional(id, version, DOCUMENTATION_FILE)
        .ok()
        .flatten()
        .unwrap_or_default();
    let suffix = version.map(|v| format!("?version={v}")).unwrap_or_default();
    let url = |name: &str| format!("{}{suffix}", image_url(id, name));
    let mut others: Vec<Value> = state
        .projects
        .doc_pages(id, version)
        .unwrap_or_default()
        .iter()
        .map(|(page, text)| page_json(page, text, &url))
        .collect();
    others.sort_by_key(|p| p["title"].as_str().unwrap_or_default().to_lowercase());
    let mut pages = vec![page_json("", &home, &url)];
    pages.extend(others);
    json!(pages)
}

/// Where the pages get an image of the project from (relative to the pages).
fn image_url(id: &str, name: &str) -> String {
    format!("api/v1/projects/{id}/images/{name}")
}

/// A page: its name ("" for the home page), file, title, Markdown, HTML, the
/// pages it links to and the images it shows.
fn page_json(page: &str, text: &str, url: markdown::ImageUrl) -> Value {
    let file = page_file(page);
    let rendered = markdown::render(text, &file, Some(url));
    let title = markdown::title(text).unwrap_or_else(|| {
        if page.is_empty() {
            "Home".into()
        } else {
            page.to_string()
        }
    });
    json!({
        "page": page,
        "file": file,
        "title": title,
        "text": text,
        "html": rendered.html,
        "links": rendered.links,
        "images": rendered.images,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    #[serde(default)]
    changes: Map<String, Value>,
    /// New `decisions` for project.yaml (replacing the saved ones).
    decisions: Option<Map<String, Value>>,
    /// New `results` for project.yaml.
    results: Option<Vec<Value>>,
    /// A whole new layout (the `*.layout.yaml` file as JSON).
    layout: Option<Value>,
    /// New documentation (`README.md`, in Markdown); empty removes it.
    documentation: Option<String>,
    /// New text for documentation pages: page name ("" for `README.md`) ->
    /// Markdown; empty or null removes the page.
    pages: Option<Map<String, Value>>,
    /// For saving: the text the pages had when they were opened (null for a
    /// new one). If one was saved with another since, nothing is saved.
    #[serde(default)]
    pages_before: BTreeMap<String, Option<String>>,
    /// For saving: what changed, in a few words.
    #[serde(default)]
    message: String,
}

impl Changes {
    /// The project file with the pending decisions and results.
    fn apply_to(&self, project: &mut ProjectFile) {
        if let Some(decisions) = &self.decisions {
            project.decisions = decisions.clone();
        }
        if let Some(results) = &self.results {
            project.results = results.clone();
        }
    }

    fn touches_project_file(&self) -> bool {
        self.decisions.is_some() || self.results.is_some()
    }

    /// The pages to change: (page, new text, or None to remove it).
    fn page_edits(&self) -> Result<Vec<(String, Option<String>)>, String> {
        let mut edits = Vec::new();
        if let Some(text) = &self.documentation {
            edits.push((String::new(), Some(text.clone())));
        }
        for (page, text) in self.pages.iter().flatten() {
            if !page.is_empty() && !valid_page(page) {
                return Err(format!(
                    "`{page}` isn't a page name: lowercase letters, digits, `-` and `_`"
                ));
            }
            let text = match text {
                Value::String(t) => Some(t.clone()),
                Value::Null => None,
                _ => return Err(format!("the page `{page}` must be Markdown text, or null")),
            };
            edits.retain(|(p, _)| p != page);
            edits.push((page.clone(), text));
        }
        Ok(edits)
    }
}

/// Checks pending changes (to the model, and to what managers may change)
/// against the working copy. Nothing is saved.
async fn check(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<Changes>,
) -> Response {
    let (ok, errors, mut project, source, warnings) =
        match load_with(&state, &id, None, &body.changes, body.layout.as_ref()) {
            Ok(loaded) => {
                // What the model alone says will go wrong when it runs.
                let warnings: Vec<String> = crate::overload::check(&loaded.model.spec)
                    .iter()
                    .map(|o| o.text(crate::duration))
                    .collect();
                (true, Vec::new(), loaded.project, loaded.text, warnings)
            }
            Err(LoadProblem::Request(e)) => return not_found_or_bad(e),
            Err(LoadProblem::Invalid(problems)) => {
                let project = match state.projects.project_file(&id, None) {
                    Ok(p) => p,
                    Err(e) => return not_found_or_bad(e),
                };
                // The model has errors: only the structure of decisions is checked.
                (false, problems, project, String::new(), Vec::new())
            }
        };
    body.apply_to(&mut project);
    let (exposed, problems, _) = read_exposed(
        &project,
        &source,
        &ProjectData::new(&state.projects, &id, None),
    );
    let mut response = json!({
        "ok": ok,
        "errors": errors,
        "decisions": exposed.decisions,
        "results": exposed.results,
        "decision_problems": problems,
        "warnings": warnings,
    });
    if let Some(text) = &body.documentation {
        response["documentation_html"] = json!(markdown::to_html(text));
    }
    let edits = match body.page_edits() {
        Ok(edits) => edits,
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    if body.pages.is_some() {
        let pages: Map<String, Value> = edits
            .iter()
            .filter_map(|(page, text)| {
                let url = |name: &str| image_url(&id, name);
                let rendered = markdown::render(text.as_deref()?, &page_file(page), Some(&url));
                Some((
                    page.clone(),
                    json!({ "html": rendered.html, "links": rendered.links, "images": rendered.images }),
                ))
            })
            .collect();
        response["pages"] = json!(pages);
    }
    Json(response).into_response()
}

/// The pages whose saved text isn't the one given: someone saved them since.
fn changed_since<'a>(
    state: &AppState,
    id: &str,
    before: &'a BTreeMap<String, Option<String>>,
) -> Result<Vec<&'a str>, String> {
    let mut changed = Vec::new();
    for (page, before) in before {
        if !page.is_empty() && !valid_page(page) {
            return Err(format!(
                "`{page}` isn't a page name: lowercase letters, digits, `-` and `_`"
            ));
        }
        let now = state.projects.read_optional(id, None, &page_file(page))?;
        // The home page is there, empty, before anyone writes it.
        if now.unwrap_or_default() != before.as_deref().unwrap_or_default() {
            changed.push(page.as_str());
        }
    }
    Ok(changed)
}

/// Applies pending changes to the working copy and saves a version (a commit).
async fn save(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<Changes>,
) -> Response {
    if body.changes.is_empty()
        && !body.touches_project_file()
        && body.layout.is_none()
        && body.documentation.is_none()
        && body.pages.as_ref().is_none_or(Map::is_empty)
    {
        return error(
            StatusCode::BAD_REQUEST,
            "nothing to save: there are no changes",
        );
    }
    let _writing = state.projects.writing();
    match changed_since(&state, &id, &body.pages_before) {
        Ok(pages) if pages.is_empty() => {}
        Ok(pages) => {
            let files: Vec<String> = pages.iter().map(|p| page_file(p)).collect();
            let message = format!(
                "nothing was saved: {} changed since you opened the documentation",
                files.join(", ")
            );
            return (
                StatusCode::CONFLICT,
                Json(json!({ "error": message, "pages_changed": pages })),
            )
                .into_response();
        }
        Err(e) => return not_found_or_bad(e),
    }
    let loaded = match load_with(&state, &id, None, &body.changes, body.layout.as_ref()) {
        Ok(l) => l,
        Err(problem) => return problem.into_response(),
    };
    let mut project = loaded.project.clone();
    body.apply_to(&mut project);
    let project_text = project.to_text();
    let mut files = vec![(loaded.project.model.as_str(), Some(loaded.text.as_str()))];
    if body.touches_project_file() {
        files.push((PROJECT_FILE, Some(project_text.as_str())));
    }
    let layout_file = loaded.project.layout_file();
    let layout_text = body
        .layout
        .as_ref()
        .map(|tree| layout_text(tree, &loaded.project.model));
    if let Some(text) = &layout_text {
        files.push((layout_file.as_str(), Some(text.as_str())));
    }
    let pages: Vec<(String, Option<String>)> = match body.page_edits() {
        Ok(edits) => edits
            .into_iter()
            .map(|(page, text)| {
                let text = text
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| t.trim_end().to_string() + "\n");
                (page_file(&page), text)
            })
            .collect(),
        Err(e) => return error(StatusCode::BAD_REQUEST, e),
    };
    for (file, text) in &pages {
        files.push((file.as_str(), text.as_deref()));
    }
    match state.projects.save(&id, &files, &body.message) {
        Ok(commit) => {
            let problems = exposed(&state, &id, None).map_or_else(|e| vec![e], |(_, p)| p);
            Json(json!({ "ok": true, "saved": commit, "decision_problems": problems }))
                .into_response()
        }
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

/// The largest image the documentation takes, and all of a project's images
/// together: the repository stays small (#179).
const IMAGE_LIMIT: usize = 5 * 1024 * 1024;
const PROJECT_IMAGES_LIMIT: u64 = 50 * 1024 * 1024;

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The images in the working copy, and the limits.
async fn list_images(State(state): State<Arc<AppState>>, UrlPath(id): UrlPath<String>) -> Response {
    match state.projects.images(&id) {
        Ok(images) => Json(json!({
            "images": images
                .iter()
                .map(|(name, size)| json!({ "name": name, "size": size }))
                .collect::<Vec<_>>(),
            "limit": IMAGE_LIMIT,
            "project_limit": PROJECT_IMAGES_LIMIT,
        }))
        .into_response(),
        Err(e) => not_found_or_bad(e),
    }
}

/// An image, from the working copy or a published version (`?version=v3`).
/// Served only if it is the image its name says, and never sniffed as
/// anything else.
async fn get_image(
    State(state): State<Arc<AppState>>,
    UrlPath((id, name)): UrlPath<(String, String)>,
    Query(query): Query<VersionQuery>,
) -> Response {
    let Some(kind) = image_type(&name) else {
        return error(StatusCode::NOT_FOUND, format!("`{name}` isn't an image"));
    };
    let version = query.version.as_deref();
    match state
        .projects
        .read_bytes(&id, version, &format!("{IMAGES_DIR}/{name}"))
    {
        Ok(Some(bytes)) if is_image(kind, &bytes) => (
            [
                (header::CONTENT_TYPE, kind),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                (header::CONTENT_SECURITY_POLICY, "default-src 'none'"),
                // A published version's image never changes; the working copy's can.
                (
                    header::CACHE_CONTROL,
                    if version.is_some() {
                        "private, max-age=86400"
                    } else {
                        "no-cache"
                    },
                ),
            ],
            bytes,
        )
            .into_response(),
        Ok(_) => error(StatusCode::NOT_FOUND, format!("there's no image `{name}`")),
        Err(e) => not_found_or_bad(e),
    }
}

/// Adds (or replaces) an image in `docs/images/`, the body being the file,
/// and saves a version.
async fn put_image(
    State(state): State<Arc<AppState>>,
    UrlPath((id, name)): UrlPath<(String, String)>,
    body: axum::body::Bytes,
) -> Response {
    let Some(kind) = image_type(&name) else {
        return error(
            StatusCode::BAD_REQUEST,
            format!(
                "`{name}` can't be an image's name: lowercase letters, digits, `-` and `_`, then .png, .jpg, .gif or .webp (SVG isn't taken)"
            ),
        );
    };
    if body.len() > IMAGE_LIMIT {
        return error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "{name} is {}: an image can be at most {}. Make it smaller (1600 px wide is plenty) and add it again.",
                megabytes(body.len() as u64),
                megabytes(IMAGE_LIMIT as u64)
            ),
        );
    }
    if !is_image(kind, &body) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            format!("{name} isn't a {} file", kind[6..].to_uppercase()),
        );
    }
    let _writing = state.projects.writing();
    let images = match state.projects.images(&id) {
        Ok(images) => images,
        Err(e) => return not_found_or_bad(e),
    };
    let others: u64 = images
        .iter()
        .filter(|(n, _)| n != &name)
        .map(|(_, s)| s)
        .sum();
    if others + body.len() as u64 > PROJECT_IMAGES_LIMIT {
        return error(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "the project's images would take {}: they can take at most {}. Remove the ones no page shows, or make them smaller.",
                megabytes(others + body.len() as u64),
                megabytes(PROJECT_IMAGES_LIMIT)
            ),
        );
    }
    let path = format!("{IMAGES_DIR}/{name}");
    let replaced = images.iter().any(|(n, _)| n == &name);
    let message = format!("{} {path}", if replaced { "Replaced" } else { "Added" });
    match state
        .projects
        .save_files(&id, &[(path.as_str(), Some(&body[..]))], &message)
    {
        Ok(commit) => Json(json!({ "ok": true, "saved": commit, "name": name })).into_response(),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

/// Removes an image and saves a version. Earlier versions keep it.
async fn delete_image(
    State(state): State<Arc<AppState>>,
    UrlPath((id, name)): UrlPath<(String, String)>,
) -> Response {
    let path = format!("{IMAGES_DIR}/{name}");
    let _writing = state.projects.writing();
    match state.projects.read_bytes(&id, None, &path) {
        Ok(Some(_)) if image_type(&name).is_some() => {}
        Ok(_) => return error(StatusCode::NOT_FOUND, format!("there's no image `{name}`")),
        Err(e) => return not_found_or_bad(e),
    }
    match state
        .projects
        .save_files(&id, &[(path.as_str(), None)], &format!("Removed {path}"))
    {
        Ok(commit) => Json(json!({ "ok": true, "saved": commit })).into_response(),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenamePage {
    /// The page's name now (not the home page).
    from: String,
    /// Its new name: its file becomes `docs/<to>.md`.
    to: String,
    /// Its new title, written as its first heading.
    title: Option<String>,
    #[serde(default)]
    message: String,
}

/// Renames a documentation page and saves a version: its file, its title, and
/// the links to it in every other page.
async fn rename_page(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<RenamePage>,
) -> Response {
    let (from, to) = (body.from.as_str(), body.to.as_str());
    if from.is_empty() {
        return error(
            StatusCode::BAD_REQUEST,
            "the home page (README.md) keeps its name",
        );
    }
    for name in [from, to] {
        if !valid_page(name) {
            return error(
                StatusCode::BAD_REQUEST,
                format!("`{name}` isn't a page name: lowercase letters, digits, `-` and `_`"),
            );
        }
    }
    let _writing = state.projects.writing();
    let pages = match state.projects.doc_pages(&id, None) {
        Ok(pages) => pages,
        Err(e) => return not_found_or_bad(e),
    };
    let Some((_, text)) = pages.iter().find(|(p, _)| p == from) else {
        return error(StatusCode::NOT_FOUND, format!("there's no page `{from}`"));
    };
    if to != from && pages.iter().any(|(p, _)| p == to) {
        return error(
            StatusCode::CONFLICT,
            format!("there's already a page `{to}`"),
        );
    }
    let old_title = markdown::title(text).unwrap_or_else(|| from.to_string());
    let mut own =
        markdown::retarget_links(text, &page_file(from), from, to).unwrap_or_else(|| text.clone());
    if let Some(title) = body
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        own = markdown::retitle(&own, title);
    }
    let mut files: Vec<(String, Option<String>)> = Vec::new();
    if to != from {
        files.push((page_file(from), None));
    }
    files.push((page_file(to), Some(own.clone())));
    let home = state
        .projects
        .read_optional(&id, None, DOCUMENTATION_FILE)
        .ok()
        .flatten();
    let others = home
        .map(|t| (String::new(), t))
        .into_iter()
        .chain(pages.iter().filter(|(p, _)| p != from).cloned());
    for (page, text) in others {
        let file = page_file(&page);
        if let Some(fixed) = markdown::retarget_links(&text, &file, from, to) {
            files.push((file, Some(fixed)));
        }
    }
    let new_title = markdown::title(&own).unwrap_or_else(|| to.to_string());
    let message = if body.message.trim().is_empty() {
        format!("Renamed the page “{old_title}” to “{new_title}”")
    } else {
        body.message.clone()
    };
    let refs: Vec<(&str, Option<&str>)> = files
        .iter()
        .map(|(file, text)| (file.as_str(), text.as_deref()))
        .collect();
    match state.projects.save(&id, &refs, &message) {
        Ok(commit) => Json(json!({ "ok": true, "saved": commit, "page": to })).into_response(),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publish {
    #[serde(default)]
    message: String,
}

/// Publishes the last saved version for managers. It must be a valid model.
async fn publish(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<Publish>,
) -> Response {
    let _writing = state.projects.writing();
    if let Err(problem) = load(&state, &id, None, &Map::new()) {
        return problem.into_response();
    }
    match exposed(&state, &id, None) {
        Err(e) => return not_found_or_bad(e),
        Ok((_, problems)) if !problems.is_empty() => {
            return invalid(project_problems(&problems));
        }
        Ok(_) => {}
    }
    match state.projects.publish(&id, &body.message) {
        Ok(version) => Json(json!({ "ok": true, "published": version })).into_response(),
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

// --- data files -------------------------------------------------------------------

/// The data files of a project's working copy, as the Data tab lists them.
fn data_json(state: &AppState, id: &str) -> Result<Value, String> {
    let files = state.projects.data_files(id)?;
    Ok(json!(
        files
            .iter()
            .map(|(path, text)| {
                // The first lines, as they are, for a preview.
                let preview: Vec<&str> = text.lines().take(6).collect();
                json!({
                    "path": path,
                    "name": path.rsplit('/').next(),
                    "bytes": text.len(),
                    "rows": simulancer_model::data_rows(text),
                    "columns": simulancer_model::data_columns(text),
                    "preview": preview,
                })
            })
            .collect::<Vec<_>>()
    ))
}

async fn list_data(State(state): State<Arc<AppState>>, UrlPath(id): UrlPath<String>) -> Response {
    match data_json(&state, &id) {
        Ok(files) => Json(json!({ "files": files })).into_response(),
        Err(e) => not_found_or_bad(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AddData {
    /// The file's name, without a folder: it goes in `data/`.
    name: String,
    /// The file's contents, for a text file.
    #[serde(default)]
    text: Option<String>,
    /// The file's bytes in base64, for an Excel workbook (`.xlsx`).
    #[serde(default)]
    base64: Option<String>,
}

/// Adds (or replaces) a data file in the project's `data/` folder and saves
/// it as a version at once: a data file has no unsaved state.
async fn add_data(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<AddData>,
) -> Response {
    let name = body.name.trim();
    if name.contains(['/', '\\']) {
        return error(
            StatusCode::BAD_REQUEST,
            "a data file's name has no folder in it",
        );
    }
    // The files to save: (name, text). A workbook becomes a CSV file per
    // sheet with data; one sent to replace a CSV file gives its first sheet.
    let files: Vec<(String, String)> = match (&body.base64, &body.text) {
        (Some(b64), _) => {
            let bytes = match crate::workbook::decode_base64(b64) {
                Ok(b) => b,
                Err(e) => return error(StatusCode::BAD_REQUEST, e),
            };
            let made = if name.to_ascii_lowercase().ends_with(".xlsx") {
                crate::workbook::as_data_files(name, &bytes)
            } else {
                crate::workbook::sheet_csv(&bytes, None).map(|text| vec![(name.to_string(), text)])
            };
            match made {
                Ok(files) => files,
                Err(e) => return error(StatusCode::UNPROCESSABLE_ENTITY, e),
            }
        }
        (None, Some(text)) => vec![(name.to_string(), text.clone())],
        (None, None) => {
            return error(
                StatusCode::BAD_REQUEST,
                "a data file needs `text` or `base64`",
            );
        }
    };
    let mut paths = Vec::new();
    for (file, text) in &files {
        let path = format!("{DATA_DIR}/{file}");
        if let Err(e) = simulancer_model::check_data_path(&path) {
            return error(StatusCode::BAD_REQUEST, e);
        }
        if crate::workbook::is_workbook(&path) {
            return error(
                StatusCode::BAD_REQUEST,
                format!("send {file} as `base64`: a workbook is saved as CSV files, a sheet each"),
            );
        }
        if simulancer_model::data_columns(text).is_empty() {
            return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{file} is empty"));
        }
        paths.push(path);
    }
    let _writing = state.projects.writing();
    let replaced = matches!(
        state.projects.read_optional(&id, None, &paths[0]),
        Ok(Some(_))
    );
    let from = if files.len() > 1 || files[0].0 != name {
        format!(" (from {name})")
    } else {
        String::new()
    };
    let message = format!(
        "{} {}{from}",
        if replaced { "Replaced" } else { "Added" },
        paths.join(", ")
    );
    let changes: Vec<(&str, Option<&str>)> = paths
        .iter()
        .zip(&files)
        .map(|(p, (_, t))| (p.as_str(), Some(t.as_str())))
        .collect();
    match state.projects.save(&id, &changes, &message) {
        Ok(commit) => match data_json(&state, &id) {
            Ok(files) => {
                Json(json!({ "ok": true, "saved": commit, "files": files })).into_response()
            }
            Err(e) => not_found_or_bad(e),
        },
        Err(e) => match state.projects.dir(&id) {
            Err(e) => not_found_or_bad(e),
            Ok(_) => error(StatusCode::CONFLICT, e),
        },
    }
}

/// Removes a data file the saved model doesn't read, and saves a version.
async fn delete_data(
    State(state): State<Arc<AppState>>,
    UrlPath((id, name)): UrlPath<(String, String)>,
) -> Response {
    let path = format!("{DATA_DIR}/{name}");
    if let Err(e) = simulancer_model::check_data_path(&path) {
        return error(StatusCode::BAD_REQUEST, e);
    }
    if let (workbook, Some(_)) = crate::workbook::split(&path) {
        return error(
            StatusCode::BAD_REQUEST,
            format!("a sheet can't be removed on its own: it's part of the workbook {workbook}"),
        );
    }
    let _writing = state.projects.writing();
    let project = match state.projects.project_file(&id, None) {
        Ok(p) => p,
        Err(e) => return not_found_or_bad(e),
    };
    if !matches!(state.projects.read_optional(&id, None, &path), Ok(Some(_))) {
        return error(
            StatusCode::NOT_FOUND,
            format!("the project has no `{path}`"),
        );
    }
    let model = state
        .projects
        .read(&id, None, &project.model)
        .unwrap_or_default();
    if model.contains(&path) {
        return error(
            StatusCode::CONFLICT,
            format!("the saved model reads {path}: change what uses it and save first"),
        );
    }
    match state
        .projects
        .save(&id, &[(path.as_str(), None)], &format!("Removed {path}"))
    {
        Ok(commit) => match data_json(&state, &id) {
            Ok(files) => {
                Json(json!({ "ok": true, "saved": commit, "files": files })).into_response()
            }
            Err(e) => not_found_or_bad(e),
        },
        Err(e) => error(StatusCode::CONFLICT, e),
    }
}

// --- runs ------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunRequest {
    project: String,
    /// `latest`, `v3`, or absent for the working copy.
    version: Option<String>,
    /// Changes to apply first (unsaved edits, or a scenario).
    #[serde(default)]
    changes: Map<String, Value>,
    /// A whole new layout, for unsaved edits that add or move objects.
    layout: Option<Value>,
    /// Overrides the model's number of replications.
    replications: Option<u32>,
    /// A name for the run; defaults to the project and version.
    label: Option<String>,
}

async fn start_run(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(request): Json<RunRequest>,
) -> Response {
    let as_published =
        request.version.is_some() && request.changes.is_empty() && request.layout.is_none();
    if !viewer.may(&request.project).see(as_published) {
        return error(
            StatusCode::FORBIDDEN,
            no_project(
                &request.project,
                "its Modeling page, which running the working copy or changes takes",
            ),
        );
    }
    if request.replications == Some(0) {
        return error(StatusCode::BAD_REQUEST, "`replications` must be at least 1");
    }
    let version = match request.version.as_deref() {
        None => None,
        Some(v) => match state.projects.version_tag(&request.project, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
    };
    let loaded = match load_with(
        &state,
        &request.project,
        version.as_deref(),
        &request.changes,
        request.layout.as_ref(),
    ) {
        Ok(l) => l,
        Err(problem) => return problem.into_response(),
    };
    if let Err(e) = state.within_limits(&loaded.model, request.replications) {
        return error(StatusCode::UNPROCESSABLE_ENTITY, e);
    }
    let version_name = version.unwrap_or_else(|| "working".into());
    let label = request.label.clone().unwrap_or_else(|| {
        let changed = if request.changes.is_empty() {
            ""
        } else {
            " (with changes)"
        };
        format!("{} {version_name}{changed}", loaded.project.name)
    });
    match enqueue(
        &state,
        &request.project,
        version_name,
        label,
        loaded,
        request.replications,
    ) {
        Ok(id) => {
            let jobs = state.jobs.lock().expect("jobs lock");
            let job = jobs.iter().find(|j| j.id == id).expect("just queued");
            (StatusCode::ACCEPTED, Json(job.to_json())).into_response()
        }
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// Queues a run and returns its id.
fn enqueue(
    state: &AppState,
    project: &str,
    version: String,
    label: String,
    loaded: Loaded,
    replications: Option<u32>,
) -> Result<String, String> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let id = format!("{secs}-{}", state.next_id.fetch_add(1, Ordering::Relaxed));
    let job = Job {
        id: id.clone(),
        label,
        project: project.to_string(),
        version,
        // Resampling the observed data runs the replications again for each resample.
        total: replications.unwrap_or(loaded.model.spec.experiment.replications)
            * (1 + loaded.model.spec.experiment.input_resamples.unwrap_or(0)),
        model: loaded.model,
        layout: loaded.layout,
        model_text: loaded.text,
        data: loaded.data,
        replications,
        progress: Arc::new(AtomicU32::new(0)),
        cancel: Arc::new(AtomicBool::new(false)),
        status: Status::Queued,
        error: None,
        files: Vec::new(),
        queued_at: secs,
        measures: None,
        simulancer_version: Some(VERSION.into()),
    };
    state.jobs.lock().expect("jobs lock").push(job);
    state
        .queue
        .send(id.clone())
        .map_err(|_| "the run queue has stopped".to_string())?;
    Ok(id)
}

/// A queued, running or finished run of exactly this model, to reuse. Not
/// one with its data resampled, whose total counts every resample's
/// replications, nor one of another SimuLancer version, whose results may
/// differ for reasons that aren't the scenario's.
fn same_run(
    state: &AppState,
    project: &str,
    version: &str,
    loaded: &Loaded,
    replications: Option<u32>,
) -> Option<String> {
    let wanted = replications.unwrap_or(loaded.model.spec.experiment.replications);
    state
        .jobs
        .lock()
        .expect("jobs lock")
        .iter()
        .rev()
        .find(|j| {
            j.project == project
                && j.version == version
                && j.total == wanted
                && j.replications
                    .unwrap_or(j.model.spec.experiment.replications)
                    == wanted
                && j.simulancer_version.as_deref() == Some(VERSION)
                && j.status != Status::Failed
                && j.model_text == loaded.text
        })
        .map(|j| j.id.clone())
}

async fn list_runs(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
) -> Response {
    let jobs = state.jobs.lock().expect("jobs lock");
    let runs: Vec<Value> = jobs
        .iter()
        .rev()
        .filter(|j| viewer.may(&j.project).see(j.published()))
        .map(Job::to_json)
        .collect();
    Json(json!({ "runs": runs })).into_response()
}

async fn get_run(State(state): State<Arc<AppState>>, UrlPath(id): UrlPath<String>) -> Response {
    let jobs = state.jobs.lock().expect("jobs lock");
    match jobs.iter().find(|j| j.id == id) {
        Some(job) => Json(job.to_json()).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no run `{id}`")),
    }
}

/// Removes a run and its result folder. A queued run never starts; a running
/// one stops once the replications it's on finish, and the worker removes its
/// folder then. Comparisons using it then say the run is gone.
async fn delete_run(State(state): State<Arc<AppState>>, UrlPath(id): UrlPath<String>) -> Response {
    {
        let mut jobs = state.jobs.lock().expect("jobs lock");
        let Some(i) = jobs.iter().position(|j| j.id == id) else {
            return error(StatusCode::NOT_FOUND, format!("no run `{id}`"));
        };
        let job = jobs.remove(i);
        if matches!(job.status, Status::Queued | Status::Running) {
            // The worker may be starting it this moment: the flag stops it either way.
            job.cancel.store(true, Ordering::Relaxed);
            return StatusCode::NO_CONTENT.into_response();
        }
    }
    match fs::remove_dir_all(state.runs.join(&id)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("can't remove the results of run `{id}`: {e}"),
        ),
        _ => StatusCode::NO_CONTENT.into_response(),
    }
}

/// Result files a run can have, and their media types.
const RUN_FILES: &[(&str, &str)] = &[
    ("report.html", "text/html; charset=utf-8"),
    ("summary.json", "application/json"),
    ("replications.csv", "text/csv; charset=utf-8"),
    ("replications.parquet", "application/vnd.apache.parquet"),
    ("over_time.json", "application/json"),
    ("events.jsonl", "application/x-ndjson"),
    ("events.parquet", "application/vnd.apache.parquet"),
    ("layout.json", "application/json"),
    ("model.yaml", "text/yaml; charset=utf-8"),
];

/// An Excel workbook to download, named for what it holds.
fn workbook_response(sheets: &[crate::excel::Sheet], file: &str) -> Response {
    match crate::excel::write(sheets) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, XLSX.to_string()),
                (header::CONTENT_DISPOSITION, attachment(file)),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("can't write the workbook: {e}"),
        ),
    }
}

const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The header that downloads a file under a name. Headers are ASCII: a name
/// with accents goes percent-encoded (RFC 6266), after a plain one for
/// whatever doesn't read that.
fn attachment(file: &str) -> String {
    let plain = file.replace(|c: char| !c.is_ascii(), "_");
    if plain == file {
        return format!("attachment; filename=\"{file}\"");
    }
    let mut encoded = String::new();
    for b in file.bytes() {
        if b.is_ascii_alphanumeric() || b"-._".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded += &format!("%{b:02X}");
        }
    }
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

/// A file name from what people see: letters, digits and dashes.
fn file_slug(text: &str) -> String {
    let slug: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    slug.split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Every measure with its summary over the replications.
fn summarized(measures: &[Measure]) -> Vec<(Measure, simulancer_engine::stats::Summary)> {
    measures
        .iter()
        .map(|m| {
            (
                m.clone(),
                simulancer_engine::stats::Summary::of(&m.values, crate::output::CONFIDENCE),
            )
        })
        .collect()
}

/// A finished run as a workbook: the project's key results, every measure
/// and every replication (#218).
fn run_workbook(state: &AppState, id: &str) -> Response {
    let job = state
        .jobs
        .lock()
        .expect("jobs lock")
        .iter()
        .find(|j| j.id == id)
        .cloned();
    let Some(job) = job else {
        return error(StatusCode::NOT_FOUND, format!("no run `{id}`"));
    };
    let Some(measures) = job.measures.clone() else {
        return error(
            StatusCode::NOT_FOUND,
            format!("run `{id}` has no results (yet)"),
        );
    };
    let summaries = summarized(&measures);
    let version = (job.version != "working").then_some(job.version.as_str());
    let specs = exposed_in(&state.projects, &job.project, version)
        .map(|(exposed, _)| exposed.results)
        .unwrap_or_default();
    let key: Vec<crate::excel::Key> = specs
        .iter()
        .filter_map(|spec| {
            let (m, s) = summaries
                .iter()
                .find(|(m, _)| m.object == spec.object && m.name == spec.measure)?;
            Some(crate::excel::Key {
                label: &spec.label,
                measure: m,
                summary: *s,
            })
        })
        .collect();
    workbook_response(
        &crate::excel::run_sheets(&summaries, &key),
        &format!("{}.xlsx", file_slug(&job.label)),
    )
}

/// A finished comparison as a workbook: each alternative's key results
/// against the current setup, and every measure of each.
async fn comparison_workbook(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let comparison = state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .iter()
        .find(|c| c.id == id)
        .cloned();
    let Some(c) = comparison else {
        return error(StatusCode::NOT_FOUND, format!("no comparison `{id}`"));
    };
    let jobs = state.jobs.lock().expect("jobs lock").clone();
    let value = c.to_json(&jobs);
    if value["status"] != "done" {
        return error(
            StatusCode::CONFLICT,
            format!("comparison `{id}` hasn't finished"),
        );
    }
    let units = |object: &str, measure: &str| {
        c.exposed
            .results
            .iter()
            .find(|r| r.object == object && r.measure == measure)
            .map(|r| r.unit)
    };
    let mut sheets = crate::excel::comparison_sheets(&value, &units);
    // Every measure of each alternative, a sheet each.
    let mut names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
    for item in &c.items {
        let Some(measures) = jobs
            .iter()
            .find(|j| j.id == item.run)
            .and_then(|j| j.measures.clone())
        else {
            continue;
        };
        let Some(mut sheet) = crate::excel::run_sheets(&summarized(&measures), &[])
            .into_iter()
            .find(|s| s.name == "Measures")
        else {
            continue;
        };
        sheet.name = crate::excel::sheet_name(&item.name, &names);
        names.push(sheet.name.clone());
        sheets.push(sheet);
    }
    workbook_response(
        &sheets,
        &format!("{}-comparison.xlsx", file_slug(&c.project)),
    )
}

async fn get_run_file(
    State(state): State<Arc<AppState>>,
    UrlPath((id, name)): UrlPath<(String, String)>,
) -> Response {
    if name == "results.xlsx" {
        return run_workbook(&state, &id);
    }
    let known = state
        .jobs
        .lock()
        .expect("jobs lock")
        .iter()
        .any(|j| j.id == id);
    let Some((_, media_type)) = RUN_FILES.iter().find(|(n, _)| *n == name) else {
        return error(StatusCode::NOT_FOUND, format!("runs have no file `{name}`"));
    };
    if !known {
        return error(StatusCode::NOT_FOUND, format!("no run `{id}`"));
    }
    match fs::read(state.runs.join(&id).join(&name)) {
        Ok(bytes) => ([(header::CONTENT_TYPE, *media_type)], bytes).into_response(),
        Err(_) => error(
            StatusCode::NOT_FOUND,
            format!("run `{id}` has no `{name}` (yet)"),
        ),
    }
}

// --- managers' scenarios -------------------------------------------------------------

/// A scenario as the API shows it: with what it changes, in words.
fn scenario_json(scenario: &crate::scenarios::Scenario, exposed: Option<&Exposed>) -> Value {
    let mut value = json!(scenario);
    value["summary"] = json!(exposed.map(|e| e.describe(&scenario.decisions)));
    value
}

async fn list_scenarios(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<VersionQuery>,
) -> Response {
    if let Err(e) = state.projects.dir(&id) {
        return not_found_or_bad(e);
    }
    let version = match query.version.as_deref() {
        None => None,
        Some(v) => match state.projects.version_tag(&id, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
    };
    let scenarios = match state.scenarios.list(&id) {
        Ok(s) => s,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let mut described = std::collections::HashMap::new();
    let list: Vec<Value> = scenarios
        .iter()
        .filter(|s| version.as_ref().is_none_or(|v| &s.version == v))
        .map(|s| {
            let exposed = described
                .entry(s.version.clone())
                .or_insert_with(|| exposed(&state, &id, Some(&s.version)).ok().map(|(e, _)| e));
            scenario_json(s, exposed.as_ref())
        })
        .collect();
    Json(json!({ "scenarios": list })).into_response()
}

/// Checks a manager's picks against a published version: the changes they
/// make, or why they can't be used.
fn check_picks(
    state: &AppState,
    id: &str,
    version: &str,
    picks: &Map<String, Value>,
) -> Result<(Exposed, Map<String, Value>), LoadProblem> {
    let (exposed, _) = exposed(state, id, Some(version)).map_err(LoadProblem::Request)?;
    let changes = exposed.changes_for(picks).map_err(|message| {
        LoadProblem::Invalid(vec![
            json!({ "change": null, "file": null, "line": null, "column": null, "message": message }),
        ])
    })?;
    load(state, id, Some(version), &changes)?;
    Ok((exposed, changes))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewScenario {
    name: Option<String>,
    /// `latest` (the default) or `vN`; stored as the version's name.
    version: Option<String>,
    #[serde(default)]
    decisions: Map<String, Value>,
}

async fn create_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<NewScenario>,
) -> Response {
    let version = match state
        .projects
        .version_tag(&id, body.version.as_deref().unwrap_or("latest"))
    {
        Ok(tag) => tag,
        Err(e) => return not_found_or_bad(e),
    };
    let exposed = match check_picks(&state, &id, &version, &body.decisions) {
        Ok((exposed, _)) => exposed,
        Err(problem) => return problem.into_response(),
    };
    let name = match body.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => match exposed.describe(&body.decisions) {
            summary if summary.is_empty() => format!("As published in {version}"),
            summary => summary,
        },
    };
    match state.scenarios.add(&id, &name, &version, body.decisions) {
        Ok(scenario) => (
            StatusCode::CREATED,
            Json(scenario_json(&scenario, Some(&exposed))),
        )
            .into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScenarioUpdate {
    name: Option<String>,
    decisions: Option<Map<String, Value>>,
}

async fn update_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath((id, scenario)): UrlPath<(String, String)>,
    Json(body): Json<ScenarioUpdate>,
) -> Response {
    let existing = match state.scenarios.get(&id, &scenario) {
        Ok(s) => s,
        Err(e) => return error(StatusCode::NOT_FOUND, e),
    };
    if body.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return error(StatusCode::BAD_REQUEST, "a scenario needs a name");
    }
    let picks = body.decisions.as_ref().unwrap_or(&existing.decisions);
    let exposed = match check_picks(&state, &id, &existing.version, picks) {
        Ok((exposed, _)) => exposed,
        Err(problem) => return problem.into_response(),
    };
    match state.scenarios.update(
        &id,
        &scenario,
        body.name.as_deref().map(str::trim),
        body.decisions,
    ) {
        Ok(updated) => Json(scenario_json(&updated, Some(&exposed))).into_response(),
        Err(e) => error(StatusCode::NOT_FOUND, e),
    }
}

async fn delete_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath((id, scenario)): UrlPath<(String, String)>,
) -> Response {
    match state.scenarios.remove(&id, &scenario) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::NOT_FOUND, e),
    }
}

// --- comparisons ----------------------------------------------------------------------

/// Scenarios compared with the current setup of one published version. Each
/// is an ordinary run; replication r of every run uses the same random
/// numbers, so the differences are measured replication by replication.
#[derive(Clone)]
struct ComparisonJob {
    id: String,
    project: String,
    version: String,
    exposed: Exposed,
    /// The current setup first, then the scenarios.
    items: Vec<Item>,
}

/// What a comparison's file keeps; what the version exposes is read again.
#[derive(Serialize, Deserialize)]
struct StoredComparison {
    id: String,
    project: String,
    version: String,
    items: Vec<Item>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Item {
    name: String,
    /// The saved scenario's id, if it is one.
    scenario: Option<String>,
    decisions: Map<String, Value>,
    run: String,
}

impl ComparisonJob {
    fn to_json(&self, jobs: &[Job]) -> Value {
        let runs: Vec<Option<&Job>> = self
            .items
            .iter()
            .map(|i| jobs.iter().find(|j| j.id == i.run))
            .collect();
        let mut seen = Vec::new();
        let (mut done, mut total) = (0, 0);
        for job in runs.iter().flatten() {
            if !seen.contains(&&job.id) {
                seen.push(&job.id);
                done += job.progress.load(Ordering::Relaxed);
                total += job.total;
            }
        }
        let failed = self
            .items
            .iter()
            .zip(&runs)
            .find(|(_, j)| j.is_none_or(|j| j.status == Status::Failed));
        let status = if failed.is_some() {
            Status::Failed
        } else if runs.iter().flatten().all(|j| j.status == Status::Done) {
            Status::Done
        } else if runs.iter().flatten().all(|j| j.status == Status::Queued) {
            Status::Queued
        } else {
            Status::Running
        };
        let error = failed.map(|(item, job)| {
            format!(
                "{}: {}",
                item.name,
                job.and_then(|j| j.error.clone())
                    .unwrap_or_else(|| "the run is gone".into())
            )
        });
        let base = runs[0].and_then(|j| j.measures.clone());
        let scenarios: Vec<Value> = self
            .items
            .iter()
            .zip(&runs)
            .skip(1)
            .map(|(item, job)| {
                let results = match (&base, job.and_then(|j| j.measures.clone())) {
                    (Some(base), Some(measures)) if status == Status::Done => {
                        json!(
                            self.exposed
                                .results
                                .iter()
                                .filter_map(|spec| {
                                    let find = |list: &[Measure]| {
                                        list.iter()
                                            .find(|m| {
                                                m.object == spec.object && m.name == spec.measure
                                            })
                                            .cloned()
                                    };
                                    let (b, s) = (find(base)?, find(&measures)?);
                                    Some(plain::describe(spec, &compare_pair(b, &s)))
                                })
                                .collect::<Vec<_>>()
                        )
                    }
                    _ => Value::Null,
                };
                json!({
                    "name": item.name,
                    "scenario": item.scenario,
                    "decisions": item.decisions,
                    "summary": self.exposed.describe(&item.decisions),
                    "run": item.run,
                    "results": results,
                })
            })
            .collect();
        // With two scenarios or more: which alternative does best on each result.
        let ranking: Vec<Value> = if status == Status::Done && self.items.len() >= 3 {
            let names: Vec<String> = self
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    if i == 0 {
                        "the current setup".into()
                    } else {
                        item.name.clone()
                    }
                })
                .collect();
            self.exposed
                .results
                .iter()
                .filter_map(|spec| {
                    let values: Vec<Vec<f64>> = runs
                        .iter()
                        .map(|job| {
                            job.and_then(|j| j.measures.as_ref())
                                .and_then(|ms| {
                                    ms.iter()
                                        .find(|m| m.object == spec.object && m.name == spec.measure)
                                })
                                .map(|m| m.values.clone())
                                .unwrap_or_default()
                        })
                        .collect();
                    crate::rank::rank(spec, &names, &values)
                })
                .collect()
        } else {
            Vec::new()
        };
        json!({
            "id": self.id,
            "project": self.project,
            "version": self.version,
            "status": status,
            "ranking": ranking,
            "progress": { "done": done, "total": total },
            "error": error,
            "replications": runs[0].map(|j| j.total),
            "current": { "name": self.items[0].name, "run": self.items[0].run },
            "results": self.exposed.results,
            "scenarios": scenarios,
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ScenarioRef {
    /// A saved scenario's id.
    Saved(String),
    /// Picks given in the request.
    Inline {
        name: Option<String>,
        #[serde(default)]
        decisions: Map<String, Value>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompareRequest {
    project: String,
    /// `latest` or `vN`. Defaults to the saved scenarios' version, or `latest`.
    version: Option<String>,
    scenarios: Vec<ScenarioRef>,
    /// Overrides the model's number of replications.
    replications: Option<u32>,
}

const MAX_SCENARIOS: usize = 12;

async fn start_comparison(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(request): Json<CompareRequest>,
) -> Response {
    let project = request.project.as_str();
    if !viewer.may(project).simulation {
        return error(
            StatusCode::FORBIDDEN,
            no_project(project, "its Simulation page"),
        );
    }
    if request.scenarios.is_empty() || request.scenarios.len() > MAX_SCENARIOS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("compare 1 to {MAX_SCENARIOS} scenarios with the current setup"),
        );
    }
    if request.replications == Some(0) {
        return error(StatusCode::BAD_REQUEST, "`replications` must be at least 1");
    }
    // The saved scenarios, and the version they were all made on.
    let mut saved = Vec::new();
    for r in &request.scenarios {
        if let ScenarioRef::Saved(id) = r {
            match state.scenarios.get(project, id) {
                Ok(s) => saved.push(s),
                Err(e) => return error(StatusCode::NOT_FOUND, e),
            }
        }
    }
    let requested = match request.version.as_deref() {
        Some(v) => match state.projects.version_tag(project, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
        None => None,
    };
    let mut versions: Vec<&str> = saved.iter().map(|s| s.version.as_str()).collect();
    versions.extend(requested.as_deref());
    versions.sort_unstable();
    versions.dedup();
    let version = match versions.as_slice() {
        [] => match state.projects.version_tag(project, "latest") {
            Ok(tag) => tag,
            Err(e) => return not_found_or_bad(e),
        },
        [one] => one.to_string(),
        several => {
            return error(
                StatusCode::BAD_REQUEST,
                format!(
                    "these scenarios were made on different versions ({}); compare scenarios of one version at a time",
                    several.join(", ")
                ),
            );
        }
    };

    let mut wanted = vec![("Current setup".to_string(), None, Map::new())];
    let mut saved = saved.into_iter();
    for r in request.scenarios {
        wanted.push(match r {
            ScenarioRef::Saved(_) => {
                let s = saved.next().expect("one per saved reference");
                (s.name, Some(s.id), s.decisions)
            }
            ScenarioRef::Inline { name, decisions } => (
                name.unwrap_or_else(|| format!("Scenario {}", wanted.len())),
                None,
                decisions,
            ),
        });
    }
    let mut exposed_found = None;
    let mut items = Vec::new();
    for (name, scenario, picks) in wanted {
        let (exposed, changes) = match check_picks(&state, project, &version, &picks) {
            Ok(found) => found,
            Err(problem) => return problem.into_response(),
        };
        let mut loaded = match load(&state, project, Some(&version), &changes) {
            Ok(l) => l,
            Err(problem) => return problem.into_response(),
        };
        // Comparisons compare scenarios; resampling the observed data is for a run of its own.
        loaded.model.spec.experiment.input_resamples = None;
        if let Err(e) = state.within_limits(&loaded.model, request.replications) {
            return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name}: {e}"));
        }
        let run = match same_run(&state, project, &version, &loaded, request.replications) {
            Some(id) => id,
            None => {
                let label = format!("{} {version} · {name}", loaded.project.name);
                match enqueue(
                    &state,
                    project,
                    version.clone(),
                    label,
                    loaded,
                    request.replications,
                ) {
                    Ok(id) => id,
                    Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
                }
            }
        };
        exposed_found = Some(exposed);
        items.push(Item {
            name,
            scenario,
            decisions: picks,
            run,
        });
    }
    let comparison = ComparisonJob {
        id: format!("c{}", state.next_id.fetch_add(1, Ordering::Relaxed)),
        project: project.to_string(),
        version,
        exposed: exposed_found.unwrap_or_default(),
        items,
    };
    let stored = StoredComparison {
        id: comparison.id.clone(),
        project: comparison.project.clone(),
        version: comparison.version.clone(),
        items: comparison.items.clone(),
    };
    let dir = state.runs.join(COMPARISONS_DIR);
    if let Err(e) = fs::create_dir_all(&dir).and_then(|()| {
        fs::write(
            dir.join(format!("{}.json", stored.id)),
            serde_json::to_string_pretty(&stored).expect("a comparison is plain data"),
        )
    }) {
        eprintln!(
            "comparison {} won't be kept after a restart: {e}",
            stored.id
        );
    }
    let body = comparison.to_json(&state.jobs.lock().expect("jobs lock"));
    state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .push(comparison);
    (StatusCode::ACCEPTED, Json(body)).into_response()
}

async fn list_comparisons(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
) -> Response {
    let comparisons = state.comparisons.lock().expect("comparisons lock").clone();
    let jobs = state.jobs.lock().expect("jobs lock");
    let list: Vec<Value> = comparisons
        .iter()
        .rev()
        .filter(|c| viewer.may(&c.project).simulation)
        .map(|c| c.to_json(&jobs))
        .collect();
    Json(json!({ "comparisons": list })).into_response()
}

async fn get_comparison(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let comparison = state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .iter()
        .find(|c| c.id == id)
        .cloned();
    match comparison {
        Some(c) => Json(c.to_json(&state.jobs.lock().expect("jobs lock"))).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no comparison `{id}`")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectRequest {
    /// A finished comparison: this stage's runs.
    comparison: String,
    /// The key result to find the best of, by its label.
    result: String,
    /// The alternatives still in the running, by name ("Current setup" for
    /// the current one); all of the comparison's when absent.
    candidates: Option<Vec<String>>,
    /// The first stage's replications, and how many alternatives started.
    first: usize,
    alternatives: usize,
    /// The smallest difference that matters, in the result's unit; or
    /// `share`, a share of the best mean at this stage (for the first stage,
    /// whose answer says the difference to use from then on).
    difference: Option<f64>,
    share: Option<f64>,
    /// Only alternatives whose other key result meets a target count.
    constraint: Option<SelectConstraint>,
}

/// A key result an alternative must keep at least or at most at a value
/// (written as for `expect:`: `60`, `30 min`, `85%`).
#[derive(Deserialize)]
struct SelectConstraint {
    result: String,
    at_least: Option<String>,
    at_most: Option<String>,
}

/// Most replications a selection may ask for.
const SELECT_LIMIT: u32 = 2000;

/// One stage of selecting the best alternative (Kim and Nelson's procedure,
/// see `kn.rs`): which are still in the running after a comparison, and how
/// many replications the next stage needs. The page runs the stages as
/// ordinary comparisons.
async fn select_step(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(request): Json<SelectRequest>,
) -> Response {
    let Some(comparison) = state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .iter()
        .find(|c| c.id == request.comparison && viewer.may(&c.project).simulation)
        .cloned()
    else {
        return error(
            StatusCode::NOT_FOUND,
            format!("no comparison `{}`", request.comparison),
        );
    };
    let Some(spec) = comparison
        .exposed
        .results
        .iter()
        .find(|r| r.label == request.result)
    else {
        return error(
            StatusCode::BAD_REQUEST,
            format!("this version has no key result `{}`", request.result),
        );
    };
    let sign = match spec.better {
        Better::Higher => 1.0,
        Better::Lower => -1.0,
        Better::Neither => {
            return error(
                StatusCode::BAD_REQUEST,
                format!(
                    "`{}` has no better direction (higher or lower), so there's no best",
                    spec.label
                ),
            );
        }
    };
    let names: Vec<String> = comparison.items.iter().map(|i| i.name.clone()).collect();
    let values: Vec<Vec<f64>> = {
        let jobs = state.jobs.lock().expect("jobs lock");
        let mut values = Vec::new();
        for item in &comparison.items {
            let Some(measures) = jobs
                .iter()
                .find(|j| j.id == item.run)
                .and_then(|j| j.measures.clone())
            else {
                return error(
                    StatusCode::CONFLICT,
                    "the comparison isn't finished: select once every run is done",
                );
            };
            values.push(
                measures
                    .iter()
                    .find(|m| m.object == spec.object && m.name == spec.measure)
                    .map(|m| m.values.clone())
                    .unwrap_or_default(),
            );
        }
        values
    };
    let candidates: Vec<usize> = match &request.candidates {
        None => (0..names.len()).collect(),
        Some(list) => {
            let mut out = Vec::new();
            for name in list {
                match names.iter().position(|n| n == name) {
                    Some(i) => out.push(i),
                    None => {
                        return error(
                            StatusCode::BAD_REQUEST,
                            format!("the comparison has no alternative `{name}`"),
                        );
                    }
                }
            }
            out
        }
    };
    let r = candidates
        .iter()
        .map(|&i| values[i].len())
        .min()
        .unwrap_or(0);
    let delta = match (request.difference, request.share) {
        (Some(d), None) => d,
        (None, Some(share)) if share > 0.0 => {
            let best = candidates
                .iter()
                .map(|&i| sign * values[i][..r].iter().sum::<f64>() / r.max(1) as f64)
                .fold(f64::NEG_INFINITY, f64::max);
            share * best.abs()
        }
        _ => {
            return error(
                StatusCode::BAD_REQUEST,
                "give the smallest difference that matters: `difference`, or `share` of the best",
            );
        }
    };
    let setup = crate::kn::Setup {
        n0: request.first,
        k0: request.alternatives,
        sign,
        delta,
        alpha: 0.05,
        limit: SELECT_LIMIT,
    };
    // With a constraint: whether each alternative meets it (None: not known
    // yet), from its interval at this stage.
    let meets: Vec<Option<bool>> = match &request.constraint {
        None => vec![Some(true); names.len()],
        Some(c) => match constraint_check(&state, &comparison, c, r, request.alternatives) {
            Ok(meets) => meets,
            Err(message) => return error(StatusCode::BAD_REQUEST, message),
        },
    };
    let candidates: Vec<usize> = candidates
        .into_iter()
        .filter(|&i| meets[i] != Some(false))
        .collect();
    let dropped: Vec<&str> = request
        .candidates
        .iter()
        .flatten()
        .filter(|n| {
            names
                .iter()
                .position(|x| x == *n)
                .is_some_and(|i| meets[i] == Some(false))
        })
        .map(String::as_str)
        .collect();
    if candidates.is_empty() {
        return Json(json!({
            "survivors": [],
            "dropped": dropped,
            "next": null,
            "replications": r,
            "difference": delta,
            "limited": false,
            "unit": spec.unit.file_name(),
        }))
        .into_response();
    }
    match crate::kn::step_with(&values, &candidates, setup, &|i| meets[i] == Some(true)) {
        Ok(step) => {
            let mean = |i: usize| values[i][..r].iter().sum::<f64>() / r as f64;
            Json(json!({
                "survivors": step.survivors.iter().map(|&i| json!({ "name": names[i], "mean": mean(i), "meets": meets[i] })).collect::<Vec<_>>(),
                "dropped": dropped,
                "next": step.next,
                "replications": r,
                "most": step.most,
                "difference": delta,
                "limited": step.next.is_none() && (step.survivors.len() > 1 || step.survivors.first().is_some_and(|&i| meets[i].is_none())),
                "unit": spec.unit.file_name(),
            }))
            .into_response()
        }
        Err(e) => error(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

/// Whether each of a comparison's alternatives meets a constraint on a key
/// result, over its first `r` replications: yes when its one-sided interval
/// is wholly on the right side of the target, no when wholly on the wrong
/// side, unknown otherwise. Each at 1 − 0.05 / `alternatives` (Bonferroni),
/// so the answer for all of them together holds with 95% confidence.
fn constraint_check(
    state: &AppState,
    comparison: &ComparisonJob,
    c: &SelectConstraint,
    r: usize,
    alternatives: usize,
) -> Result<Vec<Option<bool>>, String> {
    let Some(spec) = comparison
        .exposed
        .results
        .iter()
        .find(|x| x.label == c.result)
    else {
        return Err(format!("this version has no key result `{}`", c.result));
    };
    let (text, at_least) = match (&c.at_least, &c.at_most) {
        (Some(t), None) => (t, true),
        (None, Some(t)) => (t, false),
        _ => return Err("a constraint has `at_least` or `at_most`, one of them".into()),
    };
    let target = crate::expect::read_value(spec.unit, &simulancer_model::read_limit(text))
        .map_err(|wanted| format!("the target for `{}` is {wanted}, not `{text}`", c.result))?;
    let jobs = state.jobs.lock().expect("jobs lock");
    let alpha = 0.05 / alternatives.max(1) as f64;
    let mut out = Vec::new();
    for item in &comparison.items {
        let values: Vec<f64> = jobs
            .iter()
            .find(|j| j.id == item.run)
            .and_then(|j| j.measures.clone())
            .and_then(|m| {
                m.iter()
                    .find(|m| m.object == spec.object && m.name == spec.measure)
                    .map(|m| m.values.iter().take(r).copied().collect())
            })
            .unwrap_or_default();
        let n = values.len();
        if n < 2 || values.iter().any(|v| !v.is_finite()) {
            out.push(None);
            continue;
        }
        let mean = values.iter().sum::<f64>() / n as f64;
        let sd = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
        let half = simulancer_engine::stats::t_quantile(1.0 - alpha, (n - 1) as f64) * sd
            / (n as f64).sqrt();
        let (low, high) = (mean - half, mean + half);
        out.push(if at_least {
            if low >= target {
                Some(true)
            } else if high < target {
                Some(false)
            } else {
                None
            }
        } else if high <= target {
            Some(true)
        } else if low > target {
            Some(false)
        } else {
            None
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// A server over a fresh data folder with a project from each template.
    fn app(name: &str) -> (Router, PathBuf) {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        for t in projects::TEMPLATES.iter() {
            projects::create_from_template(&projects, t.id, t.id, None).unwrap();
        }
        (reopen(&root), root)
    }

    /// A server started again over an existing data folder.
    fn reopen(root: &std::path::Path) -> Router {
        let state = AppState::start(
            Projects::new(root.join("projects")),
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            2,
        );
        router(state)
    }

    async fn call(
        app: &Router,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let value = serde_json::from_slice(&bytes)
            .unwrap_or(Value::String(String::from_utf8_lossy(&bytes).into()));
        (status, value)
    }

    /// A request with raw bytes, answered with its status, headers and bytes.
    async fn call_bytes(
        app: &Router,
        method: &str,
        uri: &str,
        body: Vec<u8>,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .body(Body::from(body))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn wait_for(app: &Router, id: &str) -> Value {
        for _ in 0..600 {
            let (_, run) = call(app, "GET", &format!("/api/v1/runs/{id}"), None).await;
            if run["status"] == "done" || run["status"] == "failed" {
                return run;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("run {id} didn't finish");
    }

    #[tokio::test]
    async fn fits_a_column_sent_by_the_page() {
        let (app, root) = app("fit");
        let text = "order;minutes;who\n1;2,5;a\n2;3,1;b\n3;4,0;a\n4;2,2;b\n5;3,6;a\n";
        // Several columns: the page asks which one first.
        let (status, body) = call(
            &app,
            "POST",
            "/api/v1/fit",
            Some(json!({ "name": "times.csv", "text": text })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["columns"], json!(["order", "minutes", "who"]));
        assert_eq!(body["column"], Value::Null);
        assert!(body.get("candidates").is_none());

        let (status, body) = call(
            &app,
            "POST",
            "/api/v1/fit",
            Some(json!({ "name": "times.csv", "text": text, "column": "minutes", "unit": "min" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["count"], 5);
        assert_eq!(body["min"], "2.2 min");
        assert_eq!(
            body["empirical"],
            "empirical(2.2 min, 2.5 min, 3.1 min, 3.6 min, 4 min)"
        );
        let candidates = body["candidates"].as_array().unwrap();
        assert!(candidates.len() >= 5);
        let ks: Vec<f64> = candidates
            .iter()
            .map(|c| c["ks"].as_f64().unwrap())
            .collect();
        assert!(ks.windows(2).all(|w| w[0] <= w[1]), "best first: {ks:?}");
        // Every suggestion is a valid process time.
        let blank = include_str!("../../../examples/blank.yaml");
        assert!(blank.contains("triangular(40 s, 50 s, 70 s)"));
        for c in candidates {
            let yaml = blank.replace(
                "triangular(40 s, 50 s, 70 s)",
                c["expression"].as_str().unwrap(),
            );
            if let Err(e) = simulancer_model::load_str(&yaml) {
                panic!("{}: {e:?}", c["expression"]);
            }
        }

        // A column that isn't numbers, and a unit that isn't one.
        let (status, body) = call(
            &app,
            "POST",
            "/api/v1/fit",
            Some(json!({ "name": "times.csv", "text": text, "column": "who" })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body["error"].as_str().unwrap().contains("not a number"),
            "{body}"
        );
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/fit",
            Some(json!({ "text": "1\n2\n", "unit": "weeks" })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn lists_projects_with_their_published_version() {
        let (app, root) = app("list");
        let (status, body) = call(&app, "GET", "/api/v1/projects", None).await;
        assert_eq!(status, StatusCode::OK);
        let projects = body["projects"].as_array().unwrap();
        assert_eq!(projects.len(), projects::TEMPLATES.len());
        let cells = projects.iter().find(|p| p["id"] == "two-cells").unwrap();
        assert_eq!(cells["name"], "Two cells");
        assert_eq!(cells["published"]["name"], "v1");
        fs::remove_dir_all(root).unwrap();
    }

    /// Every template loads, with a layout, and its decisions and
    /// results can be published; and projects can start from it.
    #[tokio::test]
    async fn templates_are_valid_and_projects_start_from_them() {
        let (app, root) = app("templates");
        let (_, body) = call(&app, "GET", "/api/v1/templates", None).await;
        let templates = body["templates"].as_array().unwrap();
        assert_eq!(templates.len(), projects::TEMPLATES.len());
        let bank = templates.iter().find(|t| t["id"] == "bank-branch").unwrap();
        assert_eq!(bank["name"], "Bank branch");
        assert!(["concept", "complete"].contains(&bank["kind"].as_str().unwrap()));
        assert!(
            bank["tags"]
                .as_array()
                .unwrap()
                .contains(&json!("services"))
        );
        for template in projects::TEMPLATES.iter() {
            let (_, project) = call(
                &app,
                "GET",
                &format!("/api/v1/projects/{}", template.id),
                None,
            )
            .await;
            assert_eq!(
                project["valid"], true,
                "{}: {}",
                template.id, project["errors"]
            );
            assert!(
                project["layout"].is_object(),
                "{} has a layout",
                template.id
            );
            assert_eq!(project["decision_problems"], json!([]), "{}", template.id);
            assert!(
                !project["decisions"].as_array().unwrap().is_empty(),
                "{}",
                template.id
            );
            assert!(
                !project["results"].as_array().unwrap().is_empty(),
                "{}",
                template.id
            );
        }

        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/projects",
            Some(json!({ "id": "my-bank", "name": "My bank", "template": "bank-branch" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, project) = call(&app, "GET", "/api/v1/projects/my-bank?version=latest", None).await;
        assert_eq!(
            (project["name"].as_str(), project["version"].as_str()),
            (Some("My bank"), Some("v1"))
        );
        for (body, expected) in [
            (
                json!({ "id": "x", "template": "nope" }),
                StatusCode::NOT_FOUND,
            ),
            (
                json!({ "id": "x", "template": "warehouse", "from": "two-cells" }),
                StatusCode::BAD_REQUEST,
            ),
            (
                json!({ "id": "my-bank", "template": "warehouse" }),
                StatusCode::CONFLICT,
            ),
        ] {
            let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
            assert_eq!(status, expected);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn engineer_flow_check_save_publish() {
        let (app, root) = app("flow");
        let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
        assert_eq!(project["version"], "working");
        assert_eq!(project["valid"], true);
        assert_eq!(
            project["tree"]["sources"]["arrivals"]["output"]["rule"],
            "shortest_queue"
        );
        assert_eq!(project["layout"]["format"], "simulancer-layout/1");
        assert_eq!(project["history"].as_array().unwrap().len(), 1);

        // A bad change is reported against its path; nothing is saved.
        let bad = json!({ "changes": { "conveyors.c_a.speed": "5 min" } });
        let (_, checked) = call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/check",
            Some(bad.clone()),
        )
        .await;
        assert_eq!(checked["ok"], false);
        assert_eq!(checked["errors"][0]["change"], "conveyors.c_a.speed");
        assert_eq!(checked["errors"][0]["path"], "conveyors.c_a.speed");
        assert_eq!(checked["errors"][0]["span"], Value::Null);
        assert!(
            checked["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains("is a time, but a speed")
        );
        let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/save", Some(bad)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

        // In a change with several values, the problem says which one it's about.
        let several = json!({ "changes": { "servers.mill_b": {
            "process_time": "1 min", "sets": { "due": "now + 4" } } } });
        let uri = "/api/v1/projects/two-cells/check";
        let (_, checked) = call(&app, "POST", uri, Some(several)).await;
        assert_eq!(checked["errors"][0]["change"], "servers.mill_b");
        assert_eq!(checked["errors"][0]["path"], "servers.mill_b.sets.due");
        assert_eq!(
            checked["errors"][0]["span"],
            json!({ "start": 0, "length": 7 })
        );

        // A good change is saved as a version, then published as v2.
        let good = json!({ "changes": { "servers.mill_b.capacity": 2 }, "message": "Second spindle on mill B" });
        let (status, saved) =
            call(&app, "POST", "/api/v1/projects/two-cells/save", Some(good)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["saved"]["message"], "Second spindle on mill B");
        let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
        assert_eq!(project["tree"]["servers"]["mill_b"]["capacity"], 2);
        assert_eq!(
            project["tree"]["name"], "two-cells",
            "the model keeps its name"
        );
        let (status, published) = call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/publish",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{published}");
        assert_eq!(published["published"]["name"], "v2");
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/publish",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // Managers see published versions; v1 is unchanged.
        let (_, v1) = call(&app, "GET", "/api/v1/projects/two-cells?version=v1", None).await;
        assert_eq!(v1["version"], "v1");
        assert!(v1["tree"]["servers"]["mill_b"].get("capacity").is_none());
        let (_, latest) = call(
            &app,
            "GET",
            "/api/v1/projects/two-cells?version=latest",
            None,
        )
        .await;
        assert_eq!(latest["version"], "v2");
        assert!(latest.get("history").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn deletes_finished_runs_and_unfinished_ones_on_start() {
        let (app, root) = app("delete-runs");
        let body = json!({ "project": "two-cells", "replications": 2 });
        let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        let id = run["id"].as_str().unwrap().to_string();
        wait_for(&app, &id).await;
        assert!(root.join("runs").join(&id).join("events.jsonl").exists());
        let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        assert!(!root.join("runs").join(&id).exists());
        let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(list["runs"], json!([]));
        let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        // A run that never finished (no run.json) is removed on the next start;
        // anything not named like a run is left alone.
        let runs = root.join("runs");
        fs::create_dir_all(runs.join("1791642661-3")).unwrap();
        fs::create_dir_all(runs.join("notes")).unwrap();
        fs::write(runs.join("2-2"), "a file").unwrap();
        let app = reopen(&root);
        assert!(!runs.join("1791642661-3").exists());
        assert!(runs.join("notes").exists() && runs.join("2-2").exists());
        let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(list["runs"], json!([]));
        fs::remove_dir_all(root).unwrap();
    }

    /// A run listed as finished has everything on disk already, so it can be
    /// deleted, or the server stopped, right then. One deleted while its
    /// results were being written leaves nothing behind.
    #[tokio::test]
    async fn a_finished_run_is_all_on_disk() {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-on-disk", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
        let state = AppState::start(
            projects,
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        );
        let app = router(Arc::clone(&state));
        for _ in 0..20 {
            let body = json!({ "project": "two-cells", "replications": 1 });
            let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
            let id = run["id"].as_str().unwrap();
            let record = root.join("runs").join(id).join(RUN_RECORD);
            // Looks without a pause, holding the list, to catch the very moment it's done.
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            loop {
                let jobs = state.jobs.lock().unwrap();
                let job = jobs.iter().find(|j| j.id == id).unwrap();
                if job.status == Status::Done {
                    assert!(record.exists(), "{id} is done without its record");
                    break;
                }
                drop(jobs);
                assert!(std::time::Instant::now() < deadline, "{id} didn't finish");
                thread::yield_now();
            }
        }

        let deleted = state.jobs.lock().unwrap().pop().unwrap();
        let folder = root.join("runs").join(&deleted.id);
        assert!(folder.exists());
        state.finish(deleted, &folder);
        assert!(!folder.exists());
        fs::remove_dir_all(root).unwrap();
    }

    /// A bug a run hits (a panic, here in a replication's thread) fails that run
    /// with a message that says so, instead of stopping the queue.
    #[test]
    fn a_panic_fails_the_run_not_the_queue() {
        let error = caught(|| -> Result<(), String> {
            simulancer_engine::parallel_replications(3, 2, |r| {
                assert!(r != 2, "time out of range: 1e300 s");
            });
            Ok(())
        })
        .unwrap_err();
        assert!(error.contains("an error in SimuLancer itself"), "{error}");
        assert!(error.contains("time out of range: 1e300 s"), "{error}");
        assert_eq!(caught(|| Ok(1)), Ok(1));
    }

    /// JSON nested past any limit, hidden in serde_json's own marker for raw
    /// JSON (RUSTSEC-2026-0650), is refused: it took the whole server down.
    #[tokio::test]
    async fn json_nested_too_deep_is_refused() {
        let (app, root) = app("deep-json");
        let mut nested = "1".to_string();
        for _ in 0..200 {
            let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
                .replace('\\', "\\u005c")
                .replace('"', "\\u0022");
            nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
        }
        for uri in ["/api/v1/runs", "/api/v1/projects/two-cells/check"] {
            let request = Request::builder()
                .method("POST")
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(
                    r#"{{"project":"two-cells","changes":{{"a":{nested}}}}}"#
                )))
                .unwrap();
            let status = app.clone().oneshot(request).await.unwrap().status();
            assert!(status.is_client_error(), "{uri}: {status}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// A drawn time longer than any run (a typo like `1e14 min`) doesn't stop the
    /// run, and the queue goes on with the next one (issue #252).
    #[tokio::test]
    async fn a_huge_drawn_time_finishes_the_run() {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-huge", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
        let state = AppState::start(
            projects,
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        );
        let app = router(state);
        for process in ["exponential(1e300 min)", "1e14 min"] {
            let changes = json!({ "servers.mill_a.process_time": process });
            let (status, run) = call(
                &app,
                "POST",
                "/api/v1/runs",
                Some(json!({ "project": "two-cells", "replications": 2, "changes": changes })),
            )
            .await;
            assert_eq!(status, StatusCode::ACCEPTED, "{process}: {run}");
            let done = wait_for(&app, run["id"].as_str().unwrap()).await;
            assert_eq!(done["status"], "done", "{process}: {done}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// Saves at the same moment are all kept, each its own version; one that
    /// fails leaves nothing behind; and a lock git left when it was stopped
    /// halfway goes when the server starts.
    #[tokio::test(flavor = "multi_thread", worker_threads = 6)]
    async fn saves_dont_step_on_each_other() {
        let (app, root) = app("saves");
        let dir = root.join("projects/two-cells");
        let saves = [
            ("experiment.replications", json!(27)),
            ("experiment.seed", json!(99)),
            ("servers.mill_a.capacity", json!(3)),
            ("servers.mill_b.capacity", json!(4)),
            ("servers.inspect.capacity", json!(5)),
        ];
        let save =
            |path: &str, value: &Value| json!({ "changes": { path: value }, "message": path });
        let uri = "/api/v1/projects/two-cells/save";
        let mut tasks = Vec::new();
        for (path, value) in &saves {
            let (app, body) = (app.clone(), save(path, value));
            tasks.push(tokio::spawn(async move {
                call(&app, "POST", uri, Some(body)).await
            }));
        }
        for task in tasks {
            let (status, answer) = task.await.unwrap();
            assert_eq!(status, StatusCode::OK, "{answer}");
        }
        let model = projects::git(&dir, &["show", "HEAD:model.yaml"]).unwrap();
        for line in [
            "replications: 27",
            "seed: 99",
            "capacity: 3",
            "capacity: 4",
            "capacity: 5",
        ] {
            assert!(model.contains(line), "{line} in:\n{model}");
        }
        let log = projects::git(&dir, &["log", "--format=%s"]).unwrap();
        for (path, _) in &saves {
            assert_eq!(log.lines().filter(|l| l == path).count(), 1, "{log}");
        }

        let lock = dir.join(".git/index.lock");
        fs::write(&lock, "").unwrap();
        let body = save("experiment.seed", &json!(7));
        let (status, answer) = call(&app, "POST", uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        let why = answer["error"].as_str().unwrap();
        assert!(why.starts_with("another program is using"), "{why}");
        assert_eq!(fs::read_to_string(dir.join("model.yaml")).unwrap(), model);

        let app = reopen(&root);
        assert!(!lock.exists());
        let (status, answer) = call(&app, "POST", uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        fs::remove_dir_all(root).unwrap();
    }

    /// Deleting a queued or running run cancels it: it leaves the list at once,
    /// its folder goes once it stops, and the queue goes on with the next one.
    /// A run bigger than the server's limits is refused before it's queued.
    #[tokio::test]
    async fn cancels_runs_and_limits_their_size() {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-cancel", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        for t in ["bike-assembly", "two-cells"] {
            projects::create_from_template(&projects, t, t, None).unwrap();
        }
        let state = AppState::start(
            projects,
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        )
        .with_limits(Limits {
            replications: 60,
            simulated_days: 60.0,
            ..Limits::default()
        });
        let app = router(state);

        let (status, answer) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "replications": 61 })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            answer["error"]
                .as_str()
                .unwrap()
                .contains("asks for 61 replications; this server runs at most 60"),
            "{answer}"
        );
        let long = json!({ "project": "two-cells", "replications": 2, "changes": { "experiment.run_length": "100 d" } });
        let (status, answer) = call(&app, "POST", "/api/v1/runs", Some(long)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            answer["error"]
                .as_str()
                .unwrap()
                .contains("simulates at most 60"),
            "{answer}"
        );

        // A long run on one thread, and one queued behind it.
        let (_, running) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "bike-assembly", "replications": 60 })),
        )
        .await;
        let (_, queued) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "replications": 2 })),
        )
        .await;
        let (running, queued) = (
            running["id"].as_str().unwrap().to_string(),
            queued["id"].as_str().unwrap().to_string(),
        );
        for id in [&queued, &running] {
            let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "cancelling {id}");
            let (status, _) = call(&app, "GET", &format!("/api/v1/runs/{id}"), None).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{id} leaves the list at once"
            );
        }
        // The queue goes on: a new run finishes, after the cancelled one stopped.
        let (_, next) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "replications": 2 })),
        )
        .await;
        assert_eq!(
            wait_for(&app, next["id"].as_str().unwrap()).await["status"],
            "done"
        );
        assert!(
            !root.join("runs").join(&running).exists(),
            "the cancelled run's folder is gone"
        );
        assert!(
            !root.join("runs").join(&queued).exists(),
            "the queued run never started"
        );
        let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(list["runs"].as_array().unwrap().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    /// A run whose parts pile up fails with a reason, a hostile formula is an
    /// error, and one cancelled within its only replication stops: the
    /// server goes on with the next (#373, #375).
    #[tokio::test]
    async fn hostile_runs_dont_hold_the_server() {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-hostile", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
        let state = AppState::start(
            projects,
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        )
        .with_limits(Limits {
            parts: 2_000,
            ..Limits::default()
        });
        let app = router(state);
        let run = async |changes: Value| {
            let body = json!({ "project": "two-cells", "replications": 1, "changes": changes });
            let (status, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
            assert_eq!(status, StatusCode::ACCEPTED, "{run}");
            run["id"].as_str().unwrap().to_string()
        };

        // Every part held by the source at once.
        let id = run(json!({ "sources.arrivals.group": 100_000 })).await;
        let failed = wait_for(&app, &id).await;
        assert_eq!(failed["status"], "failed");
        let error = failed["error"].as_str().unwrap();
        assert!(error.contains("more than 2000 parts"), "{error}");

        let deep = format!(
            "if({}1{} > 0, 1 min, 2 min)",
            "(".repeat(100_000),
            ")".repeat(100_000)
        );
        let (status, check) = call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/check",
            Some(json!({ "changes": { "sources.arrivals.interarrival": deep } })),
        )
        .await;
        assert_eq!((status, &check["ok"]), (StatusCode::OK, &json!(false)));

        // Ten years in one replication: cancelling doesn't wait for its end.
        let id = run(json!({ "experiment.run_length": "3600 d" })).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let started = std::time::Instant::now();
        let id = run(json!({})).await;
        assert_eq!(wait_for(&app, &id).await["status"], "done");
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
        fs::remove_dir_all(root).unwrap();
    }

    /// Finished runs and comparisons come back after a restart, identical, and
    /// new ids don't collide with them.
    #[tokio::test]
    async fn runs_and_comparisons_survive_a_restart() {
        let (app, root) = app("restart");
        let request = json!({
            "project": "two-cells",
            "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
            "replications": 3,
        });
        let (status, started) =
            call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let id = started["id"].as_str().unwrap().to_string();
        for run in [&started["current"]["run"], &started["scenarios"][0]["run"]] {
            wait_for(&app, run.as_str().unwrap()).await;
        }
        let (_, comparison) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
        assert_eq!(comparison["status"], "done", "{comparison}");
        let (_, runs) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(runs["runs"].as_array().unwrap().len(), 2);

        let app = reopen(&root);
        let (_, after) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(after, runs);
        let (_, again) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
        assert_eq!(again, comparison);
        let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
        assert_eq!(list["comparisons"][0]["id"], json!(id));
        let first = &after["runs"][1];
        let (status, _) = call(
            &app,
            "GET",
            &format!(
                "/api/v1/runs/{}/files/report.html",
                first["id"].as_str().unwrap()
            ),
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        // The same comparison reuses the kept runs; a new one gets a new id.
        let (_, reused) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        assert_ne!(reused["id"], json!(id));
        assert_eq!(reused["current"]["run"], started["current"]["run"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// A comparison runs again what another version of SimuLancer ran, or
    /// one that didn't say: releases can change results.
    #[tokio::test]
    async fn runs_of_another_version_are_not_reused() {
        let (app, root) = app("other-version");
        let request = json!({
            "project": "two-cells",
            "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
            "replications": 2,
        });
        let (_, first) = call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
        let runs = [&first["current"]["run"], &first["scenarios"][0]["run"]]
            .map(|r| r.as_str().unwrap().to_string());
        for (run, version) in runs.iter().zip([json!("0.0.1"), Value::Null]) {
            wait_for(&app, run).await;
            let file = root.join("runs").join(run).join(RUN_RECORD);
            let mut record: Value =
                serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
            assert_eq!(record["simulancer_version"], VERSION);
            if version.is_null() {
                record.as_object_mut().unwrap().remove("simulancer_version");
            } else {
                record["simulancer_version"] = version;
            }
            fs::write(&file, record.to_string()).unwrap();
        }
        let app = reopen(&root);
        let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(list["runs"].as_array().unwrap().len(), 2, "still listed");
        let (_, second) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        let again = [&second["current"]["run"], &second["scenarios"][0]["run"]]
            .map(|r| r.as_str().unwrap().to_string());
        assert!(again.iter().all(|r| !runs.contains(r)), "{second}");
        for run in &again {
            wait_for(&app, run).await;
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// 3 replications with the data resampled 4 times run 15 in all, which
    /// aren't the 15 a comparison asks for.
    #[tokio::test]
    async fn a_resampled_run_is_not_taken_for_a_longer_one() {
        let (app, root) = app("resampled");
        let base = "/api/v1/projects/logged";
        let body = json!({ "id": "logged", "template": "data-to-model" });
        call(&app, "POST", "/api/v1/projects", Some(body)).await;
        let body = json!({ "changes": { "experiment.input_uncertainty": { "resamples": 4 } } });
        let (status, saved) = call(&app, "POST", &format!("{base}/save"), Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        call(&app, "POST", &format!("{base}/publish"), Some(json!({}))).await;
        let body = json!({ "project": "logged", "version": "latest", "replications": 3 });
        let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        assert_eq!(run["progress"]["total"], 15, "{run}");
        wait_for(&app, run["id"].as_str().unwrap()).await;

        let request = json!({
            "project": "logged",
            "scenarios": [{ "name": "Fitted", "decisions": { "service_time": "logged_fitted" } }],
            "replications": 15,
        });
        let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{c}");
        assert_ne!(c["current"]["run"], run["id"]);
        for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
            wait_for(&app, run.as_str().unwrap()).await;
        }
        // The comparison's own runs are the ones to reuse.
        let (_, again) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        assert_eq!(again["current"]["run"], c["current"]["run"]);
        fs::remove_dir_all(root).unwrap();
    }

    /// Another version's runs and projects (or damaged ones) aren't thrown
    /// away: the runs stay on disk, and the projects are listed with the reason.
    #[tokio::test]
    async fn what_this_version_cant_read_is_kept() {
        let (app, root) = app("unreadable");
        let mut ids = Vec::new();
        for _ in 0..3 {
            let body = json!({ "project": "two-cells", "replications": 1 });
            let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
            let id = run["id"].as_str().unwrap().to_string();
            wait_for(&app, &id).await;
            ids.push(id);
        }
        let runs = root.join("runs");
        let older = |file: PathBuf| {
            let text = fs::read_to_string(&file).unwrap();
            assert!(text.contains("/1\n"), "{text}");
            fs::write(&file, text.replacen("/1\n", "/0.1\n", 1)).unwrap();
        };
        older(runs.join(&ids[0]).join("model.yaml"));
        fs::write(runs.join(&ids[1]).join(RUN_RECORD), "{").unwrap();
        older(root.join("projects/two-cells/project.yaml"));

        let app = reopen(&root);
        for id in &ids {
            assert!(runs.join(id).join("report.html").exists(), "{id}");
        }
        let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
        let listed = list["runs"].as_array().unwrap();
        assert_eq!(listed.len(), 1, "{list}");
        assert_eq!(listed[0]["id"], json!(ids[2]));
        let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
        assert_eq!(list["unreadable"][0]["id"], "two-cells", "{list}");
        let why = list["unreadable"][0]["error"].as_str().unwrap();
        assert!(why.contains("simulancer-project/0.1"), "{why}");
        assert_eq!(list["unreadable"].as_array().unwrap().len(), 1);

        // A new run doesn't take a kept one's number.
        let body = json!({ "project": "bank-branch", "replications": 1 });
        let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        let number = |id: &str| run_number(id).unwrap();
        assert!(number(run["id"].as_str().unwrap()) > number(&ids[2]));
        wait_for(&app, run["id"].as_str().unwrap()).await;
        fs::remove_dir_all(root).unwrap();
    }

    /// Data files: added on the Data tab, read by the model, kept with each
    /// run (so it comes back after a restart), and not removable while used.
    #[tokio::test]
    async fn models_read_the_projects_data_files() {
        let (app, root) = app("data");
        let base = "/api/v1/projects/conveyor-line";
        let text = "day;minutes\n1;0,6\n1;0,9\n2;0,7\n2;1,1\n";
        let (status, body) = call(
            &app,
            "POST",
            &format!("{base}/data"),
            Some(json!({ "name": "lathe.csv", "text": text })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["files"][0]["path"], "data/lathe.csv");
        assert_eq!(body["files"][0]["rows"], 4);
        assert_eq!(body["files"][0]["columns"], json!(["day", "minutes"]));
        assert_eq!(body["saved"]["message"], "Added data/lathe.csv");
        for bad in ["../x.csv", "x.yaml", "a/b.csv"] {
            let (status, _) = call(
                &app,
                "POST",
                &format!("{base}/data"),
                Some(json!({ "name": bad, "text": text })),
            )
            .await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
        }

        let change = |file: &str| {
            json!({ "changes": {
                "servers.lathe.process_time": format!("empirical(file: {file}, column: minutes, unit: min)")
            }, "message": "Lathe times from data" })
        };
        let (_, missing) = call(
            &app,
            "POST",
            &format!("{base}/check"),
            Some(change("data/none.csv")),
        )
        .await;
        assert_eq!(missing["ok"], false);
        assert!(
            missing["errors"]
                .to_string()
                .contains("no data file `data/none.csv`"),
            "{missing}"
        );
        let (status, saved) = call(
            &app,
            "POST",
            &format!("{base}/save"),
            Some(change("data/lathe.csv")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (status, _) = call(&app, "DELETE", &format!("{base}/data/lathe.csv"), None).await;
        assert_eq!(status, StatusCode::CONFLICT);

        let (status, _) = call(&app, "POST", &format!("{base}/publish"), Some(json!({}))).await;
        assert_eq!(status, StatusCode::OK);
        let (_, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "conveyor-line", "version": "latest", "replications": 2 })),
        )
        .await;
        let id = run["id"].as_str().unwrap().to_string();
        let run = wait_for(&app, &id).await;
        assert_eq!(run["status"], "done", "{run}");
        let kept = root.join("runs").join(&id).join("inputs/data/lathe.csv");
        assert_eq!(fs::read_to_string(kept).unwrap(), text);

        // After a restart the run is back: its model reads the kept copy.
        let app = reopen(&root);
        let (_, again) = call(&app, "GET", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(again["status"], "done", "{again}");

        // Once the model doesn't read it, the file can go.
        let (_, _) = call(
            &app,
            "POST",
            &format!("{base}/save"),
            Some(
                json!({ "changes": { "servers.lathe.process_time": "1 min" }, "message": "Back" }),
            ),
        )
        .await;
        let (status, body) = call(&app, "DELETE", &format!("{base}/data/lathe.csv"), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["files"], json!([]));
        fs::remove_dir_all(root).unwrap();
    }

    /// Selecting the best (KN) runs in stages of ordinary comparisons: each
    /// step says what's still in the running and how many replications next.
    #[tokio::test]
    async fn selects_the_best_in_stages() {
        let (app, root) = app("select");
        let scenarios: Vec<Value> = [6, 12, 24]
            .iter()
            .map(|b| json!({ "name": format!("Buffer {b}"), "decisions": { "buffer": b } }))
            .collect();
        let mut alive: Vec<String> = std::iter::once("Current setup".to_string())
            .chain((0..3).map(|i| scenarios[i]["name"].as_str().unwrap().to_string()))
            .collect();
        let (mut replications, mut difference): (Option<u64>, Option<f64>) = (None, None);
        let mut stages = 0;
        let last = loop {
            stages += 1;
            let mut request = json!({
                "project": "conveyor-line",
                "scenarios": scenarios.iter().filter(|s| alive.contains(&s["name"].as_str().unwrap().to_string())).collect::<Vec<_>>(),
            });
            if let Some(r) = replications {
                request["replications"] = json!(r);
            }
            let (status, started) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
            assert_eq!(status, StatusCode::ACCEPTED, "{started}");
            for run in std::iter::once(&started["current"]["run"]).chain(
                started["scenarios"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| &s["run"]),
            ) {
                wait_for(&app, run.as_str().unwrap()).await;
            }
            let mut step = json!({
                "comparison": started["id"], "result": "Parts shipped per hour",
                "first": 30, "alternatives": 4, "candidates": alive,
            });
            match difference {
                None => step["share"] = json!(0.01),
                Some(d) => step["difference"] = json!(d),
            }
            let (status, step) = call(&app, "POST", "/api/v1/select", Some(step)).await;
            assert_eq!(status, StatusCode::OK, "{step}");
            difference = step["difference"].as_f64();
            alive = step["survivors"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s["name"].as_str().unwrap().to_string())
                .collect();
            match step["next"].as_u64() {
                Some(n) => {
                    assert!(n > step["replications"].as_u64().unwrap());
                    replications = Some(n);
                }
                None => break step,
            }
            assert!(stages < 10, "stages keep doubling up to the most needed");
        };
        assert!(difference.unwrap() > 0.0);
        assert!(!alive.is_empty());
        // A short buffer starves the mill: it's never the best.
        assert!(
            !alive.contains(&"Current setup".to_string()) || last["limited"] == true,
            "{last}"
        );

        // A result without a direction has no best; an unknown one is an error.
        let (_, c) = call(&app, "GET", "/api/v1/comparisons", None).await;
        let id = c["comparisons"][0]["id"].clone();
        for (result, status) in [("Nothing", StatusCode::BAD_REQUEST)] {
            let (got, _) = call(
                &app,
                "POST",
                "/api/v1/select",
                Some(json!({ "comparison": id, "result": result, "first": 30, "alternatives": 4, "share": 0.01 })),
            )
            .await;
            assert_eq!(got, status);
        }

        // A constraint on another key result (#159): what can't meet it is dropped.
        let everyone = json!(["Current setup", "Buffer 6", "Buffer 12", "Buffer 24"]);
        let with = |constraint: Value| {
            json!({ "comparison": id, "result": "Parts shipped per hour", "first": 30, "alternatives": 4,
                    "share": 0.01, "candidates": everyone, "constraint": constraint })
        };
        let (status, none) = call(
            &app,
            "POST",
            "/api/v1/select",
            Some(with(json!({ "result": "Lead time", "at_most": "1 s" }))),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{none}");
        assert_eq!(none["survivors"], json!([]));
        assert_eq!(none["dropped"].as_array().unwrap().len(), 4, "{none}");
        let (_, all) = call(
            &app,
            "POST",
            "/api/v1/select",
            Some(with(json!({ "result": "Lead time", "at_most": "10 d" }))),
        )
        .await;
        assert!(
            all["survivors"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s["meets"] == true),
            "{all}"
        );
        assert_eq!(all["dropped"], json!([]));
        let (status, bad) = call(
            &app,
            "POST",
            "/api/v1/select",
            Some(with(json!({ "result": "Lead time", "at_most": "5" }))),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(bad["error"].as_str().unwrap().contains("a time"), "{bad}");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn runs_published_versions_and_working_copies_with_changes() {
        let (app, root) = app("runs");
        let (status, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "version": "latest", "replications": 3 })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{run}");
        assert_eq!(run["version"], "v1");
        let run = wait_for(&app, run["id"].as_str().unwrap()).await;
        assert_eq!(run["status"], "done", "{run}");
        assert_eq!(run["progress"], json!({ "done": 3, "total": 3 }));
        for file in [
            "report.html",
            "summary.json",
            "replications.csv",
            "replications.parquet",
            "events.jsonl",
            "layout.json",
            "model.yaml",
        ] {
            assert!(
                run["files"].as_array().unwrap().contains(&json!(file)),
                "{run}"
            );
        }

        let changes = json!({ "project": "two-cells", "changes": { "sources.arrivals.output": { "rule": "round_robin" } }, "replications": 2 });
        let (status, run) = call(&app, "POST", "/api/v1/runs", Some(changes)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{run}");
        assert_eq!(run["label"], "Two cells working (with changes)");
        assert!(run["queued_at"].as_u64().unwrap() > 1_700_000_000, "{run}");
        let run = wait_for(&app, run["id"].as_str().unwrap()).await;
        let id = run["id"].as_str().unwrap();
        let (_, model) = call(
            &app,
            "GET",
            &format!("/api/v1/runs/{id}/files/model.yaml"),
            None,
        )
        .await;
        assert!(
            model.as_str().unwrap().contains("rule: round_robin"),
            "the run keeps the exact model it ran"
        );

        let (status, body) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "changes": { "experiment.replications": 0 } })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["errors"][0]["change"], "experiment.replications");
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "version": "v7" })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        fs::remove_dir_all(root).unwrap();
    }

    /// A request with the headers a browser sends.
    async fn from_browser(
        app: &Router,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut request = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            request = request.header(*k, *v);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, headers, String::from_utf8_lossy(&bytes).into())
    }

    #[tokio::test]
    async fn keeps_other_websites_out() {
        let (app, root) = app("other-sites");
        let local = ("host", "localhost:8080");
        // A name pointed at the server by another site (DNS rebinding).
        let (status, _, body) = from_browser(
            &app,
            "GET",
            "/api/v1/projects",
            &[("host", "evil.example:8080")],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("--allowed-host evil.example"), "{body}");
        let (status, _, _) = from_browser(&app, "GET", "/", &[("host", "192.168.0.60:8095")]).await;
        assert_eq!(status, StatusCode::OK);
        // A form on another site, posting without asking first.
        let archive = "/api/v1/projects/two-cells/archive";
        let (status, _, body) = from_browser(
            &app,
            "POST",
            archive,
            &[
                local,
                ("origin", "https://evil.example"),
                ("sec-fetch-site", "cross-site"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
        assert!(
            list.to_string().contains("two-cells"),
            "archived anyway: {list}"
        );
        // The server's own page, and a script.
        let (status, _, body) = from_browser(
            &app,
            "POST",
            archive,
            &[
                local,
                ("origin", "http://localhost:8080"),
                ("sec-fetch-site", "same-origin"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, _, body) =
            from_browser(&app, "POST", "/api/v1/projects/two-cells/restore", &[]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        // No other site may frame the pages; the report frame is the server's own.
        let (_, headers, _) = from_browser(&app, "GET", "/modeling", &[local]).await;
        assert_eq!(headers[header::X_FRAME_OPTIONS], "SAMEORIGIN");
        assert_eq!(
            headers[header::CONTENT_SECURITY_POLICY],
            "frame-ancestors 'self'"
        );
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        // Behind a proxy that passes its public name.
        let proxied = router(
            AppState::start(
                Projects::new(root.join("projects")),
                Scenarios::new(root.join("scenarios")),
                root.join("runs"),
                1,
            )
            .with_hosts(Hosts::new(&["simulator.example.com".into()]).unwrap()),
        );
        let (status, _, body) = from_browser(
            &proxied,
            "GET",
            "/api/v1/projects",
            &[("host", "simulator.example.com")],
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    #[test]
    fn a_period_of_the_day_is_a_change_path() {
        let base = "format: simulancer/1\nname: line\nentities: { part: {} }\n\
            sources:\n  arrivals:\n    creates: part\n    arrivals_per_hour: { \"08:00-12:00\": 30, \"12:00-18:00\": 20 }\n\
            servers:\n  machine: { capacity: { \"08:00-18:00\": 2 }, process_time: \"exponential(2 min)\" }\n\
            queues:\n  q1: { from: arrivals, to: machine }\n  q2: { from: machine, to: done }\n\
            sinks: { done: {} }\nexperiment: { replications: 2, run_length: \"1 d\" }\n";
        let mut changes = Map::new();
        changes.insert(
            "sources.arrivals.arrivals_per_hour.08:00-12:00".into(),
            json!(45),
        );
        changes.insert("servers.machine.capacity.08:00-18:00".into(), json!(3));
        let (_, merged) =
            apply_changes(base, "model.yaml", &changes, &simulancer_model::NoDataFiles)
                .unwrap_or_else(|e| panic!("{e:?}"));
        let tree = simulancer_model::to_tree(&merged).unwrap();
        assert_eq!(
            tree["sources"]["arrivals"]["arrivals_per_hour"]["08:00-12:00"],
            45
        );
        assert_eq!(
            tree["sources"]["arrivals"]["arrivals_per_hour"]["12:00-18:00"],
            20
        );
        assert_eq!(tree["servers"]["machine"]["capacity"]["08:00-18:00"], 3);

        let mut bad = Map::new();
        bad.insert("servers.machine.capacity 2".into(), json!(3));
        assert!(apply_changes(base, "model.yaml", &bad, &simulancer_model::NoDataFiles).is_err());
    }

    #[tokio::test]
    async fn renames_archives_restores_and_deletes_projects() {
        let (app, root) = app("manage");
        let ids = |v: &Value| -> Vec<String> {
            v["projects"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| p["id"].as_str().unwrap().to_string())
                .collect()
        };
        let (status, body) = call(
            &app,
            "PATCH",
            "/api/v1/projects/two-cells",
            Some(json!({ "name": "Two mills", "description": "" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            (body["name"].as_str(), body["saved"].as_bool()),
            (Some("Two mills"), Some(true))
        );
        assert_eq!(body["description"], Value::Null);
        // A published version shows the project's current name.
        let (_, v1) = call(&app, "GET", "/api/v1/projects/two-cells?version=v1", None).await;
        assert_eq!(v1["name"], "Two mills");

        // Delete needs the archive first.
        let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
        assert_eq!(status, StatusCode::CONFLICT);
        call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/scenarios",
            Some(json!({ "version": "v1", "name": "More inspectors", "decisions": { "inspectors": 2 } })),
        )
        .await;
        let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
        assert_eq!(status, StatusCode::OK);
        let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
        assert!(!ids(&list).contains(&"two-cells".to_string()));
        let (_, archived) = call(&app, "GET", "/api/v1/projects?archived=true", None).await;
        assert_eq!(ids(&archived), ["two-cells"]);
        assert_eq!(archived["projects"][0]["name"], "Two mills");
        let (status, _) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/restore", None).await;
        assert_eq!(status, StatusCode::OK);
        let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/restore", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (_, scenarios) = call(
            &app,
            "GET",
            "/api/v1/projects/two-cells/scenarios?version=v1",
            None,
        )
        .await;
        assert_eq!(
            scenarios["scenarios"].as_array().unwrap().len(),
            1,
            "scenarios survive the archive"
        );

        call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
        let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, archived) = call(&app, "GET", "/api/v1/projects?archived=true", None).await;
        assert!(ids(&archived).is_empty());
        assert!(!root.join("scenarios/two-cells.json").exists());
        let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        fs::remove_dir_all(root).unwrap();
    }

    /// Deleting a project takes its runs and comparisons along, so a new
    /// project with the same id starts clean, before and after a restart.
    /// An Excel workbook sent to a project becomes a CSV file per sheet, and
    /// Fit from data reads a sheet of one (#217).
    #[tokio::test]
    async fn workbooks_as_data_files() {
        let (app, root) = app("workbooks");
        let book = include_bytes!("../tests/data/plant.xlsx");
        let b64 = base64_for_tests(book);
        let base = "/api/v1/projects/two-cells";
        let (status, body) = call(
            &app,
            "POST",
            &format!("{base}/data"),
            Some(json!({ "name": "plant.xlsx", "base64": b64 })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let paths: Vec<&str> = body["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap())
            .collect();
        assert_eq!(paths, ["data/plant-loads.csv", "data/plant-times.csv"]);
        assert_eq!(
            body["saved"]["message"],
            "Added data/plant-times.csv, data/plant-loads.csv (from plant.xlsx)"
        );
        // Fit: two sheets with data, so it asks which; then which column.
        let (_, asked) = call(
            &app,
            "POST",
            "/api/v1/fit",
            Some(json!({ "name": "plant.xlsx", "base64": b64 })),
        )
        .await;
        assert_eq!(asked["sheets"], json!(["Times", "Loads"]));
        assert_eq!(asked["sheet"], Value::Null);
        let (status, fitted) = call(&app, "POST", "/api/v1/fit", Some(json!({ "name": "plant.xlsx", "base64": b64, "sheet": "Times", "column": "minutes" }))).await;
        assert_eq!(status, StatusCode::OK, "{fitted}");
        assert_eq!(fitted["count"], 40);
        assert_eq!(fitted["sheet"], "Times");
        // Not a workbook.
        let (status, body) = call(
            &app,
            "POST",
            &format!("{base}/data"),
            Some(json!({ "name": "x.xlsx", "base64": base64_for_tests(b"plain text") })),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body["error"]
                .as_str()
                .unwrap()
                .contains("can't read it as an Excel workbook"),
            "{body}"
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn base64_for_tests(bytes: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let n =
                chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
            for i in 0..4 {
                out.push(if i <= chunk.len() {
                    A[(n >> (18 - 6 * i) & 63) as usize] as char
                } else {
                    '='
                });
            }
        }
        out
    }

    #[tokio::test]
    async fn deleting_a_project_removes_its_runs_and_comparisons() {
        let (app, root) = app("forget");
        let compare = |project: &str| {
            json!({
                "project": project,
                "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
                "replications": 2,
            })
        };
        let mut runs = Vec::new();
        for _ in 0..2 {
            let (status, c) = call(
                &app,
                "POST",
                "/api/v1/comparisons",
                Some(compare("two-cells")),
            )
            .await;
            assert_eq!(status, StatusCode::ACCEPTED, "{c}");
            for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
                runs.push(run.as_str().unwrap().to_string());
            }
        }
        // Another project's run, which has to stay.
        let other = json!({ "project": "warehouse", "replications": 2 });
        let (status, run) = call(&app, "POST", "/api/v1/runs", Some(other)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{run}");
        runs.push(run["id"].as_str().unwrap().to_string());
        for run in &runs {
            wait_for(&app, run).await;
        }
        let comparisons_dir = root.join("runs").join(COMPARISONS_DIR);
        assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 2);

        call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
        let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
        assert_eq!(list["comparisons"], json!([]));
        let (_, left) = call(&app, "GET", "/api/v1/runs", None).await;
        let left: Vec<&str> = left["runs"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["project"].as_str().unwrap())
            .collect();
        assert_eq!(left, ["warehouse"]);
        assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 0);
        let folders = fs::read_dir(root.join("runs"))
            .unwrap()
            .flatten()
            .filter(|e| e.file_name() != COMPARISONS_DIR)
            .count();
        assert_eq!(folders, 1, "only warehouse's run folder is left");

        // A new two-cells has nothing of the old one, also after a restart.
        let body = json!({ "id": "two-cells", "template": "two-cells" });
        let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED);
        let app = reopen(&root);
        let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
        assert_eq!(list["comparisons"], json!([]));
        let (_, all) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(all["runs"].as_array().unwrap().len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    /// Results left by a project deleted by hand (or before deleting took them
    /// along) go when a project with that id is created.
    #[tokio::test]
    async fn a_new_project_clears_what_an_old_one_left() {
        let (app, root) = app("leftovers");
        let request = json!({
            "project": "two-cells",
            "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
            "replications": 2,
        });
        let (_, c) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
            wait_for(&app, run.as_str().unwrap()).await;
        }
        fs::remove_dir_all(root.join("projects/two-cells")).unwrap();
        let app = reopen(&root);
        let comparisons_dir = root.join("runs").join(COMPARISONS_DIR);
        assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 1);

        let body = json!({ "id": "two-cells", "template": "two-cells" });
        let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 0);
        let (_, runs) = call(&app, "GET", "/api/v1/runs", None).await;
        assert_eq!(runs["runs"], json!([]));
        let app = reopen(&root);
        let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
        assert_eq!(list["comparisons"], json!([]));
        fs::remove_dir_all(root).unwrap();
    }

    /// A project's runs check the precision of the results it shows on the
    /// Simulation page, not the sinks'.
    /// A run's and a comparison's results as Excel workbooks (#218).
    #[tokio::test]
    async fn results_as_workbooks() {
        let (app, root) = app("xlsx");
        let (_, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "conveyor-line", "version": "latest", "replications": 3 })),
        )
        .await;
        let id = run["id"].as_str().unwrap().to_string();
        wait_for(&app, &id).await;
        let (status, headers, bytes) = call_bytes(
            &app,
            "GET",
            &format!("/api/v1/runs/{id}/files/results.xlsx"),
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], XLSX);
        assert!(
            headers[header::CONTENT_DISPOSITION]
                .to_str()
                .unwrap()
                .contains(".xlsx")
        );
        let sheets = crate::workbook::sheets(&bytes).unwrap();
        let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Key results", "Measures", "Replications"]);
        assert!(
            sheets[0].1.starts_with(
                "Result,Unit,Mean,± (95% CI),Low,High,Replications\nParts shipped per hour,per h,"
            ),
            "{}",
            sheets[0].1
        );
        assert_eq!(sheets[2].1.lines().count(), 4, "a row per replication");

        let body = json!({ "project": "conveyor-line", "replications": 3, "scenarios": [{ "name": "Faster mill", "decisions": { "mill": "faster" } }] });
        let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{c}");
        let cid = c["id"].as_str().unwrap().to_string();
        for _ in 0..600 {
            let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{cid}"), None).await;
            if c["status"] == "done" {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let (status, _, bytes) = call_bytes(
            &app,
            "GET",
            &format!("/api/v1/comparisons/{cid}/results.xlsx"),
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let sheets = crate::workbook::sheets(&bytes).unwrap();
        let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Comparison", "Current setup", "Faster mill"]);
        assert!(
            sheets[0]
                .1
                .lines()
                .nth(1)
                .unwrap()
                .starts_with("Faster mill,Parts shipped per hour,per h,"),
            "{}",
            sheets[0].1
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// A run is named after its project, and headers take only ASCII.
    #[tokio::test]
    async fn a_workbook_of_a_project_with_accents_downloads() {
        let (app, root) = app("xlsx-accents");
        let (status, _) = call(
            &app,
            "PATCH",
            "/api/v1/projects/conveyor-line",
            Some(json!({ "name": "Linha de produção" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "conveyor-line", "replications": 2 })),
        )
        .await;
        assert_eq!(run["label"], "Linha de produção working");
        let id = run["id"].as_str().unwrap().to_string();
        wait_for(&app, &id).await;
        let (status, headers, bytes) = call_bytes(
            &app,
            "GET",
            &format!("/api/v1/runs/{id}/files/results.xlsx"),
            Vec::new(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers[header::CONTENT_DISPOSITION],
            "attachment; filename=\"Linha-de-produ__o-working.xlsx\"; \
             filename*=UTF-8''Linha-de-produ%C3%A7%C3%A3o-working.xlsx"
        );
        assert!(crate::workbook::sheets(&bytes).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn runs_check_the_projects_results() {
        let (app, root) = app("precision");
        let (status, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "version": "latest", "replications": 4 })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{run}");
        let id = run["id"].as_str().unwrap();
        wait_for(&app, id).await;
        let (_, summary) = call(
            &app,
            "GET",
            &format!("/api/v1/runs/{id}/files/summary.json"),
            None,
        )
        .await;
        let labels: Vec<&str> = summary["precision_check"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["label"].as_str().unwrap())
            .collect();
        assert_eq!(
            labels,
            ["Parts shipped per hour", "Lead time", "Inspection busy"]
        );
        fs::remove_dir_all(root).unwrap();
    }

    /// A comparison of two scenarios or more ranks every alternative on each
    /// result with a direction.
    #[tokio::test]
    async fn comparisons_of_several_scenarios_are_ranked() {
        let (app, root) = app("ranking");
        let request = json!({
            "project": "two-cells",
            "scenarios": [
                { "name": "Inspectors: 2", "decisions": { "inspectors": 2 } },
                { "name": "Inspectors: 3", "decisions": { "inspectors": 3 } },
            ],
            "replications": 5,
        });
        let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{c}");
        let id = c["id"].as_str().unwrap().to_string();
        let mut runs = vec![c["current"]["run"].as_str().unwrap().to_string()];
        for s in c["scenarios"].as_array().unwrap() {
            runs.push(s["run"].as_str().unwrap().to_string());
        }
        for run in &runs {
            wait_for(&app, run).await;
        }
        let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
        let ranking = c["ranking"].as_array().unwrap();
        assert!(!ranking.is_empty(), "{c}");
        for r in ranking {
            let names = ["the current setup", "Inspectors: 2", "Inspectors: 3"];
            assert!(names.contains(&r["best"].as_str().unwrap()), "{r}");
            assert_eq!(r["others"].as_array().unwrap().len(), 2);
            let sentence = r["sentence"].as_str().unwrap();
            assert!(sentence.starts_with(r["label"].as_str().unwrap()), "{r}");
            assert!(r["clear"].is_boolean(), "{r}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// With roles on, a decider builds and compares scenarios of published
    /// versions, and gets a 403 on everything that changes a model or project.
    #[tokio::test]
    async fn deciders_cant_change_models() {
        let root =
            std::env::temp_dir().join(format!("simulancer-serve-{}-roles", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("projects")).unwrap();
        let projects = Projects::new(root.join("projects"));
        projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
        let state = AppState::start(
            projects,
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            2,
        )
        .with_roles(Some(Roles {
            header: "x-forwarded-groups".parse().unwrap(),
            modelers: vec!["engineering".into()],
        }));
        let app = router(state);
        let as_who = |groups: &'static str| {
            let app = app.clone();
            move |method: &'static str, uri: String, body: Option<Value>| {
                let app = app.clone();
                async move {
                    let request = Request::builder()
                        .method(method)
                        .uri(uri)
                        .header(header::CONTENT_TYPE, "application/json")
                        .header("x-forwarded-groups", groups)
                        .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
                        .unwrap();
                    let response = app.oneshot(request).await.unwrap();
                    let status = response.status();
                    let bytes = response.into_body().collect().await.unwrap().to_bytes();
                    (
                        status,
                        serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
                    )
                }
            }
        };
        let decider = as_who("managers");
        let modeler = as_who("staff, engineering");

        let (_, me) = decider("GET", "/api/v1/me".into(), None).await;
        assert_eq!(me, json!({ "role": "decider", "login": false }));
        let (_, me) = modeler("GET", "/api/v1/me".into(), None).await;
        assert_eq!(me["role"], "modeler");

        // What a decider may do.
        let published = "/api/v1/projects/two-cells?version=latest";
        let (status, project) = decider("GET", published.into(), None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            project["access"],
            json!({ "modeling": false, "simulation": true, "manage": false })
        );
        let (status, scenario) = decider(
            "POST",
            "/api/v1/projects/two-cells/scenarios".into(),
            Some(json!({ "version": "v1", "name": "Two inspectors", "decisions": { "inspectors": 2 } })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{scenario}");
        let (status, c) = decider(
            "POST",
            "/api/v1/comparisons".into(),
            Some(
                json!({ "project": "two-cells", "scenarios": [scenario["id"]], "replications": 2 }),
            ),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{c}");
        let mut runs = vec![c["current"]["run"].as_str().unwrap().to_string()];
        for s in c["scenarios"].as_array().unwrap() {
            runs.push(s["run"].as_str().unwrap().to_string());
        }
        let (status, run) = decider(
            "POST",
            "/api/v1/runs".into(),
            Some(json!({ "project": "two-cells", "version": "v1", "replications": 2 })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED);
        runs.push(run["id"].as_str().unwrap().to_string());

        // What only modelers may do.
        for (method, uri, body) in [
            ("GET", "/modeling?project=two-cells".to_string(), None),
            ("GET", "/api/v1/projects/two-cells".to_string(), None),
            (
                "POST",
                "/api/v1/projects".to_string(),
                Some(json!({ "id": "x" })),
            ),
            (
                "PATCH",
                "/api/v1/projects/two-cells".to_string(),
                Some(json!({ "name": "Y" })),
            ),
            (
                "POST",
                "/api/v1/projects/two-cells/save".to_string(),
                Some(json!({ "message": "m" })),
            ),
            (
                "POST",
                "/api/v1/projects/two-cells/publish".to_string(),
                Some(json!({})),
            ),
            (
                "POST",
                "/api/v1/projects/two-cells/archive".to_string(),
                None,
            ),
            ("DELETE", "/api/v1/projects/two-cells".to_string(), None),
            (
                "POST",
                "/api/v1/runs".to_string(),
                Some(json!({ "project": "two-cells" })),
            ),
            (
                "POST",
                "/api/v1/runs".to_string(),
                Some(
                    json!({ "project": "two-cells", "version": "v1", "changes": { "experiment.seed": 2 } }),
                ),
            ),
        ] {
            let (status, _) = decider(method, uri.clone(), body).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
        }
        let (status, _) = modeler(
            "PATCH",
            "/api/v1/projects/two-cells".into(),
            Some(json!({ "name": "Two mills" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        // The runs write into root until they finish.
        for run in &runs {
            wait_for(&app, run).await;
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn creates_projects_from_existing_ones() {
        let (app, root) = app("create");
        let body = json!({ "id": "line-2", "name": "Second line", "from": "conveyor-line" });
        let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body.clone())).await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, project) = call(&app, "GET", "/api/v1/projects/line-2", None).await;
        assert_eq!(project["name"], "Second line");
        assert_eq!(project["valid"], true);
        assert!(project["layout"].is_object());
        assert!(
            project["versions"].as_array().unwrap().is_empty(),
            "not published yet"
        );
        let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        fs::remove_dir_all(root).unwrap();
    }

    /// A copy's model reads its data files: CSV files and workbooks, also
    /// those only a decision's choice names.
    #[tokio::test]
    async fn a_copy_keeps_the_data_files() {
        let (app, root) = app("copy-data");
        for body in [
            json!({ "id": "logged", "template": "data-to-model" }),
            json!({ "id": "logged-2", "from": "logged" }),
        ] {
            let (status, body) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
            assert_eq!(status, StatusCode::CREATED, "{body}");
        }
        let (_, copy) = call(&app, "GET", "/api/v1/projects/logged-2", None).await;
        assert_eq!(copy["valid"], true, "{}", copy["errors"]);
        assert_eq!(copy["decision_problems"], json!([]));
        for file in ["data/service-times.csv", "data/time-study.xlsx"] {
            let of = |id: &str| fs::read(root.join("projects").join(id).join(file)).unwrap();
            assert!(of("logged") == of("logged-2"), "{file} is copied as it is");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn documentation_is_saved_with_the_model() {
        let (app, root) = app("documentation");
        let uri = "/api/v1/projects/bank-branch";
        let (_, project) = call(&app, "GET", uri, None).await;
        assert!(
            project["documentation"]
                .as_str()
                .unwrap()
                .starts_with("# Bank branch\n")
        );
        assert!(
            project["documentation_html"]
                .as_str()
                .unwrap()
                .starts_with("<h1>Bank branch</h1>")
        );

        // A copy keeps it; a blank project has none.
        let copy = json!({ "id": "branch-2", "from": "bank-branch" });
        call(&app, "POST", "/api/v1/projects", Some(copy)).await;
        let (_, copied) = call(&app, "GET", "/api/v1/projects/branch-2", None).await;
        assert_eq!(copied["documentation"], project["documentation"]);
        call(
            &app,
            "POST",
            "/api/v1/projects",
            Some(json!({ "id": "empty" })),
        )
        .await;
        let (_, blank) = call(&app, "GET", "/api/v1/projects/empty", None).await;
        assert_eq!(blank["documentation"], "");
        assert_eq!(blank["documentation_html"], "");

        // Checking renders the draft, safely; nothing is written.
        let draft = "# Notes\n\nTellers <script>x()</script> rotate.";
        let (_, checked) = call(
            &app,
            "POST",
            &format!("{uri}/check"),
            Some(json!({ "documentation": draft })),
        )
        .await;
        let html = checked["documentation_html"].as_str().unwrap();
        assert!(
            html.contains("<h1>Notes</h1>") && !html.contains("<script"),
            "{html}"
        );
        assert!(
            fs::read_to_string(root.join("projects/bank-branch/README.md"))
                .unwrap()
                .starts_with("# Bank")
        );

        // Saving writes README.md as a version; published versions keep theirs.
        let save = json!({ "documentation": draft, "message": "Explained the tellers" });
        let (status, saved) = call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["saved"]["message"], "Explained the tellers");
        let (_, project) = call(&app, "GET", uri, None).await;
        assert_eq!(project["documentation"], format!("{draft}\n"));
        let (_, published) = call(&app, "GET", &format!("{uri}?version=v1"), None).await;
        assert!(
            published["documentation"]
                .as_str()
                .unwrap()
                .starts_with("# Bank branch")
        );

        // Emptied, the file goes.
        let (status, _) = call(
            &app,
            "POST",
            &format!("{uri}/save"),
            Some(json!({ "documentation": "  \n" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(!root.join("projects/bank-branch/README.md").exists());
        let (_, project) = call(&app, "GET", uri, None).await;
        assert_eq!(project["documentation"], "");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn documentation_has_pages_that_link_to_each_other() {
        let (app, root) = app("doc-pages");
        let uri = "/api/v1/projects/bank-branch";
        let (_, project) = call(&app, "GET", uri, None).await;
        let pages = project["pages"].as_array().unwrap();
        let own = pages.len(); // the template's README and its docs pages
        assert!(own > 1);
        assert_eq!(pages[0]["page"], "");
        assert_eq!(pages[0]["file"], "README.md");
        assert_eq!(pages[0]["title"], "Bank branch");

        // Several pages are saved as one version; the home page links to them.
        let home = format!(
            "{}\nSee [the tellers](docs/tellers.md#breaks).\n",
            pages[0]["text"].as_str().unwrap()
        );
        let save = json!({
            "pages": {
                "": home,
                "tellers": "# Tellers\n\nBack [home](../README.md), on to [Queues](queues.md).",
                "queues": "# Queues\n\nOne line for all tellers.",
            },
            "message": "Wrote the pages",
        });
        let (status, saved) = call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["saved"]["message"], "Wrote the pages");
        assert!(root.join("projects/bank-branch/docs/tellers.md").exists());
        let (_, project) = call(&app, "GET", uri, None).await;
        let pages = project["pages"].as_array().unwrap();
        let titles: Vec<&str> = pages.iter().map(|p| p["title"].as_str().unwrap()).collect();
        assert_eq!(pages.len(), own + 2);
        assert_eq!(titles[0], "Bank branch", "home first");
        assert!(titles[1..].is_sorted(), "then by title: {titles:?}");
        let page = |name: &str| pages.iter().find(|p| p["page"] == name).unwrap();
        assert_eq!(page("queues")["title"], "Queues");
        let home_links = pages[0]["links"].as_array().unwrap();
        assert!(home_links.contains(&json!("tellers")), "{home_links:?}");
        assert!(
            pages[0]["html"]
                .as_str()
                .unwrap()
                .contains(r##"href="?page=tellers#breaks""##)
        );
        assert_eq!(page("tellers")["links"], json!(["", "queues"]));
        // The published version has only its own pages.
        let (_, published) = call(&app, "GET", &format!("{uri}?version=v1"), None).await;
        assert_eq!(published["pages"].as_array().unwrap().len(), own);

        // Checking renders the pages being edited.
        let (_, checked) = call(
            &app,
            "POST",
            &format!("{uri}/check"),
            Some(json!({ "pages": { "queues": "[x](tellers.md)" } })),
        )
        .await;
        assert_eq!(checked["pages"]["queues"]["links"], json!(["tellers"]));
        let (status, _) = call(
            &app,
            "POST",
            &format!("{uri}/save"),
            Some(json!({ "pages": { "../x": "# X" } })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);

        // Renaming fixes the links to it, and its title.
        let rename = json!({ "from": "tellers", "to": "teller-rules", "title": "Teller rules" });
        let (status, renamed) =
            call(&app, "POST", &format!("{uri}/pages/rename"), Some(rename)).await;
        assert_eq!(status, StatusCode::OK, "{renamed}");
        assert_eq!(
            renamed["saved"]["message"],
            "Renamed the page “Tellers” to “Teller rules”"
        );
        let (_, project) = call(&app, "GET", uri, None).await;
        let page = |name: &str| {
            project["pages"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["page"] == name)
                .cloned()
        };
        assert!(page("tellers").is_none());
        let renamed = page("teller-rules").unwrap();
        assert!(
            renamed["text"]
                .as_str()
                .unwrap()
                .starts_with("# Teller rules\n")
        );
        assert!(
            page("").unwrap()["text"]
                .as_str()
                .unwrap()
                .contains("(docs/teller-rules.md#breaks)")
        );
        let (status, _) = call(
            &app,
            "POST",
            &format!("{uri}/pages/rename"),
            Some(json!({ "from": "queues", "to": "teller-rules" })),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT);

        // A copy has the pages; a page is removed by saving it as null.
        let copy = json!({ "id": "branch-2", "from": "bank-branch" });
        call(&app, "POST", "/api/v1/projects", Some(copy)).await;
        let (_, copied) = call(&app, "GET", "/api/v1/projects/branch-2", None).await;
        assert_eq!(copied["pages"].as_array().unwrap().len(), own + 2);
        let remove = json!({ "pages": { "queues": null }, "message": "Deleted the page Queues" });
        let (status, _) = call(&app, "POST", &format!("{uri}/save"), Some(remove)).await;
        assert_eq!(status, StatusCode::OK);
        assert!(!root.join("projects/bank-branch/docs/queues.md").exists());
        fs::remove_dir_all(root).unwrap();
    }

    /// A page saved from an old tab doesn't replace what was saved since.
    #[tokio::test]
    async fn pages_changed_since_are_not_replaced() {
        let (app, root) = app("doc-conflicts");
        let uri = "/api/v1/projects/bank-branch";
        let save = format!("{uri}/save");
        let (_, opened) = call(&app, "GET", uri, None).await;
        let home = opened["pages"][0]["text"].clone();
        let versions = opened["history"].as_array().unwrap().len();
        let write = |pages: Value, before: Value| json!({ "pages": pages, "pages_before": before });

        // Two people open it; the first to save goes through.
        let first = write(
            json!({ "": "# First", "rules": "# Rules" }),
            json!({ "": home, "rules": null }),
        );
        let (status, saved) = call(&app, "POST", &save, Some(first)).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        // The second's page, the same new page, a removal, and what goes with
        // them (another page, the model) are all refused.
        let text = "# First\n";
        for (mut body, changed) in [
            (
                write(json!({ "": "# Second" }), json!({ "": home })),
                json!([""]),
            ),
            (
                write(json!({ "rules": "# Mine" }), json!({ "rules": null })),
                json!(["rules"]),
            ),
            (write(json!({ "": null }), json!({ "": home })), json!([""])),
            (
                write(
                    json!({ "": "# Second", "more": "# More" }),
                    json!({ "": home, "more": null }),
                ),
                json!([""]),
            ),
        ] {
            body["changes"] = json!({ "experiment.seed": 77 });
            let (status, answer) = call(&app, "POST", &save, Some(body)).await;
            assert_eq!(status, StatusCode::CONFLICT, "{answer}");
            assert_eq!(answer["pages_changed"], changed);
        }
        let (_, now) = call(&app, "GET", uri, None).await;
        assert_eq!(now["pages"][0]["text"], text);
        assert_ne!(now["tree"]["experiment"]["seed"], 77);
        assert_eq!(now["history"].as_array().unwrap().len(), versions + 1);
        assert!(!root.join("projects/bank-branch/docs/more.md").exists());

        // From what's saved now it goes through, and so does a script that
        // doesn't say what it started from.
        let again = write(json!({ "": "# Second" }), json!({ "": text }));
        let (status, _) = call(&app, "POST", &save, Some(again)).await;
        assert_eq!(status, StatusCode::OK);
        let script = json!({ "pages": { "": "# Script" } });
        let (status, _) = call(&app, "POST", &save, Some(script)).await;
        assert_eq!(status, StatusCode::OK);
        // A page someone removed is no longer what was opened.
        let gone = json!({ "pages": { "rules": null } });
        call(&app, "POST", &save, Some(gone)).await;
        let late = write(
            json!({ "rules": "# Late" }),
            json!({ "rules": "# Rules\n" }),
        );
        let (status, _) = call(&app, "POST", &save, Some(late)).await;
        assert_eq!(status, StatusCode::CONFLICT);
        // Names are checked before any file is read.
        let outside = write(json!({ "": "# X" }), json!({ "../../x": "a" }));
        let (status, _) = call(&app, "POST", &save, Some(outside)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn the_documentation_shows_the_projects_images() {
        let (app, root) = app("doc-images");
        let uri = "/api/v1/projects/bank-branch";
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 64]].concat();
        let (status, _, body) = call_bytes(
            &app,
            "PUT",
            &format!("{uri}/images/front-door.png"),
            png.clone(),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        assert!(
            root.join("projects/bank-branch/docs/images/front-door.png")
                .exists()
        );

        // Served as what it is, from the working copy; listed with its size.
        let (status, headers, bytes) =
            call_bytes(&app, "GET", &format!("{uri}/images/front-door.png"), vec![]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(bytes, png);
        let (_, listed) = call(&app, "GET", &format!("{uri}/images"), None).await;
        assert_eq!(
            listed["images"],
            json!([{ "name": "front-door.png", "size": 72 }])
        );

        // Not an image, not a name, SVG, too big: refused.
        for (name, body, status) in [
            (
                "fake.png",
                b"<html>".to_vec(),
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
            ),
            ("Front Door.png", png.clone(), StatusCode::BAD_REQUEST),
            ("plan.svg", b"<svg/>".to_vec(), StatusCode::BAD_REQUEST),
            (
                "big.png",
                [png.as_slice(), &vec![0; IMAGE_LIMIT]].concat(),
                StatusCode::PAYLOAD_TOO_LARGE,
            ),
        ] {
            let (got, _, _) = call_bytes(
                &app,
                "PUT",
                &format!("{uri}/images/{}", name.replace(' ', "%20")),
                body,
            )
            .await;
            assert_eq!(got, status, "{name}");
        }

        // A page shows it; the published version's page gets it from that version.
        let save =
            json!({ "pages": { "": "# Bank\n\n![The front door](docs/images/front-door.png)\n" } });
        call(&app, "POST", &format!("{uri}/save"), Some(save)).await;
        call(&app, "POST", &format!("{uri}/publish"), Some(json!({}))).await;
        let (_, project) = call(&app, "GET", &format!("{uri}?version=latest"), None).await;
        let home = &project["pages"][0];
        assert_eq!(home["images"], json!(["front-door.png"]));
        let html = home["html"].as_str().unwrap();
        assert!(
            html.contains(r#"<img src="api/v1/projects/bank-branch/images/front-door.png?version=v2" alt="The front door" />"#),
            "{html}"
        );
        let (status, _, bytes) = call_bytes(
            &app,
            "GET",
            &format!("{uri}/images/front-door.png?version=v2"),
            vec![],
        )
        .await;
        assert_eq!((status, bytes), (StatusCode::OK, png.clone()));

        // A copy has it; removing it saves a version, and the published one keeps it.
        let copy = json!({ "id": "branch-2", "from": "bank-branch" });
        call(&app, "POST", "/api/v1/projects", Some(copy)).await;
        let (status, _, _) = call_bytes(
            &app,
            "GET",
            "/api/v1/projects/branch-2/images/front-door.png",
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = call_bytes(
            &app,
            "DELETE",
            &format!("{uri}/images/front-door.png"),
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) =
            call_bytes(&app, "GET", &format!("{uri}/images/front-door.png"), vec![]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _, _) = call_bytes(
            &app,
            "GET",
            &format!("{uri}/images/front-door.png?version=v2"),
            vec![],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn new_projects_start_as_a_simple_line() {
        let (app, root) = app("template");
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/projects",
            Some(json!({ "id": "line-3", "name": "Line 3" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, project) = call(&app, "GET", "/api/v1/projects/line-3", None).await;
        assert_eq!(project["valid"], true, "{project}");
        assert_eq!(project["tree"]["name"], "line-3");
        assert!(project["layout"]["objects"]["machine"].is_object());
        fs::remove_dir_all(root).unwrap();
    }

    /// The check warns about a server more parts reach than it can take.
    #[tokio::test]
    async fn the_check_warns_about_an_overloaded_server() {
        let (app, root) = app("overload");
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/projects",
            Some(json!({ "id": "line", "name": "Line" })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        let (_, project) = call(&app, "GET", "/api/v1/projects/line", None).await;
        let mut layout = project["layout"].clone();
        layout["conveyors"].as_object_mut().unwrap().remove("c1");
        let slow = json!({ "changes": {
            "conveyors.c1": null,
            "queues.q1": { "from": "arrivals", "to": "machine" },
            "servers.machine.process_time": "exponential(72 s)",
        }, "layout": layout });
        let (_, checked) = call(&app, "POST", "/api/v1/projects/line/check", Some(slow)).await;
        assert_eq!(checked["ok"], true, "{checked}");
        let warnings = checked["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{checked}");
        assert!(
            warnings[0]
                .as_str()
                .unwrap()
                .starts_with("`machine` can take about 50 parts/h"),
            "{warnings:?}"
        );
        let (_, as_is) = call(
            &app,
            "POST",
            "/api/v1/projects/line/check",
            Some(json!({ "changes": {} })),
        )
        .await;
        assert_eq!(as_is["warnings"], json!([]));
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn topology_edits_with_a_new_layout() {
        let (app, root) = app("topology");
        let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
        let mut layout = project["layout"].clone();
        // Remove the mill: its conveyors go, and the lathe ships directly.
        let changes = json!({
            "servers.mill": null,
            "conveyors.c3": null,
            "conveyors.c2.to": "shipping",
        });
        layout["objects"].as_object_mut().unwrap().remove("mill");
        layout["conveyors"].as_object_mut().unwrap().remove("c3");
        layout["conveyors"]["c2"]["path"] = json!([[14.5, 0, 0], [22.5, 0, 0], [22.5, 0, 0.5]]);
        let check = json!({ "changes": changes, "layout": layout });
        let (_, checked) = call(
            &app,
            "POST",
            "/api/v1/projects/conveyor-line/check",
            Some(check.clone()),
        )
        .await;
        // The mill decision now points at nothing.
        assert_eq!(checked["ok"], true, "{checked}");
        assert!(
            checked["decision_problems"]
                .as_array()
                .unwrap()
                .iter()
                .any(|p| p.as_str().unwrap().contains("decision `mill`")),
            "{checked}"
        );
        // Without the new layout, the saved one still fits: its mill and c3
        // are left out (#314).
        let (_, checked) = call(
            &app,
            "POST",
            "/api/v1/projects/conveyor-line/check",
            Some(json!({ "changes": changes })),
        )
        .await;
        assert_eq!(checked["ok"], true, "{checked}");

        let mut save = check;
        save["message"] = json!("No mill");
        let (status, saved) = call(
            &app,
            "POST",
            "/api/v1/projects/conveyor-line/save",
            Some(save),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
        assert!(project["tree"]["servers"].get("mill").is_none());
        assert!(project["layout"]["objects"].get("mill").is_none());
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn rejects_bad_ids_and_unknown_files() {
        let (app, root) = app("ids");
        for uri in [
            "/api/v1/projects/..%2Fetc",
            "/api/v1/projects/Two-Cells",
            "/api/v1/projects/nope",
        ] {
            let (status, _) = call(&app, "GET", uri, None).await;
            assert!(
                status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
                "{uri}: {status}"
            );
        }
        let (status, _) = call(&app, "GET", "/api/v1/runs/nope/files/report.html", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = call(&app, "GET", "/api/v1/runs/nope/files/secret.txt", None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn examples_expose_decisions_and_results() {
        let (app, root) = app("exposed");
        for id in ["two-cells", "conveyor-line", "bike-assembly"] {
            let (_, project) = call(
                &app,
                "GET",
                &format!("/api/v1/projects/{id}?version=latest"),
                None,
            )
            .await;
            assert_eq!(project["decision_problems"], json!([]), "{id}");
            assert!(project["decisions"].as_array().unwrap().len() >= 3, "{id}");
            assert!(project["results"].as_array().unwrap().len() >= 3, "{id}");
        }
        let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
        let inspectors = &project["decisions"][1];
        assert_eq!(inspectors["kind"], "number");
        assert_eq!(inspectors["current"], 1.0);
        assert_eq!(project["results"][1]["unit"], "s");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn publishing_needs_working_decisions() {
        let (app, root) = app("broken-decisions");
        // The engineer removes the inspection station's capacity line, which
        // the `inspectors` decision needs.
        let dir = root.join("projects/two-cells");
        let model = fs::read_to_string(dir.join("model.yaml")).unwrap();
        fs::write(
            dir.join("model.yaml"),
            model.replace("    capacity: 1 ", "    #capacity: 1 "),
        )
        .unwrap();
        let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
        assert!(
            project["decision_problems"][0]
                .as_str()
                .unwrap()
                .contains("has no `servers.inspect.capacity`"),
            "{project}"
        );
        crate::projects::git(&dir, &["commit", "-qam", "Drop capacity"]).unwrap();
        let (status, body) = call(
            &app,
            "POST",
            "/api/v1/projects/two-cells/publish",
            Some(json!({})),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["errors"][0]["file"], "project.yaml");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn engineers_edit_decisions_with_live_checks() {
        let (app, root) = app("edit-decisions");
        let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
        let mut decisions = project["project_file"]["decisions"].clone();
        assert!(decisions["buffer"].is_object());
        assert!(
            project["measures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["object"] == "mill" && m["measure"] == "busy")
        );

        // A new number decision, checked before saving: c3 isn't written in m.
        decisions["exit_buffer"] = json!({ "label": "Exit buffer", "path": "conveyors.c3.speed", "min": 1, "max": 2, "unit": "m" });
        let url = "/api/v1/projects/conveyor-line/check";
        let (_, checked) = call(&app, "POST", url, Some(json!({ "decisions": decisions }))).await;
        assert_eq!(checked["ok"], true);
        assert!(
            checked["decision_problems"][0]
                .as_str()
                .unwrap()
                .contains("write it in m"),
            "{checked}"
        );
        // Fixed, with pending model changes checked together.
        decisions["exit_buffer"] = json!({ "label": "Exit buffer", "path": "conveyors.c3.length", "min": 4, "max": 12, "unit": "m" });
        let results = json!([{ "label": "Mill busy", "object": "mill", "measure": "busy" }]);
        let body = json!({ "changes": { "conveyors.c3.length": "8 m" }, "decisions": decisions, "results": results });
        let (_, checked) = call(&app, "POST", url, Some(body.clone())).await;
        assert_eq!(checked["decision_problems"], json!([]), "{checked}");
        assert_eq!(checked["decisions"][3]["current"], 8.0);
        assert_eq!(checked["results"][0]["unit"], "fraction");

        let mut save = body;
        save["message"] = json!("Exit buffer for managers");
        let (status, saved) = call(
            &app,
            "POST",
            "/api/v1/projects/conveyor-line/save",
            Some(save),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
        assert_eq!(project["decisions"].as_array().unwrap().len(), 4);
        assert_eq!(project["results"][0]["label"], "Mill busy");
        assert_eq!(project["tree"]["conveyors"]["c3"]["length"], "8 m");

        // Only decisions changed: still a version.
        let mut fewer = project["project_file"]["decisions"].clone();
        fewer.as_object_mut().unwrap().remove("mill");
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/projects/conveyor-line/save",
            Some(json!({ "decisions": fewer, "message": "No mill decision" })),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
        assert_eq!(project["decisions"].as_array().unwrap().len(), 3);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn managers_save_scenarios_and_compare_them() {
        let (app, root) = app("compare");
        let url = "/api/v1/projects/two-cells/scenarios";
        let (status, two) = call(
            &app,
            "POST",
            url,
            Some(json!({ "decisions": { "inspectors": 2 } })),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{two}");
        assert_eq!(two["name"], "Inspectors: 2", "named after its changes");
        assert_eq!(two["version"], "v1", "pinned to the published version");

        for (bad, message) in [
            (json!({ "inspectors": 9 }), "between 1 and 3"),
            (json!({ "arrival_routing": "random" }), "no option"),
            (json!({ "speed": 1 }), "no decision `speed`"),
        ] {
            let (status, body) = call(&app, "POST", url, Some(json!({ "decisions": bad }))).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(
                body["errors"][0]["message"]
                    .as_str()
                    .unwrap()
                    .contains(message),
                "{body}"
            );
        }
        let (_, renamed) = call(
            &app,
            "PUT",
            &format!("{url}/s1"),
            Some(json!({ "name": "Second inspector" })),
        )
        .await;
        assert_eq!(renamed["name"], "Second inspector");
        let (_, list) = call(&app, "GET", url, None).await;
        assert_eq!(list["scenarios"][0]["summary"], "Inspectors: 2");

        // Compare the saved scenario, and one that changes nothing.
        let request = json!({
            "project": "two-cells",
            "scenarios": ["s1", { "name": "Same as now", "decisions": { "inspectors": 1 } }],
            "replications": 4,
        });
        let (status, started) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        let id = started["id"].as_str().unwrap();
        assert_eq!(
            started["scenarios"][1]["run"], started["current"]["run"],
            "a scenario that changes nothing reuses the current setup's run"
        );
        let mut done = Value::Null;
        for _ in 0..600 {
            let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
            if c["status"] == "done" || c["status"] == "failed" {
                done = c;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert_eq!(done["status"], "done", "{done}");
        assert_eq!(done["replications"], 4);
        let results = done["scenarios"][0]["results"].as_array().unwrap();
        assert_eq!(results.len(), 3);
        assert_eq!(results[1]["label"], "Lead time");
        let sentence = results[1]["sentence"].as_str().unwrap();
        assert!(sentence.starts_with("Lead time: "), "{sentence}");
        assert!(sentence.contains("between"), "{sentence}");
        // The same model with the same random numbers: identical results.
        let same = &done["scenarios"][1]["results"][0];
        assert_eq!(same["verdict"], "identical", "{same}");

        let (status, _) = call(&app, "DELETE", &format!("{url}/s1"), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = call(
            &app,
            "POST",
            "/api/v1/comparisons",
            Some(json!({ "project": "two-cells", "scenarios": ["s1"] })),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn health() {
        let (app, root) = app("health");
        let (status, body) = call(&app, "GET", "/api/v1/health", None).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ok");
        fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn serves_the_three_pages() {
        let (app, root) = app("pages");
        for (uri, marker) in [
            ("/", "<script src=\"index.js\">"),
            ("/index.js", "modeling?project="),
            ("/modeling", "<script src=\"modeling/state.js\">"),
            ("/simulation", "<script src=\"simulation.js\">"),
            ("/common.js", "const API"),
        ] {
            let response = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let body = response.into_body().collect().await.unwrap().to_bytes();
            assert!(String::from_utf8_lossy(&body).contains(marker), "{uri}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// A file of `web/` that isn't in the binary, or a script a page names
    /// that isn't there, would only show in the browser.
    #[test]
    fn every_file_of_the_pages_is_in_the_binary() {
        fn files(dir: &std::path::Path, prefix: &str, found: &mut Vec<String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let entry = entry.unwrap();
                let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
                if entry.path().is_dir() {
                    files(&entry.path(), &format!("{name}/"), found);
                } else {
                    found.push(name);
                }
            }
        }
        let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web");
        let mut on_disk = Vec::new();
        files(&web, "", &mut on_disk);
        on_disk.sort();
        let mut served: Vec<&str> = WEB.iter().map(|(name, _, _)| *name).collect();
        served.sort_unstable();
        assert_eq!(served, on_disk);

        for (page, _, body) in WEB.iter().filter(|(name, _, _)| name.ends_with(".html")) {
            let html = std::str::from_utf8(body).unwrap();
            for script in html.split("<script src=\"").skip(1) {
                let script = script.split('"').next().unwrap();
                assert!(served.contains(&script), "{page}: {script}");
            }
        }
        // Every script of the Modeling page is on it.
        let modeling = fs::read_to_string(web.join("modeling.html")).unwrap();
        for script in served.iter().filter(|name| name.starts_with("modeling/")) {
            assert!(modeling.contains(&format!("src=\"{script}\"")), "{script}");
        }
    }

    #[tokio::test]
    async fn documentation_from_the_folder_next_to_the_binary() {
        let root = std::env::temp_dir().join(format!("simulancer-docs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let site = root.join("docs");
        fs::create_dir_all(site.join("objects/servers")).unwrap();
        fs::create_dir_all(site.join("assets")).unwrap();
        fs::write(site.join("index.html"), "<h1>Home</h1>").unwrap();
        fs::write(site.join("objects/servers/index.html"), "<h1>Servers</h1>").unwrap();
        fs::write(site.join("assets/extra.css"), "body {}").unwrap();
        fs::write(root.join("secret.txt"), "not documentation").unwrap();
        let state = AppState::start(
            Projects::new(root.join("projects")),
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        );

        // With the folder: its files, from any page of the site.
        let app = router(Arc::clone(&state).with_docs(Some(site.clone())));
        let (status, headers, _) = call_bytes(&app, "GET", "/docs", vec![]).await;
        assert_eq!(
            (status, headers[header::LOCATION].to_str().unwrap()),
            (StatusCode::FOUND, "docs/")
        );
        let (status, _, body) = call_bytes(&app, "GET", "/docs/", vec![]).await;
        assert_eq!((status, &body[..]), (StatusCode::OK, &b"<h1>Home</h1>"[..]));
        let (status, headers, body) =
            call_bytes(&app, "GET", "/docs/objects/servers/", vec![]).await;
        assert_eq!(
            (status, &body[..]),
            (StatusCode::OK, &b"<h1>Servers</h1>"[..])
        );
        assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
        // A folder's address without its slash, as someone may type it.
        let (status, headers, _) = call_bytes(&app, "GET", "/docs/objects/servers", vec![]).await;
        assert_eq!(
            (status, headers[header::LOCATION].to_str().unwrap()),
            (StatusCode::FOUND, "servers/")
        );
        let (_, headers, _) = call_bytes(&app, "GET", "/docs/assets/extra.css", vec![]).await;
        assert_eq!(headers[header::CONTENT_TYPE], "text/css; charset=utf-8");
        for outside in [
            "/docs/../secret.txt",
            "/docs/%2e%2e/secret.txt",
            "/docs/missing/",
        ] {
            let (status, _, body) = call_bytes(&app, "GET", outside, vec![]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{outside}");
            assert!(!String::from_utf8_lossy(&body).contains("not documentation"));
        }
        let (_, _, body) = call_bytes(&app, "GET", "/docs/missing/page/", vec![]).await;
        assert!(String::from_utf8_lossy(&body).contains("href=\"../../\""));

        // Without it (a binary copied alone): the same page of the public site.
        let app = router(state.with_docs(None));
        let (status, headers, _) =
            call_bytes(&app, "GET", "/docs/objects/servers/?q=1", vec![]).await;
        assert_eq!(status, StatusCode::FOUND);
        assert_eq!(
            headers[header::LOCATION],
            "https://castle.dev.br/SimuLancer/docs/objects/servers/?q=1"
        );
        let (_, headers, _) = call_bytes(&app, "GET", "/docs/", vec![]).await;
        assert_eq!(headers[header::LOCATION], docs_site::PUBLIC);
        fs::remove_dir_all(root).unwrap();
    }
}

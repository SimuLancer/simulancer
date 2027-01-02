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

mod access;
pub mod accounts;
mod comparisons;
mod data_files;
mod docs_site;
mod documentation;
mod errors;
mod fit;
mod guard;
mod load;
mod login;
mod pages;
mod projects;
mod queue;
mod roles;
mod runs;
mod saving;
mod scenarios;
mod select;
#[cfg(test)]
mod tests;
mod workbooks;

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, mpsc};
use std::{fs, thread};

use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Args;
use serde_json::json;
use tower_http::compression::CompressionLayer;

use crate::projects::Projects;
use crate::projects::scenarios::Scenarios;
use crate::thread_count;

use access::{Door, Need, Viewer, need};
use accounts::Accounts;
use comparisons::{ComparisonJob, get_comparison, list_comparisons, start_comparison};
use data_files::{add_data, delete_data, list_data};
use documentation::{IMAGE_LIMIT, delete_image, get_image, list_images, put_image, rename_page};
use errors::error;
use fit::{FIT_LIMIT, fit_data};
use guard::Hosts;
use load::ProjectData;
use login::{Login, LoginMode};
use pages::{HTML, WEB, asset, docs_folder, docs_home, docs_page, page};
use projects::{
    archive_project, create_project, delete_project, get_project, list_projects, list_templates,
    restore_project, update_project,
};
use queue::{Job, Status, VERSION, restore};
use roles::{Role, Roles};
use runs::{delete_run, get_run, get_run_file, list_runs, start_run};
use saving::{check, publish, save};
use scenarios::{create_scenario, delete_scenario, list_scenarios, update_scenario};
use select::select_step;
use workbooks::comparison_workbook;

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

pub fn serve(args: &ServeArgs) -> Result<(), String> {
    crate::projects::git(std::path::Path::new("."), &["--version"])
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

    /// Sets how big a run may be.
    pub fn with_limits(self: Arc<Self>, limits: Limits) -> Arc<Self> {
        *self.limits.lock().expect("limits lock") = limits;
        self
    }

    /// Sets the names it answers to.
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

    /// Turns roles on (or off, with None).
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

//! Runs: starting, following and deleting them, and their files.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::access::Viewer;
use super::errors::{error, not_found_or_bad};
use super::load::load_with;
use super::queue::{Job, Status, enqueue};
use super::workbooks::run_workbook;
use super::{AppState, no_project};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RunRequest {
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

pub(super) async fn start_run(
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

pub(super) async fn list_runs(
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

pub(super) async fn get_run(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let jobs = state.jobs.lock().expect("jobs lock");
    match jobs.iter().find(|j| j.id == id) {
        Some(job) => Json(job.to_json()).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no run `{id}`")),
    }
}

/// Removes a run and its result folder. A queued run never starts; a running
/// one stops once the replications it's on finish, and the worker removes its
/// folder then. Comparisons using it then say the run is gone.
pub(super) async fn delete_run(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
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

pub(super) async fn get_run_file(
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

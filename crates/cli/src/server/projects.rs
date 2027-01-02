//! Projects: listing, creating, renaming, archiving and deleting them.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::projects::{self, DOCUMENTATION_FILE, IMAGES_DIR, PROJECT_FILE, markdown, page_file};
use crate::results::output::layout_json;

use super::access::{Door, Viewer};
use super::documentation::pages_json;
use super::errors::{error, not_found_or_bad};
use super::load::{LoadProblem, ProjectData, load, measures_json, read_exposed};
use super::{AppState, no_project};

#[derive(Deserialize)]
pub(super) struct ListProjectsQuery {
    #[serde(default)]
    archived: bool,
}

pub(super) async fn list_projects(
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
pub(super) struct ProjectDetails {
    name: Option<String>,
    /// Empty removes the description.
    description: Option<String>,
}

pub(super) async fn update_project(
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

pub(super) async fn archive_project(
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

pub(super) async fn restore_project(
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
pub(super) async fn delete_project(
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
pub(super) struct CreateProject {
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
pub(super) async fn list_templates() -> Response {
    let templates: Vec<Value> = crate::projects::TEMPLATES
        .iter()
        .map(|t| {
            let file = t.project_file();
            json!({ "id": t.id, "kind": t.kind, "name": file.name, "description": file.description, "tags": t.tags() })
        })
        .collect();
    Json(json!({ "templates": templates })).into_response()
}

pub(super) async fn create_project(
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
        if !crate::projects::TEMPLATES.iter().any(|t| t.id == template) {
            return error(StatusCode::NOT_FOUND, format!("no template `{template}`"));
        }
        return match crate::projects::create_from_template(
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
pub(super) struct VersionQuery {
    /// `latest`, `v3`, or absent for the engineer's working copy.
    pub(super) version: Option<String>,
}

pub(super) async fn get_project(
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

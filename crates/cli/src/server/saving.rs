//! The Modeling page's changes: checking, saving and publishing them.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::projects::{PROJECT_FILE, ProjectFile, markdown, page_file, valid_page};

use super::AppState;
use super::documentation::image_url;
use super::errors::{error, invalid, not_found_or_bad, project_problems};
use super::load::{LoadProblem, ProjectData, exposed, layout_text, load, load_with, read_exposed};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Changes {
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
pub(super) async fn check(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<Changes>,
) -> Response {
    let (ok, errors, mut project, source, warnings) =
        match load_with(&state, &id, None, &body.changes, body.layout.as_ref()) {
            Ok(loaded) => {
                // What the model alone says will go wrong when it runs.
                let warnings: Vec<String> = crate::checks::overload::check(&loaded.model.spec)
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
pub(super) async fn save(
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Publish {
    #[serde(default)]
    message: String,
}

/// Publishes the last saved version for managers. It must be a valid model.
pub(super) async fn publish(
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

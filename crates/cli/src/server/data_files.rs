//! A project's data files.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::projects::DATA_DIR;

use super::AppState;
use super::errors::{error, not_found_or_bad};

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

pub(super) async fn list_data(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    match data_json(&state, &id) {
        Ok(files) => Json(json!({ "files": files })).into_response(),
        Err(e) => not_found_or_bad(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AddData {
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
pub(super) async fn add_data(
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
pub(super) async fn delete_data(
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

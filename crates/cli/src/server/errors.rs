//! Answers that say what's wrong.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use simulancer_model::Diagnostic;

use crate::projects::PROJECT_FILE;

pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

pub(super) fn not_found_or_bad(message: String) -> Response {
    let status = if message.starts_with("no project") || message.contains("has no version") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    error(status, message)
}

/// A problem with a model: the change it comes from (if any), or the file and line.
pub(super) fn problem(change: Option<&str>, file: Option<&str>, d: &Diagnostic) -> Value {
    json!({
        "change": change,
        "file": file,
        "line": d.position.map(|p| p.line),
        "column": d.position.map(|p| p.column),
        "message": d.message.strip_prefix("with this change: ").unwrap_or(&d.message),
    })
}

pub(super) fn invalid(errors: Vec<Value>) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "ok": false, "error": "the model has errors", "errors": errors })),
    )
        .into_response()
}

/// Problems in project.yaml, in the shape of model errors.
pub(super) fn project_problems(problems: &[String]) -> Vec<Value> {
    problems
        .iter()
        .map(|message| json!({ "change": null, "file": PROJECT_FILE, "line": null, "column": null, "message": message }))
        .collect()
}

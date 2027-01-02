//! The HTTP API, driven in-process.

mod comparisons;
mod data_files;
mod documentation;
mod projects;
mod runs;
mod saving;
mod serving;

use std::fs;
use std::path::PathBuf;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use crate::projects::Projects;
use crate::projects::scenarios::Scenarios;
use crate::server::{AppState, router};

/// A server over a fresh data folder with a project from each template.
fn app(name: &str) -> (Router, PathBuf) {
    let root = std::env::temp_dir().join(format!("simulancer-serve-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    for t in crate::projects::TEMPLATES.iter() {
        crate::projects::create_from_template(&projects, t.id, t.id, None).unwrap();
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

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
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

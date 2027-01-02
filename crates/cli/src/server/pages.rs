//! The web pages, compiled into the binary, and the documentation in the folder
//! next to it.

use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use super::{AppState, docs_site};

/// `/docs` without its slash: the site's links are relative to `/docs/`.
pub(super) async fn docs_folder() -> Response {
    (StatusCode::FOUND, [(header::LOCATION, "docs/")]).into_response()
}

pub(super) async fn docs_home(
    State(state): State<Arc<AppState>>,
    uri: axum::http::Uri,
) -> Response {
    let docs = state.docs.lock().expect("docs lock").clone();
    docs_site::serve(docs.as_deref(), "", uri.query())
}

pub(super) async fn docs_page(
    State(state): State<Arc<AppState>>,
    UrlPath(path): UrlPath<String>,
    uri: axum::http::Uri,
) -> Response {
    let docs = state.docs.lock().expect("docs lock").clone();
    docs_site::serve(docs.as_deref(), &path, uri.query())
}

/// Files of `web/`: (name, media type, contents).
macro_rules! web_files {
    ($($media:ident: $($name:literal),+;)+) => {
        &[$($(($name, $media, include_bytes!(concat!("../web/", $name))),)+)+]
    };
}

pub(super) const HTML: &str = "text/html; charset=utf-8";

const CSS: &str = "text/css; charset=utf-8";

const JS: &str = "text/javascript; charset=utf-8";

const PNG: &str = "image/png";

pub(super) const WEB: &[(&str, &str, &[u8])] = web_files! {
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

pub(super) fn page(name: &'static str) -> impl Fn() -> std::future::Ready<Response> + Clone {
    move || std::future::ready(serve_web(name))
}

pub(super) fn asset(name: &'static str) -> impl Fn() -> std::future::Ready<Response> + Clone {
    page(name)
}

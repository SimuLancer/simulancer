//! A project's documentation: its pages and images.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::projects::{
    DOCUMENTATION_FILE, IMAGES_DIR, image_type, is_image, markdown, page_file, valid_page,
};

use super::AppState;
use super::errors::{error, not_found_or_bad};
use super::projects::VersionQuery;

/// The documentation's pages: the home page (`README.md`, even when there's
/// none yet), then the others by title.
pub(super) fn pages_json(state: &AppState, id: &str, version: Option<&str>) -> Value {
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
pub(super) fn image_url(id: &str, name: &str) -> String {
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

/// The largest image the documentation takes, and all of a project's images
/// together: the repository stays small (#179).
pub(super) const IMAGE_LIMIT: usize = 5 * 1024 * 1024;

const PROJECT_IMAGES_LIMIT: u64 = 50 * 1024 * 1024;

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

/// The images in the working copy, and the limits.
pub(super) async fn list_images(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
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
pub(super) async fn get_image(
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
pub(super) async fn put_image(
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
pub(super) async fn delete_image(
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
pub(super) struct RenamePage {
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
pub(super) async fn rename_page(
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

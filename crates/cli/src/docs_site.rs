//! The documentation at `/docs/`: the built site that ships next to the
//! binary, so the help works on a network without internet and matches the
//! version that runs; without it, a redirect to the public site.

use std::fs;
use std::path::{Path, PathBuf};

use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

/// The public documentation site, for a binary without its `docs` folder.
pub const PUBLIC: &str = "https://simulancer.github.io/simulancer/docs/";

/// The `docs` folder next to the executable, when it holds a built site
/// (the release archives and the Docker image ship one). The executable's
/// real path counts, so a link to it on the `PATH` still finds the folder.
pub fn beside_executable() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = fs::canonicalize(&exe).unwrap_or(exe);
    let dir = exe.parent()?.join("docs");
    dir.join("index.html").is_file().then_some(dir)
}

/// Answers `GET /docs/<path>`: a file of the local site, or a redirect to
/// the same page of the public one.
pub fn serve(root: Option<&Path>, path: &str, query: Option<&str>) -> Response {
    let Some(root) = root else {
        let mut to = format!("{PUBLIC}{path}");
        if let Some(q) = query {
            to.push('?');
            to.push_str(q);
        }
        return redirect(&to);
    };
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    // Only plain names: no `..`, no drive letters or backslashes on Windows.
    if segments
        .iter()
        .any(|s| *s == "." || *s == ".." || s.contains(['\\', ':']))
    {
        return not_found(&segments, path);
    }
    let mut file = root.to_path_buf();
    file.extend(&segments);
    if file.is_dir() {
        if !path.is_empty() && !path.ends_with('/') {
            // The site's links are relative to a folder's address with its
            // slash: `objects/servers` becomes `objects/servers/`.
            let last = segments.last().copied().unwrap_or_default();
            return redirect(&format!("{last}/"));
        }
        file.push("index.html");
    }
    match fs::read(&file) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, media_type(&file)),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => not_found(&segments, path),
    }
}

fn redirect(to: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, to.to_string())]).into_response()
}

/// A short page that links to the documentation's home, relative to where
/// it was asked for, so it works behind a proxy that adds a prefix too.
fn not_found(segments: &[&str], path: &str) -> Response {
    let folders = if path.is_empty() || path.ends_with('/') {
        segments.len()
    } else {
        segments.len().saturating_sub(1)
    };
    let home = if folders == 0 {
        "./".to_string()
    } else {
        "../".repeat(folders)
    };
    (
        StatusCode::NOT_FOUND,
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        format!(
            "<!doctype html><meta charset=utf-8><title>SimuLancer</title>\
             <p style=\"font: 16px system-ui; margin: 40px\">This page isn't in the documentation. \
             Start from <a href=\"{home}\">its home page</a>.</p>"
        ),
    )
        .into_response()
}

fn media_type(file: &Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "xml" => "application/xml",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        _ => "application/octet-stream",
    }
}

//! The pages, and who gets an answer.

use std::fs;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::projects::Projects;
use crate::projects::scenarios::Scenarios;
use crate::server::guard::Hosts;
use crate::server::pages::WEB;
use crate::server::roles::Roles;
use crate::server::{AppState, docs_site, router};

use super::{app, call, call_bytes, wait_for};

/// JSON nested past any limit, hidden in serde_json's own marker for raw
/// JSON (RUSTSEC-2026-0650), is refused: it took the whole server down.
#[tokio::test]
async fn json_nested_too_deep_is_refused() {
    let (app, root) = app("deep-json");
    let mut nested = "1".to_string();
    for _ in 0..200 {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    for uri in ["/api/v1/runs", "/api/v1/projects/two-cells/check"] {
        let request = Request::builder()
            .method("POST")
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(format!(
                r#"{{"project":"two-cells","changes":{{"a":{nested}}}}}"#
            )))
            .unwrap();
        let status = app.clone().oneshot(request).await.unwrap().status();
        assert!(status.is_client_error(), "{uri}: {status}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// A request with the headers a browser sends.
async fn from_browser(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, axum::http::HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        request = request.header(*k, *v);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&bytes).into())
}

#[tokio::test]
async fn keeps_other_websites_out() {
    let (app, root) = app("other-sites");
    let local = ("host", "localhost:8080");
    // A name pointed at the server by another site (DNS rebinding).
    let (status, _, body) = from_browser(
        &app,
        "GET",
        "/api/v1/projects",
        &[("host", "evil.example:8080")],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(body.contains("--allowed-host evil.example"), "{body}");
    let (status, _, _) = from_browser(&app, "GET", "/", &[("host", "192.168.0.60:8095")]).await;
    assert_eq!(status, StatusCode::OK);
    // A form on another site, posting without asking first.
    let archive = "/api/v1/projects/two-cells/archive";
    let (status, _, body) = from_browser(
        &app,
        "POST",
        archive,
        &[
            local,
            ("origin", "https://evil.example"),
            ("sec-fetch-site", "cross-site"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
    assert!(
        list.to_string().contains("two-cells"),
        "archived anyway: {list}"
    );
    // The server's own page, and a script.
    let (status, _, body) = from_browser(
        &app,
        "POST",
        archive,
        &[
            local,
            ("origin", "http://localhost:8080"),
            ("sec-fetch-site", "same-origin"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _, body) =
        from_browser(&app, "POST", "/api/v1/projects/two-cells/restore", &[]).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // No other site may frame the pages; the report frame is the server's own.
    let (_, headers, _) = from_browser(&app, "GET", "/modeling", &[local]).await;
    assert_eq!(headers[header::X_FRAME_OPTIONS], "SAMEORIGIN");
    assert_eq!(
        headers[header::CONTENT_SECURITY_POLICY],
        "frame-ancestors 'self'"
    );
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    // Behind a proxy that passes its public name.
    let proxied = router(
        AppState::start(
            Projects::new(root.join("projects")),
            Scenarios::new(root.join("scenarios")),
            root.join("runs"),
            1,
        )
        .with_hosts(Hosts::new(&["simulator.example.com".into()]).unwrap()),
    );
    let (status, _, body) = from_browser(
        &proxied,
        "GET",
        "/api/v1/projects",
        &[("host", "simulator.example.com")],
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// With roles on, a decider builds and compares scenarios of published
/// versions, and gets a 403 on everything that changes a model or project.
#[tokio::test]
async fn deciders_cant_change_models() {
    let root = std::env::temp_dir().join(format!("simulancer-serve-{}-roles", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    crate::projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
    let state = AppState::start(
        projects,
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        2,
    )
    .with_roles(Some(Roles {
        header: "x-forwarded-groups".parse().unwrap(),
        modelers: vec!["engineering".into()],
    }));
    let app = router(state);
    let as_who = |groups: &'static str| {
        let app = app.clone();
        move |method: &'static str, uri: String, body: Option<Value>| {
            let app = app.clone();
            async move {
                let request = Request::builder()
                    .method(method)
                    .uri(uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("x-forwarded-groups", groups)
                    .body(body.map_or(Body::empty(), |b| Body::from(b.to_string())))
                    .unwrap();
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = response.into_body().collect().await.unwrap().to_bytes();
                (
                    status,
                    serde_json::from_slice::<Value>(&bytes).unwrap_or(Value::Null),
                )
            }
        }
    };
    let decider = as_who("managers");
    let modeler = as_who("staff, engineering");

    let (_, me) = decider("GET", "/api/v1/me".into(), None).await;
    assert_eq!(me, json!({ "role": "decider", "login": false }));
    let (_, me) = modeler("GET", "/api/v1/me".into(), None).await;
    assert_eq!(me["role"], "modeler");

    // What a decider may do.
    let published = "/api/v1/projects/two-cells?version=latest";
    let (status, project) = decider("GET", published.into(), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        project["access"],
        json!({ "modeling": false, "simulation": true, "manage": false })
    );
    let (status, scenario) = decider(
        "POST",
        "/api/v1/projects/two-cells/scenarios".into(),
        Some(
            json!({ "version": "v1", "name": "Two inspectors", "decisions": { "inspectors": 2 } }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{scenario}");
    let (status, c) = decider(
        "POST",
        "/api/v1/comparisons".into(),
        Some(json!({ "project": "two-cells", "scenarios": [scenario["id"]], "replications": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{c}");
    let mut runs = vec![c["current"]["run"].as_str().unwrap().to_string()];
    for s in c["scenarios"].as_array().unwrap() {
        runs.push(s["run"].as_str().unwrap().to_string());
    }
    let (status, run) = decider(
        "POST",
        "/api/v1/runs".into(),
        Some(json!({ "project": "two-cells", "version": "v1", "replications": 2 })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED);
    runs.push(run["id"].as_str().unwrap().to_string());

    // What only modelers may do.
    for (method, uri, body) in [
        ("GET", "/modeling?project=two-cells".to_string(), None),
        ("GET", "/api/v1/projects/two-cells".to_string(), None),
        (
            "POST",
            "/api/v1/projects".to_string(),
            Some(json!({ "id": "x" })),
        ),
        (
            "PATCH",
            "/api/v1/projects/two-cells".to_string(),
            Some(json!({ "name": "Y" })),
        ),
        (
            "POST",
            "/api/v1/projects/two-cells/save".to_string(),
            Some(json!({ "message": "m" })),
        ),
        (
            "POST",
            "/api/v1/projects/two-cells/publish".to_string(),
            Some(json!({})),
        ),
        (
            "POST",
            "/api/v1/projects/two-cells/archive".to_string(),
            None,
        ),
        ("DELETE", "/api/v1/projects/two-cells".to_string(), None),
        (
            "POST",
            "/api/v1/runs".to_string(),
            Some(json!({ "project": "two-cells" })),
        ),
        (
            "POST",
            "/api/v1/runs".to_string(),
            Some(
                json!({ "project": "two-cells", "version": "v1", "changes": { "experiment.seed": 2 } }),
            ),
        ),
    ] {
        let (status, _) = decider(method, uri.clone(), body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
    }
    let (status, _) = modeler(
        "PATCH",
        "/api/v1/projects/two-cells".into(),
        Some(json!({ "name": "Two mills" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // The runs write into root until they finish.
    for run in &runs {
        wait_for(&app, run).await;
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn rejects_bad_ids_and_unknown_files() {
    let (app, root) = app("ids");
    for uri in [
        "/api/v1/projects/..%2Fetc",
        "/api/v1/projects/Two-Cells",
        "/api/v1/projects/nope",
    ] {
        let (status, _) = call(&app, "GET", uri, None).await;
        assert!(
            status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
            "{uri}: {status}"
        );
    }
    let (status, _) = call(&app, "GET", "/api/v1/runs/nope/files/report.html", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, "GET", "/api/v1/runs/nope/files/secret.txt", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn health() {
    let (app, root) = app("health");
    let (status, body) = call(&app, "GET", "/api/v1/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn serves_the_three_pages() {
    let (app, root) = app("pages");
    for (uri, marker) in [
        ("/", "<script src=\"index.js\">"),
        ("/index.js", "modeling?project="),
        ("/modeling", "<script src=\"modeling/state.js\">"),
        ("/simulation", "<script src=\"simulation.js\">"),
        ("/common.js", "const API"),
    ] {
        let response = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let body = response.into_body().collect().await.unwrap().to_bytes();
        assert!(String::from_utf8_lossy(&body).contains(marker), "{uri}");
    }
    fs::remove_dir_all(root).unwrap();
}

/// A file of `web/` that isn't in the binary, or a script a page names
/// that isn't there, would only show in the browser.
#[test]
fn every_file_of_the_pages_is_in_the_binary() {
    fn files(dir: &std::path::Path, prefix: &str, found: &mut Vec<String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
            if entry.path().is_dir() {
                files(&entry.path(), &format!("{name}/"), found);
            } else {
                found.push(name);
            }
        }
    }
    let web = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/web");
    let mut on_disk = Vec::new();
    files(&web, "", &mut on_disk);
    on_disk.sort();
    let mut served: Vec<&str> = WEB.iter().map(|(name, _, _)| *name).collect();
    served.sort_unstable();
    assert_eq!(served, on_disk);

    for (page, _, body) in WEB.iter().filter(|(name, _, _)| name.ends_with(".html")) {
        let html = std::str::from_utf8(body).unwrap();
        for script in html.split("<script src=\"").skip(1) {
            let script = script.split('"').next().unwrap();
            assert!(served.contains(&script), "{page}: {script}");
        }
    }
    // Every script of the Modeling page is on it.
    let modeling = fs::read_to_string(web.join("modeling.html")).unwrap();
    for script in served.iter().filter(|name| name.starts_with("modeling/")) {
        assert!(modeling.contains(&format!("src=\"{script}\"")), "{script}");
    }
}

#[tokio::test]
async fn documentation_from_the_folder_next_to_the_binary() {
    let root = std::env::temp_dir().join(format!("simulancer-docs-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let site = root.join("docs");
    fs::create_dir_all(site.join("objects/servers")).unwrap();
    fs::create_dir_all(site.join("assets")).unwrap();
    fs::write(site.join("index.html"), "<h1>Home</h1>").unwrap();
    fs::write(site.join("objects/servers/index.html"), "<h1>Servers</h1>").unwrap();
    fs::write(site.join("assets/extra.css"), "body {}").unwrap();
    fs::write(root.join("secret.txt"), "not documentation").unwrap();
    let state = AppState::start(
        Projects::new(root.join("projects")),
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        1,
    );

    // With the folder: its files, from any page of the site.
    let app = router(Arc::clone(&state).with_docs(Some(site.clone())));
    let (status, headers, _) = call_bytes(&app, "GET", "/docs", vec![]).await;
    assert_eq!(
        (status, headers[header::LOCATION].to_str().unwrap()),
        (StatusCode::FOUND, "docs/")
    );
    let (status, _, body) = call_bytes(&app, "GET", "/docs/", vec![]).await;
    assert_eq!((status, &body[..]), (StatusCode::OK, &b"<h1>Home</h1>"[..]));
    let (status, headers, body) = call_bytes(&app, "GET", "/docs/objects/servers/", vec![]).await;
    assert_eq!(
        (status, &body[..]),
        (StatusCode::OK, &b"<h1>Servers</h1>"[..])
    );
    assert_eq!(headers[header::CONTENT_TYPE], "text/html; charset=utf-8");
    // A folder's address without its slash, as someone may type it.
    let (status, headers, _) = call_bytes(&app, "GET", "/docs/objects/servers", vec![]).await;
    assert_eq!(
        (status, headers[header::LOCATION].to_str().unwrap()),
        (StatusCode::FOUND, "servers/")
    );
    let (_, headers, _) = call_bytes(&app, "GET", "/docs/assets/extra.css", vec![]).await;
    assert_eq!(headers[header::CONTENT_TYPE], "text/css; charset=utf-8");
    for outside in [
        "/docs/../secret.txt",
        "/docs/%2e%2e/secret.txt",
        "/docs/missing/",
    ] {
        let (status, _, body) = call_bytes(&app, "GET", outside, vec![]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{outside}");
        assert!(!String::from_utf8_lossy(&body).contains("not documentation"));
    }
    let (_, _, body) = call_bytes(&app, "GET", "/docs/missing/page/", vec![]).await;
    assert!(String::from_utf8_lossy(&body).contains("href=\"../../\""));

    // Without it (a binary copied alone): the same page of the public site.
    let app = router(state.with_docs(None));
    let (status, headers, _) = call_bytes(&app, "GET", "/docs/objects/servers/?q=1", vec![]).await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(
        headers[header::LOCATION],
        "https://castle.dev.br/SimuLancer/docs/objects/servers/?q=1"
    );
    let (_, headers, _) = call_bytes(&app, "GET", "/docs/", vec![]).await;
    assert_eq!(headers[header::LOCATION], docs_site::PUBLIC);
    fs::remove_dir_all(root).unwrap();
}

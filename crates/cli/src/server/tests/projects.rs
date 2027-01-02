//! Listing, creating, renaming, archiving and deleting projects.

use std::fs;

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::server::comparisons::COMPARISONS_DIR;

use super::{app, call, reopen, wait_for};

#[tokio::test]
async fn lists_projects_with_their_published_version() {
    let (app, root) = app("list");
    let (status, body) = call(&app, "GET", "/api/v1/projects", None).await;
    assert_eq!(status, StatusCode::OK);
    let projects = body["projects"].as_array().unwrap();
    assert_eq!(projects.len(), crate::projects::TEMPLATES.len());
    let cells = projects.iter().find(|p| p["id"] == "two-cells").unwrap();
    assert_eq!(cells["name"], "Two cells");
    assert_eq!(cells["published"]["name"], "v1");
    fs::remove_dir_all(root).unwrap();
}

/// Every template loads, with a layout, and its decisions and
/// results can be published; and projects can start from it.
#[tokio::test]
async fn templates_are_valid_and_projects_start_from_them() {
    let (app, root) = app("templates");
    let (_, body) = call(&app, "GET", "/api/v1/templates", None).await;
    let templates = body["templates"].as_array().unwrap();
    assert_eq!(templates.len(), crate::projects::TEMPLATES.len());
    let bank = templates.iter().find(|t| t["id"] == "bank-branch").unwrap();
    assert_eq!(bank["name"], "Bank branch");
    assert!(["concept", "complete"].contains(&bank["kind"].as_str().unwrap()));
    assert!(
        bank["tags"]
            .as_array()
            .unwrap()
            .contains(&json!("services"))
    );
    for template in crate::projects::TEMPLATES.iter() {
        let (_, project) = call(
            &app,
            "GET",
            &format!("/api/v1/projects/{}", template.id),
            None,
        )
        .await;
        assert_eq!(
            project["valid"], true,
            "{}: {}",
            template.id, project["errors"]
        );
        assert!(
            project["layout"].is_object(),
            "{} has a layout",
            template.id
        );
        assert_eq!(project["decision_problems"], json!([]), "{}", template.id);
        assert!(
            !project["decisions"].as_array().unwrap().is_empty(),
            "{}",
            template.id
        );
        assert!(
            !project["results"].as_array().unwrap().is_empty(),
            "{}",
            template.id
        );
    }

    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/projects",
        Some(json!({ "id": "my-bank", "name": "My bank", "template": "bank-branch" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, project) = call(&app, "GET", "/api/v1/projects/my-bank?version=latest", None).await;
    assert_eq!(
        (project["name"].as_str(), project["version"].as_str()),
        (Some("My bank"), Some("v1"))
    );
    for (body, expected) in [
        (
            json!({ "id": "x", "template": "nope" }),
            StatusCode::NOT_FOUND,
        ),
        (
            json!({ "id": "x", "template": "warehouse", "from": "two-cells" }),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({ "id": "my-bank", "template": "warehouse" }),
            StatusCode::CONFLICT,
        ),
    ] {
        let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
        assert_eq!(status, expected);
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn renames_archives_restores_and_deletes_projects() {
    let (app, root) = app("manage");
    let ids = |v: &Value| -> Vec<String> {
        v["projects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (status, body) = call(
        &app,
        "PATCH",
        "/api/v1/projects/two-cells",
        Some(json!({ "name": "Two mills", "description": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        (body["name"].as_str(), body["saved"].as_bool()),
        (Some("Two mills"), Some(true))
    );
    assert_eq!(body["description"], Value::Null);
    // A published version shows the project's current name.
    let (_, v1) = call(&app, "GET", "/api/v1/projects/two-cells?version=v1", None).await;
    assert_eq!(v1["name"], "Two mills");

    // Delete needs the archive first.
    let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/scenarios",
        Some(
            json!({ "version": "v1", "name": "More inspectors", "decisions": { "inspectors": 2 } }),
        ),
    )
    .await;
    let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
    assert!(!ids(&list).contains(&"two-cells".to_string()));
    let (_, archived) = call(&app, "GET", "/api/v1/projects?archived=true", None).await;
    assert_eq!(ids(&archived), ["two-cells"]);
    assert_eq!(archived["projects"][0]["name"], "Two mills");
    let (status, _) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/restore", None).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/restore", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, scenarios) = call(
        &app,
        "GET",
        "/api/v1/projects/two-cells/scenarios?version=v1",
        None,
    )
    .await;
    assert_eq!(
        scenarios["scenarios"].as_array().unwrap().len(),
        1,
        "scenarios survive the archive"
    );

    call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
    let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, archived) = call(&app, "GET", "/api/v1/projects?archived=true", None).await;
    assert!(ids(&archived).is_empty());
    assert!(!root.join("scenarios/two-cells.json").exists());
    let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn deleting_a_project_removes_its_runs_and_comparisons() {
    let (app, root) = app("forget");
    let compare = |project: &str| {
        json!({
            "project": project,
            "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
            "replications": 2,
        })
    };
    let mut runs = Vec::new();
    for _ in 0..2 {
        let (status, c) = call(
            &app,
            "POST",
            "/api/v1/comparisons",
            Some(compare("two-cells")),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{c}");
        for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
            runs.push(run.as_str().unwrap().to_string());
        }
    }
    // Another project's run, which has to stay.
    let other = json!({ "project": "warehouse", "replications": 2 });
    let (status, run) = call(&app, "POST", "/api/v1/runs", Some(other)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{run}");
    runs.push(run["id"].as_str().unwrap().to_string());
    for run in &runs {
        wait_for(&app, run).await;
    }
    let comparisons_dir = root.join("runs").join(COMPARISONS_DIR);
    assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 2);

    call(&app, "POST", "/api/v1/projects/two-cells/archive", None).await;
    let (status, _) = call(&app, "DELETE", "/api/v1/projects/two-cells", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
    assert_eq!(list["comparisons"], json!([]));
    let (_, left) = call(&app, "GET", "/api/v1/runs", None).await;
    let left: Vec<&str> = left["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["project"].as_str().unwrap())
        .collect();
    assert_eq!(left, ["warehouse"]);
    assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 0);
    let folders = fs::read_dir(root.join("runs"))
        .unwrap()
        .flatten()
        .filter(|e| e.file_name() != COMPARISONS_DIR)
        .count();
    assert_eq!(folders, 1, "only warehouse's run folder is left");

    // A new two-cells has nothing of the old one, also after a restart.
    let body = json!({ "id": "two-cells", "template": "two-cells" });
    let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    let app = reopen(&root);
    let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
    assert_eq!(list["comparisons"], json!([]));
    let (_, all) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(all["runs"].as_array().unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

/// Results left by a project deleted by hand (or before deleting took them
/// along) go when a project with that id is created.
#[tokio::test]
async fn a_new_project_clears_what_an_old_one_left() {
    let (app, root) = app("leftovers");
    let request = json!({
        "project": "two-cells",
        "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
        "replications": 2,
    });
    let (_, c) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
        wait_for(&app, run.as_str().unwrap()).await;
    }
    fs::remove_dir_all(root.join("projects/two-cells")).unwrap();
    let app = reopen(&root);
    let comparisons_dir = root.join("runs").join(COMPARISONS_DIR);
    assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 1);

    let body = json!({ "id": "two-cells", "template": "two-cells" });
    let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(fs::read_dir(&comparisons_dir).unwrap().count(), 0);
    let (_, runs) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(runs["runs"], json!([]));
    let app = reopen(&root);
    let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
    assert_eq!(list["comparisons"], json!([]));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn creates_projects_from_existing_ones() {
    let (app, root) = app("create");
    let body = json!({ "id": "line-2", "name": "Second line", "from": "conveyor-line" });
    let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body.clone())).await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, project) = call(&app, "GET", "/api/v1/projects/line-2", None).await;
    assert_eq!(project["name"], "Second line");
    assert_eq!(project["valid"], true);
    assert!(project["layout"].is_object());
    assert!(
        project["versions"].as_array().unwrap().is_empty(),
        "not published yet"
    );
    let (status, _) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    fs::remove_dir_all(root).unwrap();
}

/// A copy's model reads its data files: CSV files and workbooks, also
/// those only a decision's choice names.
#[tokio::test]
async fn a_copy_keeps_the_data_files() {
    let (app, root) = app("copy-data");
    for body in [
        json!({ "id": "logged", "template": "data-to-model" }),
        json!({ "id": "logged-2", "from": "logged" }),
    ] {
        let (status, body) = call(&app, "POST", "/api/v1/projects", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
    }
    let (_, copy) = call(&app, "GET", "/api/v1/projects/logged-2", None).await;
    assert_eq!(copy["valid"], true, "{}", copy["errors"]);
    assert_eq!(copy["decision_problems"], json!([]));
    for file in ["data/service-times.csv", "data/time-study.xlsx"] {
        let of = |id: &str| fs::read(root.join("projects").join(id).join(file)).unwrap();
        assert!(of("logged") == of("logged-2"), "{file} is copied as it is");
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn new_projects_start_as_a_simple_line() {
    let (app, root) = app("template");
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/projects",
        Some(json!({ "id": "line-3", "name": "Line 3" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, project) = call(&app, "GET", "/api/v1/projects/line-3", None).await;
    assert_eq!(project["valid"], true, "{project}");
    assert_eq!(project["tree"]["name"], "line-3");
    assert!(project["layout"]["objects"]["machine"].is_object());
    fs::remove_dir_all(root).unwrap();
}

//! Runs, their limits and their files.

use std::path::PathBuf;
use std::sync::Arc;
use std::{fs, thread};

use axum::http::{StatusCode, header};
use serde_json::{Value, json};

use crate::projects::Projects;
use crate::projects::scenarios::Scenarios;
use crate::server::queue::{RUN_RECORD, Status, caught, run_number};
use crate::server::workbooks::XLSX;
use crate::server::{AppState, Limits, router};

use super::{app, call, call_bytes, reopen, wait_for};

#[tokio::test]
async fn deletes_finished_runs_and_unfinished_ones_on_start() {
    let (app, root) = app("delete-runs");
    let body = json!({ "project": "two-cells", "replications": 2 });
    let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
    let id = run["id"].as_str().unwrap().to_string();
    wait_for(&app, &id).await;
    assert!(root.join("runs").join(&id).join("events.jsonl").exists());
    let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(!root.join("runs").join(&id).exists());
    let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(list["runs"], json!([]));
    let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A run that never finished (no run.json) is removed on the next start;
    // anything not named like a run is left alone.
    let runs = root.join("runs");
    fs::create_dir_all(runs.join("1791642661-3")).unwrap();
    fs::create_dir_all(runs.join("notes")).unwrap();
    fs::write(runs.join("2-2"), "a file").unwrap();
    let app = reopen(&root);
    assert!(!runs.join("1791642661-3").exists());
    assert!(runs.join("notes").exists() && runs.join("2-2").exists());
    let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(list["runs"], json!([]));
    fs::remove_dir_all(root).unwrap();
}

/// A run listed as finished has everything on disk already, so it can be
/// deleted, or the server stopped, right then. One deleted while its
/// results were being written leaves nothing behind.
#[tokio::test]
async fn a_finished_run_is_all_on_disk() {
    let root =
        std::env::temp_dir().join(format!("simulancer-serve-{}-on-disk", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    crate::projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
    let state = AppState::start(
        projects,
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        1,
    );
    let app = router(Arc::clone(&state));
    for _ in 0..20 {
        let body = json!({ "project": "two-cells", "replications": 1 });
        let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        let id = run["id"].as_str().unwrap();
        let record = root.join("runs").join(id).join(RUN_RECORD);
        // Looks without a pause, holding the list, to catch the very moment it's done.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let jobs = state.jobs.lock().unwrap();
            let job = jobs.iter().find(|j| j.id == id).unwrap();
            if job.status == Status::Done {
                assert!(record.exists(), "{id} is done without its record");
                break;
            }
            drop(jobs);
            assert!(std::time::Instant::now() < deadline, "{id} didn't finish");
            thread::yield_now();
        }
    }

    let deleted = state.jobs.lock().unwrap().pop().unwrap();
    let folder = root.join("runs").join(&deleted.id);
    assert!(folder.exists());
    state.finish(deleted, &folder);
    assert!(!folder.exists());
    fs::remove_dir_all(root).unwrap();
}

/// A bug a run hits (a panic, here in a replication's thread) fails that run
/// with a message that says so, instead of stopping the queue.
#[test]
fn a_panic_fails_the_run_not_the_queue() {
    let error = caught(|| -> Result<(), String> {
        simulancer_engine::parallel_replications(3, 2, |r| {
            assert!(r != 2, "time out of range: 1e300 s");
        });
        Ok(())
    })
    .unwrap_err();
    assert!(error.contains("an error in SimuLancer itself"), "{error}");
    assert!(error.contains("time out of range: 1e300 s"), "{error}");
    assert_eq!(caught(|| Ok(1)), Ok(1));
}

/// A drawn time longer than any run (a typo like `1e14 min`) doesn't stop the
/// run, and the queue goes on with the next one (issue #252).
#[tokio::test]
async fn a_huge_drawn_time_finishes_the_run() {
    let root = std::env::temp_dir().join(format!("simulancer-serve-{}-huge", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    crate::projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
    let state = AppState::start(
        projects,
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        1,
    );
    let app = router(state);
    for process in ["exponential(1e300 min)", "1e14 min"] {
        let changes = json!({ "servers.mill_a.process_time": process });
        let (status, run) = call(
            &app,
            "POST",
            "/api/v1/runs",
            Some(json!({ "project": "two-cells", "replications": 2, "changes": changes })),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{process}: {run}");
        let done = wait_for(&app, run["id"].as_str().unwrap()).await;
        assert_eq!(done["status"], "done", "{process}: {done}");
    }
    let _ = fs::remove_dir_all(&root);
}

/// Deleting a queued or running run cancels it: it leaves the list at once,
/// its folder goes once it stops, and the queue goes on with the next one.
/// A run bigger than the server's limits is refused before it's queued.
#[tokio::test]
async fn cancels_runs_and_limits_their_size() {
    let root = std::env::temp_dir().join(format!("simulancer-serve-{}-cancel", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    for t in ["bike-assembly", "two-cells"] {
        crate::projects::create_from_template(&projects, t, t, None).unwrap();
    }
    let state = AppState::start(
        projects,
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        1,
    )
    .with_limits(Limits {
        replications: 60,
        simulated_days: 60.0,
        ..Limits::default()
    });
    let app = router(state);

    let (status, answer) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "replications": 61 })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("asks for 61 replications; this server runs at most 60"),
        "{answer}"
    );
    let long = json!({ "project": "two-cells", "replications": 2, "changes": { "experiment.run_length": "100 d" } });
    let (status, answer) = call(&app, "POST", "/api/v1/runs", Some(long)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        answer["error"]
            .as_str()
            .unwrap()
            .contains("simulates at most 60"),
        "{answer}"
    );

    // A long run on one thread, and one queued behind it.
    let (_, running) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "bike-assembly", "replications": 60 })),
    )
    .await;
    let (_, queued) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "replications": 2 })),
    )
    .await;
    let (running, queued) = (
        running["id"].as_str().unwrap().to_string(),
        queued["id"].as_str().unwrap().to_string(),
    );
    for id in [&queued, &running] {
        let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "cancelling {id}");
        let (status, _) = call(&app, "GET", &format!("/api/v1/runs/{id}"), None).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "{id} leaves the list at once"
        );
    }
    // The queue goes on: a new run finishes, after the cancelled one stopped.
    let (_, next) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "replications": 2 })),
    )
    .await;
    assert_eq!(
        wait_for(&app, next["id"].as_str().unwrap()).await["status"],
        "done"
    );
    assert!(
        !root.join("runs").join(&running).exists(),
        "the cancelled run's folder is gone"
    );
    assert!(
        !root.join("runs").join(&queued).exists(),
        "the queued run never started"
    );
    let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(list["runs"].as_array().unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

/// A run whose parts pile up fails with a reason, a hostile formula is an
/// error, and one cancelled within its only replication stops: the
/// server goes on with the next (#373, #375).
#[tokio::test]
async fn hostile_runs_dont_hold_the_server() {
    let root =
        std::env::temp_dir().join(format!("simulancer-serve-{}-hostile", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects")).unwrap();
    let projects = Projects::new(root.join("projects"));
    crate::projects::create_from_template(&projects, "two-cells", "two-cells", None).unwrap();
    let state = AppState::start(
        projects,
        Scenarios::new(root.join("scenarios")),
        root.join("runs"),
        1,
    )
    .with_limits(Limits {
        parts: 2_000,
        ..Limits::default()
    });
    let app = router(state);
    let run = async |changes: Value| {
        let body = json!({ "project": "two-cells", "replications": 1, "changes": changes });
        let (status, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{run}");
        run["id"].as_str().unwrap().to_string()
    };

    // Every part held by the source at once.
    let id = run(json!({ "sources.arrivals.group": 100_000 })).await;
    let failed = wait_for(&app, &id).await;
    assert_eq!(failed["status"], "failed");
    let error = failed["error"].as_str().unwrap();
    assert!(error.contains("more than 2000 parts"), "{error}");

    let deep = format!(
        "if({}1{} > 0, 1 min, 2 min)",
        "(".repeat(100_000),
        ")".repeat(100_000)
    );
    let (status, check) = call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/check",
        Some(json!({ "changes": { "sources.arrivals.interarrival": deep } })),
    )
    .await;
    assert_eq!((status, &check["ok"]), (StatusCode::OK, &json!(false)));

    // Ten years in one replication: cancelling doesn't wait for its end.
    let id = run(json!({ "experiment.run_length": "3600 d" })).await;
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let (status, _) = call(&app, "DELETE", &format!("/api/v1/runs/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let started = std::time::Instant::now();
    let id = run(json!({})).await;
    assert_eq!(wait_for(&app, &id).await["status"], "done");
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    fs::remove_dir_all(root).unwrap();
}

/// Another version's runs and projects (or damaged ones) aren't thrown
/// away: the runs stay on disk, and the projects are listed with the reason.
#[tokio::test]
async fn what_this_version_cant_read_is_kept() {
    let (app, root) = app("unreadable");
    let mut ids = Vec::new();
    for _ in 0..3 {
        let body = json!({ "project": "two-cells", "replications": 1 });
        let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
        let id = run["id"].as_str().unwrap().to_string();
        wait_for(&app, &id).await;
        ids.push(id);
    }
    let runs = root.join("runs");
    let older = |file: PathBuf| {
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("/1\n"), "{text}");
        fs::write(&file, text.replacen("/1\n", "/0.1\n", 1)).unwrap();
    };
    older(runs.join(&ids[0]).join("model.yaml"));
    fs::write(runs.join(&ids[1]).join(RUN_RECORD), "{").unwrap();
    older(root.join("projects/two-cells/project.yaml"));

    let app = reopen(&root);
    for id in &ids {
        assert!(runs.join(id).join("report.html").exists(), "{id}");
    }
    let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
    let listed = list["runs"].as_array().unwrap();
    assert_eq!(listed.len(), 1, "{list}");
    assert_eq!(listed[0]["id"], json!(ids[2]));
    let (_, list) = call(&app, "GET", "/api/v1/projects", None).await;
    assert_eq!(list["unreadable"][0]["id"], "two-cells", "{list}");
    let why = list["unreadable"][0]["error"].as_str().unwrap();
    assert!(why.contains("simulancer-project/0.1"), "{why}");
    assert_eq!(list["unreadable"].as_array().unwrap().len(), 1);

    // A new run doesn't take a kept one's number.
    let body = json!({ "project": "bank-branch", "replications": 1 });
    let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
    let number = |id: &str| run_number(id).unwrap();
    assert!(number(run["id"].as_str().unwrap()) > number(&ids[2]));
    wait_for(&app, run["id"].as_str().unwrap()).await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn runs_published_versions_and_working_copies_with_changes() {
    let (app, root) = app("runs");
    let (status, run) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "version": "latest", "replications": 3 })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{run}");
    assert_eq!(run["version"], "v1");
    let run = wait_for(&app, run["id"].as_str().unwrap()).await;
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["progress"], json!({ "done": 3, "total": 3 }));
    for file in [
        "report.html",
        "summary.json",
        "replications.csv",
        "replications.parquet",
        "events.jsonl",
        "layout.json",
        "model.yaml",
    ] {
        assert!(
            run["files"].as_array().unwrap().contains(&json!(file)),
            "{run}"
        );
    }

    let changes = json!({ "project": "two-cells", "changes": { "sources.arrivals.output": { "rule": "round_robin" } }, "replications": 2 });
    let (status, run) = call(&app, "POST", "/api/v1/runs", Some(changes)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{run}");
    assert_eq!(run["label"], "Two cells working (with changes)");
    assert!(run["queued_at"].as_u64().unwrap() > 1_700_000_000, "{run}");
    let run = wait_for(&app, run["id"].as_str().unwrap()).await;
    let id = run["id"].as_str().unwrap();
    let (_, model) = call(
        &app,
        "GET",
        &format!("/api/v1/runs/{id}/files/model.yaml"),
        None,
    )
    .await;
    assert!(
        model.as_str().unwrap().contains("rule: round_robin"),
        "the run keeps the exact model it ran"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "changes": { "experiment.replications": 0 } })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"][0]["change"], "experiment.replications");
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "version": "v7" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    fs::remove_dir_all(root).unwrap();
}

/// A project's runs check the precision of the results it shows on the
/// Simulation page, not the sinks'.
/// A run's and a comparison's results as Excel workbooks (#218).
#[tokio::test]
async fn results_as_workbooks() {
    let (app, root) = app("xlsx");
    let (_, run) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "conveyor-line", "version": "latest", "replications": 3 })),
    )
    .await;
    let id = run["id"].as_str().unwrap().to_string();
    wait_for(&app, &id).await;
    let (status, headers, bytes) = call_bytes(
        &app,
        "GET",
        &format!("/api/v1/runs/{id}/files/results.xlsx"),
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], XLSX);
    assert!(
        headers[header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .contains(".xlsx")
    );
    let sheets = crate::workbook::sheets(&bytes).unwrap();
    let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Key results", "Measures", "Replications"]);
    assert!(
        sheets[0].1.starts_with(
            "Result,Unit,Mean,± (95% CI),Low,High,Replications\nParts shipped per hour,per h,"
        ),
        "{}",
        sheets[0].1
    );
    assert_eq!(sheets[2].1.lines().count(), 4, "a row per replication");

    let body = json!({ "project": "conveyor-line", "replications": 3, "scenarios": [{ "name": "Faster mill", "decisions": { "mill": "faster" } }] });
    let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(body)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{c}");
    let cid = c["id"].as_str().unwrap().to_string();
    for _ in 0..600 {
        let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{cid}"), None).await;
        if c["status"] == "done" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let (status, _, bytes) = call_bytes(
        &app,
        "GET",
        &format!("/api/v1/comparisons/{cid}/results.xlsx"),
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let sheets = crate::workbook::sheets(&bytes).unwrap();
    let names: Vec<&str> = sheets.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["Comparison", "Current setup", "Faster mill"]);
    assert!(
        sheets[0]
            .1
            .lines()
            .nth(1)
            .unwrap()
            .starts_with("Faster mill,Parts shipped per hour,per h,"),
        "{}",
        sheets[0].1
    );
    fs::remove_dir_all(root).unwrap();
}

/// A run is named after its project, and headers take only ASCII.
#[tokio::test]
async fn a_workbook_of_a_project_with_accents_downloads() {
    let (app, root) = app("xlsx-accents");
    let (status, _) = call(
        &app,
        "PATCH",
        "/api/v1/projects/conveyor-line",
        Some(json!({ "name": "Linha de produção" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, run) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "conveyor-line", "replications": 2 })),
    )
    .await;
    assert_eq!(run["label"], "Linha de produção working");
    let id = run["id"].as_str().unwrap().to_string();
    wait_for(&app, &id).await;
    let (status, headers, bytes) = call_bytes(
        &app,
        "GET",
        &format!("/api/v1/runs/{id}/files/results.xlsx"),
        Vec::new(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"Linha-de-produ__o-working.xlsx\"; \
         filename*=UTF-8''Linha-de-produ%C3%A7%C3%A3o-working.xlsx"
    );
    assert!(crate::workbook::sheets(&bytes).is_ok());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn runs_check_the_projects_results() {
    let (app, root) = app("precision");
    let (status, run) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "two-cells", "version": "latest", "replications": 4 })),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{run}");
    let id = run["id"].as_str().unwrap();
    wait_for(&app, id).await;
    let (_, summary) = call(
        &app,
        "GET",
        &format!("/api/v1/runs/{id}/files/summary.json"),
        None,
    )
    .await;
    let labels: Vec<&str> = summary["precision_check"]["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        ["Parts shipped per hour", "Lead time", "Inspection busy"]
    );
    fs::remove_dir_all(root).unwrap();
}

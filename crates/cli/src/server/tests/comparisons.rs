//! Scenarios, comparisons and finding the best.

use std::fs;

use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::server::queue::{RUN_RECORD, VERSION};

use super::{app, call, reopen, wait_for};

/// Finished runs and comparisons come back after a restart, identical, and
/// new ids don't collide with them.
#[tokio::test]
async fn runs_and_comparisons_survive_a_restart() {
    let (app, root) = app("restart");
    let request = json!({
        "project": "two-cells",
        "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
        "replications": 3,
    });
    let (status, started) = call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let id = started["id"].as_str().unwrap().to_string();
    for run in [&started["current"]["run"], &started["scenarios"][0]["run"]] {
        wait_for(&app, run.as_str().unwrap()).await;
    }
    let (_, comparison) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
    assert_eq!(comparison["status"], "done", "{comparison}");
    let (_, runs) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(runs["runs"].as_array().unwrap().len(), 2);

    let app = reopen(&root);
    let (_, after) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(after, runs);
    let (_, again) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
    assert_eq!(again, comparison);
    let (_, list) = call(&app, "GET", "/api/v1/comparisons", None).await;
    assert_eq!(list["comparisons"][0]["id"], json!(id));
    let first = &after["runs"][1];
    let (status, _) = call(
        &app,
        "GET",
        &format!(
            "/api/v1/runs/{}/files/report.html",
            first["id"].as_str().unwrap()
        ),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The same comparison reuses the kept runs; a new one gets a new id.
    let (_, reused) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    assert_ne!(reused["id"], json!(id));
    assert_eq!(reused["current"]["run"], started["current"]["run"]);
    fs::remove_dir_all(root).unwrap();
}

/// A comparison runs again what another version of SimuLancer ran, or
/// one that didn't say: releases can change results.
#[tokio::test]
async fn runs_of_another_version_are_not_reused() {
    let (app, root) = app("other-version");
    let request = json!({
        "project": "two-cells",
        "scenarios": [{ "name": "Two inspectors", "decisions": { "inspectors": 2 } }],
        "replications": 2,
    });
    let (_, first) = call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
    let runs = [&first["current"]["run"], &first["scenarios"][0]["run"]]
        .map(|r| r.as_str().unwrap().to_string());
    for (run, version) in runs.iter().zip([json!("0.0.1"), Value::Null]) {
        wait_for(&app, run).await;
        let file = root.join("runs").join(run).join(RUN_RECORD);
        let mut record: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(record["simulancer_version"], VERSION);
        if version.is_null() {
            record.as_object_mut().unwrap().remove("simulancer_version");
        } else {
            record["simulancer_version"] = version;
        }
        fs::write(&file, record.to_string()).unwrap();
    }
    let app = reopen(&root);
    let (_, list) = call(&app, "GET", "/api/v1/runs", None).await;
    assert_eq!(list["runs"].as_array().unwrap().len(), 2, "still listed");
    let (_, second) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    let again = [&second["current"]["run"], &second["scenarios"][0]["run"]]
        .map(|r| r.as_str().unwrap().to_string());
    assert!(again.iter().all(|r| !runs.contains(r)), "{second}");
    for run in &again {
        wait_for(&app, run).await;
    }
    fs::remove_dir_all(root).unwrap();
}

/// 3 replications with the data resampled 4 times run 15 in all, which
/// aren't the 15 a comparison asks for.
#[tokio::test]
async fn a_resampled_run_is_not_taken_for_a_longer_one() {
    let (app, root) = app("resampled");
    let base = "/api/v1/projects/logged";
    let body = json!({ "id": "logged", "template": "data-to-model" });
    call(&app, "POST", "/api/v1/projects", Some(body)).await;
    let body = json!({ "changes": { "experiment.input_uncertainty": { "resamples": 4 } } });
    let (status, saved) = call(&app, "POST", &format!("{base}/save"), Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    call(&app, "POST", &format!("{base}/publish"), Some(json!({}))).await;
    let body = json!({ "project": "logged", "version": "latest", "replications": 3 });
    let (_, run) = call(&app, "POST", "/api/v1/runs", Some(body)).await;
    assert_eq!(run["progress"]["total"], 15, "{run}");
    wait_for(&app, run["id"].as_str().unwrap()).await;

    let request = json!({
        "project": "logged",
        "scenarios": [{ "name": "Fitted", "decisions": { "service_time": "logged_fitted" } }],
        "replications": 15,
    });
    let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(request.clone())).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{c}");
    assert_ne!(c["current"]["run"], run["id"]);
    for run in [&c["current"]["run"], &c["scenarios"][0]["run"]] {
        wait_for(&app, run.as_str().unwrap()).await;
    }
    // The comparison's own runs are the ones to reuse.
    let (_, again) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    assert_eq!(again["current"]["run"], c["current"]["run"]);
    fs::remove_dir_all(root).unwrap();
}

/// Selecting the best (KN) runs in stages of ordinary comparisons: each
/// step says what's still in the running and how many replications next.
#[tokio::test]
async fn selects_the_best_in_stages() {
    let (app, root) = app("select");
    let scenarios: Vec<Value> = [6, 12, 24]
        .iter()
        .map(|b| json!({ "name": format!("Buffer {b}"), "decisions": { "buffer": b } }))
        .collect();
    let mut alive: Vec<String> = std::iter::once("Current setup".to_string())
        .chain((0..3).map(|i| scenarios[i]["name"].as_str().unwrap().to_string()))
        .collect();
    let (mut replications, mut difference): (Option<u64>, Option<f64>) = (None, None);
    let mut stages = 0;
    let last = loop {
        stages += 1;
        let mut request = json!({
            "project": "conveyor-line",
            "scenarios": scenarios.iter().filter(|s| alive.contains(&s["name"].as_str().unwrap().to_string())).collect::<Vec<_>>(),
        });
        if let Some(r) = replications {
            request["replications"] = json!(r);
        }
        let (status, started) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
        assert_eq!(status, StatusCode::ACCEPTED, "{started}");
        for run in std::iter::once(&started["current"]["run"]).chain(
            started["scenarios"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| &s["run"]),
        ) {
            wait_for(&app, run.as_str().unwrap()).await;
        }
        let mut step = json!({
            "comparison": started["id"], "result": "Parts shipped per hour",
            "first": 30, "alternatives": 4, "candidates": alive,
        });
        match difference {
            None => step["share"] = json!(0.01),
            Some(d) => step["difference"] = json!(d),
        }
        let (status, step) = call(&app, "POST", "/api/v1/select", Some(step)).await;
        assert_eq!(status, StatusCode::OK, "{step}");
        difference = step["difference"].as_f64();
        alive = step["survivors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap().to_string())
            .collect();
        match step["next"].as_u64() {
            Some(n) => {
                assert!(n > step["replications"].as_u64().unwrap());
                replications = Some(n);
            }
            None => break step,
        }
        assert!(stages < 10, "stages keep doubling up to the most needed");
    };
    assert!(difference.unwrap() > 0.0);
    assert!(!alive.is_empty());
    // A short buffer starves the mill: it's never the best.
    assert!(
        !alive.contains(&"Current setup".to_string()) || last["limited"] == true,
        "{last}"
    );

    // A result without a direction has no best; an unknown one is an error.
    let (_, c) = call(&app, "GET", "/api/v1/comparisons", None).await;
    let id = c["comparisons"][0]["id"].clone();
    for (result, status) in [("Nothing", StatusCode::BAD_REQUEST)] {
        let (got, _) = call(
            &app,
            "POST",
            "/api/v1/select",
            Some(json!({ "comparison": id, "result": result, "first": 30, "alternatives": 4, "share": 0.01 })),
        )
        .await;
        assert_eq!(got, status);
    }

    // A constraint on another key result (#159): what can't meet it is dropped.
    let everyone = json!(["Current setup", "Buffer 6", "Buffer 12", "Buffer 24"]);
    let with = |constraint: Value| {
        json!({ "comparison": id, "result": "Parts shipped per hour", "first": 30, "alternatives": 4,
                "share": 0.01, "candidates": everyone, "constraint": constraint })
    };
    let (status, none) = call(
        &app,
        "POST",
        "/api/v1/select",
        Some(with(json!({ "result": "Lead time", "at_most": "1 s" }))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{none}");
    assert_eq!(none["survivors"], json!([]));
    assert_eq!(none["dropped"].as_array().unwrap().len(), 4, "{none}");
    let (_, all) = call(
        &app,
        "POST",
        "/api/v1/select",
        Some(with(json!({ "result": "Lead time", "at_most": "10 d" }))),
    )
    .await;
    assert!(
        all["survivors"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["meets"] == true),
        "{all}"
    );
    assert_eq!(all["dropped"], json!([]));
    let (status, bad) = call(
        &app,
        "POST",
        "/api/v1/select",
        Some(with(json!({ "result": "Lead time", "at_most": "5" }))),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(bad["error"].as_str().unwrap().contains("a time"), "{bad}");
    fs::remove_dir_all(root).unwrap();
}

/// A comparison of two scenarios or more ranks every alternative on each
/// result with a direction.
#[tokio::test]
async fn comparisons_of_several_scenarios_are_ranked() {
    let (app, root) = app("ranking");
    let request = json!({
        "project": "two-cells",
        "scenarios": [
            { "name": "Inspectors: 2", "decisions": { "inspectors": 2 } },
            { "name": "Inspectors: 3", "decisions": { "inspectors": 3 } },
        ],
        "replications": 5,
    });
    let (status, c) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{c}");
    let id = c["id"].as_str().unwrap().to_string();
    let mut runs = vec![c["current"]["run"].as_str().unwrap().to_string()];
    for s in c["scenarios"].as_array().unwrap() {
        runs.push(s["run"].as_str().unwrap().to_string());
    }
    for run in &runs {
        wait_for(&app, run).await;
    }
    let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
    let ranking = c["ranking"].as_array().unwrap();
    assert!(!ranking.is_empty(), "{c}");
    for r in ranking {
        let names = ["the current setup", "Inspectors: 2", "Inspectors: 3"];
        assert!(names.contains(&r["best"].as_str().unwrap()), "{r}");
        assert_eq!(r["others"].as_array().unwrap().len(), 2);
        let sentence = r["sentence"].as_str().unwrap();
        assert!(sentence.starts_with(r["label"].as_str().unwrap()), "{r}");
        assert!(r["clear"].is_boolean(), "{r}");
    }
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn examples_expose_decisions_and_results() {
    let (app, root) = app("exposed");
    for id in ["two-cells", "conveyor-line", "bike-assembly"] {
        let (_, project) = call(
            &app,
            "GET",
            &format!("/api/v1/projects/{id}?version=latest"),
            None,
        )
        .await;
        assert_eq!(project["decision_problems"], json!([]), "{id}");
        assert!(project["decisions"].as_array().unwrap().len() >= 3, "{id}");
        assert!(project["results"].as_array().unwrap().len() >= 3, "{id}");
    }
    let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
    let inspectors = &project["decisions"][1];
    assert_eq!(inspectors["kind"], "number");
    assert_eq!(inspectors["current"], 1.0);
    assert_eq!(project["results"][1]["unit"], "s");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn managers_save_scenarios_and_compare_them() {
    let (app, root) = app("compare");
    let url = "/api/v1/projects/two-cells/scenarios";
    let (status, two) = call(
        &app,
        "POST",
        url,
        Some(json!({ "decisions": { "inspectors": 2 } })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{two}");
    assert_eq!(two["name"], "Inspectors: 2", "named after its changes");
    assert_eq!(two["version"], "v1", "pinned to the published version");

    for (bad, message) in [
        (json!({ "inspectors": 9 }), "between 1 and 3"),
        (json!({ "arrival_routing": "random" }), "no option"),
        (json!({ "speed": 1 }), "no decision `speed`"),
    ] {
        let (status, body) = call(&app, "POST", url, Some(json!({ "decisions": bad }))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body["errors"][0]["message"]
                .as_str()
                .unwrap()
                .contains(message),
            "{body}"
        );
    }
    let (_, renamed) = call(
        &app,
        "PUT",
        &format!("{url}/s1"),
        Some(json!({ "name": "Second inspector" })),
    )
    .await;
    assert_eq!(renamed["name"], "Second inspector");
    let (_, list) = call(&app, "GET", url, None).await;
    assert_eq!(list["scenarios"][0]["summary"], "Inspectors: 2");

    // Compare the saved scenario, and one that changes nothing.
    let request = json!({
        "project": "two-cells",
        "scenarios": ["s1", { "name": "Same as now", "decisions": { "inspectors": 1 } }],
        "replications": 4,
    });
    let (status, started) = call(&app, "POST", "/api/v1/comparisons", Some(request)).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{started}");
    let id = started["id"].as_str().unwrap();
    assert_eq!(
        started["scenarios"][1]["run"], started["current"]["run"],
        "a scenario that changes nothing reuses the current setup's run"
    );
    let mut done = Value::Null;
    for _ in 0..600 {
        let (_, c) = call(&app, "GET", &format!("/api/v1/comparisons/{id}"), None).await;
        if c["status"] == "done" || c["status"] == "failed" {
            done = c;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(done["status"], "done", "{done}");
    assert_eq!(done["replications"], 4);
    let results = done["scenarios"][0]["results"].as_array().unwrap();
    assert_eq!(results.len(), 3);
    assert_eq!(results[1]["label"], "Lead time");
    let sentence = results[1]["sentence"].as_str().unwrap();
    assert!(sentence.starts_with("Lead time: "), "{sentence}");
    assert!(sentence.contains("between"), "{sentence}");
    // The same model with the same random numbers: identical results.
    let same = &done["scenarios"][1]["results"][0];
    assert_eq!(same["verdict"], "identical", "{same}");

    let (status, _) = call(&app, "DELETE", &format!("{url}/s1"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/comparisons",
        Some(json!({ "project": "two-cells", "scenarios": ["s1"] })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    fs::remove_dir_all(root).unwrap();
}

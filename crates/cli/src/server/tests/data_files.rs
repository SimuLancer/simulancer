//! Data files, and fitting a column.

use std::fs;

use axum::http::StatusCode;
use serde_json::{Value, json};

use super::{app, call, reopen, wait_for};

#[tokio::test]
async fn fits_a_column_sent_by_the_page() {
    let (app, root) = app("fit");
    let text = "order;minutes;who\n1;2,5;a\n2;3,1;b\n3;4,0;a\n4;2,2;b\n5;3,6;a\n";
    // Several columns: the page asks which one first.
    let (status, body) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "name": "times.csv", "text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["columns"], json!(["order", "minutes", "who"]));
    assert_eq!(body["column"], Value::Null);
    assert!(body.get("candidates").is_none());

    let (status, body) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "name": "times.csv", "text": text, "column": "minutes", "unit": "min" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 5);
    assert_eq!(body["min"], "2.2 min");
    assert_eq!(
        body["empirical"],
        "empirical(2.2 min, 2.5 min, 3.1 min, 3.6 min, 4 min)"
    );
    let candidates = body["candidates"].as_array().unwrap();
    assert!(candidates.len() >= 5);
    let ks: Vec<f64> = candidates
        .iter()
        .map(|c| c["ks"].as_f64().unwrap())
        .collect();
    assert!(ks.windows(2).all(|w| w[0] <= w[1]), "best first: {ks:?}");
    // Every suggestion is a valid process time.
    let blank = include_str!("../../../../../examples/blank.yaml");
    assert!(blank.contains("triangular(40 s, 50 s, 70 s)"));
    for c in candidates {
        let yaml = blank.replace(
            "triangular(40 s, 50 s, 70 s)",
            c["expression"].as_str().unwrap(),
        );
        if let Err(e) = simulancer_model::load_str(&yaml) {
            panic!("{}: {e:?}", c["expression"]);
        }
    }

    // A column that isn't numbers, and a unit that isn't one.
    let (status, body) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "name": "times.csv", "text": text, "column": "who" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["error"].as_str().unwrap().contains("not a number"),
        "{body}"
    );
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "text": "1\n2\n", "unit": "weeks" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    fs::remove_dir_all(root).unwrap();
}

/// Data files: added on the Data tab, read by the model, kept with each
/// run (so it comes back after a restart), and not removable while used.
#[tokio::test]
async fn models_read_the_projects_data_files() {
    let (app, root) = app("data");
    let base = "/api/v1/projects/conveyor-line";
    let text = "day;minutes\n1;0,6\n1;0,9\n2;0,7\n2;1,1\n";
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/data"),
        Some(json!({ "name": "lathe.csv", "text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["files"][0]["path"], "data/lathe.csv");
    assert_eq!(body["files"][0]["rows"], 4);
    assert_eq!(body["files"][0]["columns"], json!(["day", "minutes"]));
    assert_eq!(body["saved"]["message"], "Added data/lathe.csv");
    for bad in ["../x.csv", "x.yaml", "a/b.csv"] {
        let (status, _) = call(
            &app,
            "POST",
            &format!("{base}/data"),
            Some(json!({ "name": bad, "text": text })),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }

    let change = |file: &str| {
        json!({ "changes": {
            "servers.lathe.process_time": format!("empirical(file: {file}, column: minutes, unit: min)")
        }, "message": "Lathe times from data" })
    };
    let (_, missing) = call(
        &app,
        "POST",
        &format!("{base}/check"),
        Some(change("data/none.csv")),
    )
    .await;
    assert_eq!(missing["ok"], false);
    assert!(
        missing["errors"]
            .to_string()
            .contains("no data file `data/none.csv`"),
        "{missing}"
    );
    let (status, saved) = call(
        &app,
        "POST",
        &format!("{base}/save"),
        Some(change("data/lathe.csv")),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (status, _) = call(&app, "DELETE", &format!("{base}/data/lathe.csv"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = call(&app, "POST", &format!("{base}/publish"), Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, run) = call(
        &app,
        "POST",
        "/api/v1/runs",
        Some(json!({ "project": "conveyor-line", "version": "latest", "replications": 2 })),
    )
    .await;
    let id = run["id"].as_str().unwrap().to_string();
    let run = wait_for(&app, &id).await;
    assert_eq!(run["status"], "done", "{run}");
    let kept = root.join("runs").join(&id).join("inputs/data/lathe.csv");
    assert_eq!(fs::read_to_string(kept).unwrap(), text);

    // After a restart the run is back: its model reads the kept copy.
    let app = reopen(&root);
    let (_, again) = call(&app, "GET", &format!("/api/v1/runs/{id}"), None).await;
    assert_eq!(again["status"], "done", "{again}");

    // Once the model doesn't read it, the file can go.
    let (_, _) = call(
        &app,
        "POST",
        &format!("{base}/save"),
        Some(json!({ "changes": { "servers.lathe.process_time": "1 min" }, "message": "Back" })),
    )
    .await;
    let (status, body) = call(&app, "DELETE", &format!("{base}/data/lathe.csv"), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["files"], json!([]));
    fs::remove_dir_all(root).unwrap();
}

/// Deleting a project takes its runs and comparisons along, so a new
/// project with the same id starts clean, before and after a restart.
/// An Excel workbook sent to a project becomes a CSV file per sheet, and
/// Fit from data reads a sheet of one (#217).
#[tokio::test]
async fn workbooks_as_data_files() {
    let (app, root) = app("workbooks");
    let book = include_bytes!("../../../tests/data/plant.xlsx");
    let b64 = base64_for_tests(book);
    let base = "/api/v1/projects/two-cells";
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/data"),
        Some(json!({ "name": "plant.xlsx", "base64": b64 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let paths: Vec<&str> = body["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths, ["data/plant-loads.csv", "data/plant-times.csv"]);
    assert_eq!(
        body["saved"]["message"],
        "Added data/plant-times.csv, data/plant-loads.csv (from plant.xlsx)"
    );
    // Fit: two sheets with data, so it asks which; then which column.
    let (_, asked) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "name": "plant.xlsx", "base64": b64 })),
    )
    .await;
    assert_eq!(asked["sheets"], json!(["Times", "Loads"]));
    assert_eq!(asked["sheet"], Value::Null);
    let (status, fitted) = call(
        &app,
        "POST",
        "/api/v1/fit",
        Some(json!({ "name": "plant.xlsx", "base64": b64, "sheet": "Times", "column": "minutes" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{fitted}");
    assert_eq!(fitted["count"], 40);
    assert_eq!(fitted["sheet"], "Times");
    // Not a workbook.
    let (status, body) = call(
        &app,
        "POST",
        &format!("{base}/data"),
        Some(json!({ "name": "x.xlsx", "base64": base64_for_tests(b"plain text") })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("can't read it as an Excel workbook"),
        "{body}"
    );
    fs::remove_dir_all(root).unwrap();
}

fn base64_for_tests(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                A[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

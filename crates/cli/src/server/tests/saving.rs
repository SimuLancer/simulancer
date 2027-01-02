//! Checking, saving and publishing changes.

use std::fs;

use axum::http::StatusCode;
use serde_json::{Map, Value, json};

use crate::server::load::apply_changes;

use super::{app, call, reopen};

#[tokio::test]
async fn engineer_flow_check_save_publish() {
    let (app, root) = app("flow");
    let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
    assert_eq!(project["version"], "working");
    assert_eq!(project["valid"], true);
    assert_eq!(
        project["tree"]["sources"]["arrivals"]["output"]["rule"],
        "shortest_queue"
    );
    assert_eq!(project["layout"]["format"], "simulancer-layout/1");
    assert_eq!(project["history"].as_array().unwrap().len(), 1);

    // A bad change is reported against its path; nothing is saved.
    let bad = json!({ "changes": { "conveyors.c_a.speed": "5 min" } });
    let (_, checked) = call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/check",
        Some(bad.clone()),
    )
    .await;
    assert_eq!(checked["ok"], false);
    assert_eq!(checked["errors"][0]["change"], "conveyors.c_a.speed");
    assert_eq!(checked["errors"][0]["path"], "conveyors.c_a.speed");
    assert_eq!(checked["errors"][0]["span"], Value::Null);
    assert!(
        checked["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("is a time, but a speed")
    );
    let (status, _) = call(&app, "POST", "/api/v1/projects/two-cells/save", Some(bad)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // In a change with several values, the problem says which one it's about.
    let several = json!({ "changes": { "servers.mill_b": {
        "process_time": "1 min", "sets": { "due": "now + 4" } } } });
    let uri = "/api/v1/projects/two-cells/check";
    let (_, checked) = call(&app, "POST", uri, Some(several)).await;
    assert_eq!(checked["errors"][0]["change"], "servers.mill_b");
    assert_eq!(checked["errors"][0]["path"], "servers.mill_b.sets.due");
    assert_eq!(
        checked["errors"][0]["span"],
        json!({ "start": 0, "length": 7 })
    );

    // A good change is saved as a version, then published as v2.
    let good = json!({ "changes": { "servers.mill_b.capacity": 2 }, "message": "Second spindle on mill B" });
    let (status, saved) = call(&app, "POST", "/api/v1/projects/two-cells/save", Some(good)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["saved"]["message"], "Second spindle on mill B");
    let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
    assert_eq!(project["tree"]["servers"]["mill_b"]["capacity"], 2);
    assert_eq!(
        project["tree"]["name"], "two-cells",
        "the model keeps its name"
    );
    let (status, published) = call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/publish",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{published}");
    assert_eq!(published["published"]["name"], "v2");
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/publish",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Managers see published versions; v1 is unchanged.
    let (_, v1) = call(&app, "GET", "/api/v1/projects/two-cells?version=v1", None).await;
    assert_eq!(v1["version"], "v1");
    assert!(v1["tree"]["servers"]["mill_b"].get("capacity").is_none());
    let (_, latest) = call(
        &app,
        "GET",
        "/api/v1/projects/two-cells?version=latest",
        None,
    )
    .await;
    assert_eq!(latest["version"], "v2");
    assert!(latest.get("history").is_none());
    fs::remove_dir_all(root).unwrap();
}

/// Saves at the same moment are all kept, each its own version; one that
/// fails leaves nothing behind; and a lock git left when it was stopped
/// halfway goes when the server starts.
#[tokio::test(flavor = "multi_thread", worker_threads = 6)]
async fn saves_dont_step_on_each_other() {
    let (app, root) = app("saves");
    let dir = root.join("projects/two-cells");
    let saves = [
        ("experiment.replications", json!(27)),
        ("experiment.seed", json!(99)),
        ("servers.mill_a.capacity", json!(3)),
        ("servers.mill_b.capacity", json!(4)),
        ("servers.inspect.capacity", json!(5)),
    ];
    let save = |path: &str, value: &Value| json!({ "changes": { path: value }, "message": path });
    let uri = "/api/v1/projects/two-cells/save";
    let mut tasks = Vec::new();
    for (path, value) in &saves {
        let (app, body) = (app.clone(), save(path, value));
        tasks.push(tokio::spawn(async move {
            call(&app, "POST", uri, Some(body)).await
        }));
    }
    for task in tasks {
        let (status, answer) = task.await.unwrap();
        assert_eq!(status, StatusCode::OK, "{answer}");
    }
    let model = crate::projects::git(&dir, &["show", "HEAD:model.yaml"]).unwrap();
    for line in [
        "replications: 27",
        "seed: 99",
        "capacity: 3",
        "capacity: 4",
        "capacity: 5",
    ] {
        assert!(model.contains(line), "{line} in:\n{model}");
    }
    let log = crate::projects::git(&dir, &["log", "--format=%s"]).unwrap();
    for (path, _) in &saves {
        assert_eq!(log.lines().filter(|l| l == path).count(), 1, "{log}");
    }

    let lock = dir.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    let body = save("experiment.seed", &json!(7));
    let (status, answer) = call(&app, "POST", uri, Some(body.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    let why = answer["error"].as_str().unwrap();
    assert!(why.starts_with("another program is using"), "{why}");
    assert_eq!(fs::read_to_string(dir.join("model.yaml")).unwrap(), model);

    let app = reopen(&root);
    assert!(!lock.exists());
    let (status, answer) = call(&app, "POST", uri, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_period_of_the_day_is_a_change_path() {
    let base = "format: simulancer/1\nname: line\nentities: { part: {} }\n\
        sources:\n  arrivals:\n    creates: part\n    arrivals_per_hour: { \"08:00-12:00\": 30, \"12:00-18:00\": 20 }\n\
        servers:\n  machine: { capacity: { \"08:00-18:00\": 2 }, process_time: \"exponential(2 min)\" }\n\
        queues:\n  q1: { from: arrivals, to: machine }\n  q2: { from: machine, to: done }\n\
        sinks: { done: {} }\nexperiment: { replications: 2, run_length: \"1 d\" }\n";
    let mut changes = Map::new();
    changes.insert(
        "sources.arrivals.arrivals_per_hour.08:00-12:00".into(),
        json!(45),
    );
    changes.insert("servers.machine.capacity.08:00-18:00".into(), json!(3));
    let (_, merged) = apply_changes(base, "model.yaml", &changes, &simulancer_model::NoDataFiles)
        .unwrap_or_else(|e| panic!("{e:?}"));
    let tree = simulancer_model::to_tree(&merged).unwrap();
    assert_eq!(
        tree["sources"]["arrivals"]["arrivals_per_hour"]["08:00-12:00"],
        45
    );
    assert_eq!(
        tree["sources"]["arrivals"]["arrivals_per_hour"]["12:00-18:00"],
        20
    );
    assert_eq!(tree["servers"]["machine"]["capacity"]["08:00-18:00"], 3);

    let mut bad = Map::new();
    bad.insert("servers.machine.capacity 2".into(), json!(3));
    assert!(apply_changes(base, "model.yaml", &bad, &simulancer_model::NoDataFiles).is_err());
}

/// The check warns about a server more parts reach than it can take.
#[tokio::test]
async fn the_check_warns_about_an_overloaded_server() {
    let (app, root) = app("overload");
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/projects",
        Some(json!({ "id": "line", "name": "Line" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (_, project) = call(&app, "GET", "/api/v1/projects/line", None).await;
    let mut layout = project["layout"].clone();
    layout["conveyors"].as_object_mut().unwrap().remove("c1");
    let slow = json!({ "changes": {
        "conveyors.c1": null,
        "queues.q1": { "from": "arrivals", "to": "machine" },
        "servers.machine.process_time": "exponential(72 s)",
    }, "layout": layout });
    let (_, checked) = call(&app, "POST", "/api/v1/projects/line/check", Some(slow)).await;
    assert_eq!(checked["ok"], true, "{checked}");
    let warnings = checked["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{checked}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .starts_with("`machine` can take about 50 parts/h"),
        "{warnings:?}"
    );
    let (_, as_is) = call(
        &app,
        "POST",
        "/api/v1/projects/line/check",
        Some(json!({ "changes": {} })),
    )
    .await;
    assert_eq!(as_is["warnings"], json!([]));
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn topology_edits_with_a_new_layout() {
    let (app, root) = app("topology");
    let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
    let mut layout = project["layout"].clone();
    // Remove the mill: its conveyors go, and the lathe ships directly.
    let changes = json!({
        "servers.mill": null,
        "conveyors.c3": null,
        "conveyors.c2.to": "shipping",
    });
    layout["objects"].as_object_mut().unwrap().remove("mill");
    layout["conveyors"].as_object_mut().unwrap().remove("c3");
    layout["conveyors"]["c2"]["path"] = json!([[14.5, 0, 0], [22.5, 0, 0], [22.5, 0, 0.5]]);
    let check = json!({ "changes": changes, "layout": layout });
    let (_, checked) = call(
        &app,
        "POST",
        "/api/v1/projects/conveyor-line/check",
        Some(check.clone()),
    )
    .await;
    // The mill decision now points at nothing.
    assert_eq!(checked["ok"], true, "{checked}");
    assert!(
        checked["decision_problems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p.as_str().unwrap().contains("decision `mill`")),
        "{checked}"
    );
    // Without the new layout, the saved one still fits: its mill and c3
    // are left out (#314).
    let (_, checked) = call(
        &app,
        "POST",
        "/api/v1/projects/conveyor-line/check",
        Some(json!({ "changes": changes })),
    )
    .await;
    assert_eq!(checked["ok"], true, "{checked}");

    let mut save = check;
    save["message"] = json!("No mill");
    let (status, saved) = call(
        &app,
        "POST",
        "/api/v1/projects/conveyor-line/save",
        Some(save),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
    assert!(project["tree"]["servers"].get("mill").is_none());
    assert!(project["layout"]["objects"].get("mill").is_none());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn publishing_needs_working_decisions() {
    let (app, root) = app("broken-decisions");
    // The engineer removes the inspection station's capacity line, which
    // the `inspectors` decision needs.
    let dir = root.join("projects/two-cells");
    let model = fs::read_to_string(dir.join("model.yaml")).unwrap();
    fs::write(
        dir.join("model.yaml"),
        model.replace("    capacity: 1 ", "    #capacity: 1 "),
    )
    .unwrap();
    let (_, project) = call(&app, "GET", "/api/v1/projects/two-cells", None).await;
    assert!(
        project["decision_problems"][0]
            .as_str()
            .unwrap()
            .contains("has no `servers.inspect.capacity`"),
        "{project}"
    );
    crate::projects::git(&dir, &["commit", "-qam", "Drop capacity"]).unwrap();
    let (status, body) = call(
        &app,
        "POST",
        "/api/v1/projects/two-cells/publish",
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["errors"][0]["file"], "project.yaml");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn engineers_edit_decisions_with_live_checks() {
    let (app, root) = app("edit-decisions");
    let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
    let mut decisions = project["project_file"]["decisions"].clone();
    assert!(decisions["buffer"].is_object());
    assert!(
        project["measures"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["object"] == "mill" && m["measure"] == "busy")
    );

    // A new number decision, checked before saving: c3 isn't written in m.
    decisions["exit_buffer"] = json!({ "label": "Exit buffer", "path": "conveyors.c3.speed", "min": 1, "max": 2, "unit": "m" });
    let url = "/api/v1/projects/conveyor-line/check";
    let (_, checked) = call(&app, "POST", url, Some(json!({ "decisions": decisions }))).await;
    assert_eq!(checked["ok"], true);
    assert!(
        checked["decision_problems"][0]
            .as_str()
            .unwrap()
            .contains("write it in m"),
        "{checked}"
    );
    // Fixed, with pending model changes checked together.
    decisions["exit_buffer"] = json!({ "label": "Exit buffer", "path": "conveyors.c3.length", "min": 4, "max": 12, "unit": "m" });
    let results = json!([{ "label": "Mill busy", "object": "mill", "measure": "busy" }]);
    let body = json!({ "changes": { "conveyors.c3.length": "8 m" }, "decisions": decisions, "results": results });
    let (_, checked) = call(&app, "POST", url, Some(body.clone())).await;
    assert_eq!(checked["decision_problems"], json!([]), "{checked}");
    assert_eq!(checked["decisions"][3]["current"], 8.0);
    assert_eq!(checked["results"][0]["unit"], "fraction");

    let mut save = body;
    save["message"] = json!("Exit buffer for managers");
    let (status, saved) = call(
        &app,
        "POST",
        "/api/v1/projects/conveyor-line/save",
        Some(save),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
    assert_eq!(project["decisions"].as_array().unwrap().len(), 4);
    assert_eq!(project["results"][0]["label"], "Mill busy");
    assert_eq!(project["tree"]["conveyors"]["c3"]["length"], "8 m");

    // Only decisions changed: still a version.
    let mut fewer = project["project_file"]["decisions"].clone();
    fewer.as_object_mut().unwrap().remove("mill");
    let (status, _) = call(
        &app,
        "POST",
        "/api/v1/projects/conveyor-line/save",
        Some(json!({ "decisions": fewer, "message": "No mill decision" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, project) = call(&app, "GET", "/api/v1/projects/conveyor-line", None).await;
    assert_eq!(project["decisions"].as_array().unwrap().len(), 3);
    fs::remove_dir_all(root).unwrap();
}

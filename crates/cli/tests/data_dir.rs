//! Data files read from another folder (`--data-dir`), a scenario's data
//! resampled as the model it describes, and `calibrate --output-dir`.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

const BIN: &str = env!("CARGO_BIN_EXE_simulancer");

/// A desk serving from 15 observed times in `data/service.csv`.
const DESK: &str = r#"format: simulancer/0.1
name: desk
entities: { customer: {} }
sources:
  door: { creates: customer, interarrival: "exponential(2 min)" }
servers:
  desk: { process_time: "empirical(file: data/service.csv, unit: s)" }
queues:
  line: { from: door, to: desk }
  out: { from: desk, to: exit }
sinks:
  exit: {}
experiment: { replications: 4, warmup: "2 h", run_length: "20 h", seed: 5, input_uncertainty: { resamples: 3 } }
observed:
  - { object: exit, measure: time in system, value: "4 min" }
"#;

/// A folder with the desk's data, and a model of it in a folder without them.
fn setup(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("simulancer-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let (project, elsewhere) = (root.join("project"), root.join("elsewhere"));
    fs::create_dir_all(project.join("data")).unwrap();
    fs::create_dir_all(&elsewhere).unwrap();
    let times: String = (0..15)
        .map(|i| format!("{}\n", 30.0 + 60.0 * f64::from(i) / 14.0))
        .collect();
    fs::write(
        project.join("data/service.csv"),
        format!("seconds\n{times}"),
    )
    .unwrap();
    fs::write(project.join("desk.yaml"), DESK).unwrap();
    fs::write(elsewhere.join("desk.yaml"), DESK).unwrap();
    (project, elsewhere)
}

fn simulancer(args: &[&str]) -> Output {
    Command::new(BIN).args(args).output().unwrap()
}

fn ok(args: &[&str]) -> String {
    let out = simulancer(args);
    assert!(
        out.status.success(),
        "simulancer {args:?} failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn data_files_come_from_the_data_dir() {
    let (project, elsewhere) = setup("data-dir");
    let model = elsewhere.join("desk.yaml");
    let (model, project) = (model.to_str().unwrap(), project.to_str().unwrap());

    let without = simulancer(&["validate", model]);
    assert!(!without.status.success());
    assert!(String::from_utf8_lossy(&without.stderr).contains("data/service.csv"));

    ok(&["validate", model, "--data-dir", project]);
    let out = elsewhere.join("out");
    ok(&[
        "run",
        model,
        "--data-dir",
        project,
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(out.join("summary.json").exists());
    let base = format!("{project}/desk.yaml");
    let compared = elsewhere.join("compared");
    ok(&[
        "compare",
        &base,
        model,
        "--data-dir",
        project,
        "-o",
        compared.to_str().unwrap(),
    ]);
    assert!(compared.join("comparison.json").exists());
}

/// A scenario's observed data are resampled as the model it describes.
#[test]
fn a_scenario_runs_with_input_uncertainty() {
    let (project, _) = setup("scenario-resampled");
    let scenario = project.join("quieter.yaml");
    fs::write(
        &scenario,
        "format: simulancer-scenario/0.1\nname: quieter\nbase: desk.yaml\nchanges:\n  sources.door.interarrival: \"exponential(3 min)\"\n",
    )
    .unwrap();
    let out = project.join("out");
    let printed = ok(&[
        "run",
        scenario.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    assert!(
        printed.contains("with the observed data's uncertainty"),
        "{printed}"
    );
}

#[test]
fn calibrate_writes_calibration_json() {
    let (project, elsewhere) = setup("calibration-json");
    // A number to calibrate: the time between arrivals, made constant.
    let model = elsewhere.join("desk.yaml");
    fs::write(&model, DESK.replace("\"exponential(2 min)\"", "\"2 min\"")).unwrap();
    let out = elsewhere.join("calibration");
    ok(&[
        "calibrate",
        model.to_str().unwrap(),
        "--vary",
        "sources.door.interarrival=1.5 min..3 min",
        "-r",
        "3",
        "--data-dir",
        project.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
    ]);
    let json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out.join("calibration.json")).unwrap()).unwrap();
    assert_eq!(json["format"], "simulancer-calibration/0.1");
    assert_eq!(json["parameters"][0]["path"], "sources.door.interarrival");
    assert!(json["distance"].as_f64().unwrap() <= json["distance_before"].as_f64().unwrap());
    assert!(json["changes"]["sources.door.interarrival"].is_string());
    assert_eq!(json["observed"][0]["before"]["measure"], "time in system");
}

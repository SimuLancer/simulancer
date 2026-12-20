//! Excel workbooks as data files (#217): a model reads a sheet of an `.xlsx`
//! file by `file: data/plant.xlsx#Times`, or the first sheet without `#`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_simulancer");

fn folder(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("simulancer-workbook-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("data")).unwrap();
    let book = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/plant.xlsx");
    fs::copy(book, dir.join("data/plant.xlsx")).unwrap();
    dir
}

fn model(process: &str) -> String {
    format!(
        r#"format: simulancer/0.1
name: desk
entities: {{ part: {{}} }}
sources:
  door: {{ creates: part, interarrival: "exponential(8 min)" }}
servers:
  desk: {{ process_time: "{process}" }}
queues:
  line: {{ from: door, to: desk }}
  out: {{ from: desk, to: exit }}
sinks: {{ exit: {{}} }}
experiment: {{ replications: 2, run_length: "8 h", seed: 3 }}
"#
    )
}

fn validate(dir: &Path, process: &str) -> (bool, String) {
    fs::write(dir.join("m.yaml"), model(process)).unwrap();
    let out = Command::new(BIN)
        .arg("validate")
        .arg(dir.join("m.yaml"))
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

#[test]
fn a_sheet_is_read_as_a_data_file() {
    let dir = folder("read");
    // The named sheet, and the first sheet when none is named.
    for file in ["data/plant.xlsx#Times", "data/plant.xlsx"] {
        let (ok, text) = validate(
            &dir,
            &format!("empirical(file: {file}, column: minutes, unit: min)"),
        );
        assert!(ok, "{file}: {text}");
        assert!(text.contains("empirical(40 values"), "{file}: {text}");
    }
    // Another sheet, by name.
    let (ok, text) = validate(&dir, "discrete(file: data/plant.xlsx#Loads, unit: s)");
    assert!(ok, "{text}");
    assert!(
        text.contains("10 s: 25%") || text.contains("10 s"),
        "{text}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_missing_sheet_or_a_bad_path_says_so() {
    let dir = folder("errors");
    let (ok, text) = validate(
        &dir,
        "empirical(file: data/plant.xlsx#Tiems, column: minutes, unit: min)",
    );
    assert!(!ok);
    assert!(
        text.contains("no sheet `Tiems` (it has `Times`, `Loads`)"),
        "{text}"
    );
    let (ok, text) = validate(
        &dir,
        "empirical(file: data/times.csv#Times, column: minutes, unit: min)",
    );
    assert!(!ok);
    assert!(text.contains("only a workbook (`.xlsx`) takes"), "{text}");
    fs::write(dir.join("data/fake.xlsx"), "not a workbook").unwrap();
    let (ok, text) = validate(
        &dir,
        "empirical(file: data/fake.xlsx, column: minutes, unit: min)",
    );
    assert!(!ok);
    assert!(
        text.contains("can't read it as an Excel workbook"),
        "{text}"
    );
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn fit_reads_a_workbook_sheet() {
    let dir = folder("fit");
    let fit = |file: &str| {
        let out = Command::new(BIN)
            .args(["fit", file, "--column", "minutes"])
            .current_dir(&dir)
            .output()
            .unwrap();
        (
            out.status.success(),
            format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ),
        )
    };
    for file in ["data/plant.xlsx#Times", "data/plant.xlsx"] {
        let (ok, text) = fit(file);
        assert!(ok, "{file}: {text}");
        assert!(text.contains("40 values"), "{file}: {text}");
    }
    // --json: the same fit, as numbers, for scripts.
    let out = Command::new(BIN)
        .args([
            "fit",
            "data/plant.xlsx#Times",
            "--column",
            "minutes",
            "--json",
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success());
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["format"], "simulancer-fit/0.1");
    assert_eq!(json["count"], 40);
    assert_eq!(json["unit"], "min");
    let candidates = json["candidates"].as_array().unwrap();
    assert!(candidates.len() >= 4, "{json}");
    assert_eq!(json["best"], candidates[0]["expression"]);
    assert!(candidates[0]["ks"].as_f64().unwrap() <= candidates[1]["ks"].as_f64().unwrap());
    assert!(json["mean"].as_f64().unwrap() > 0.0);
    assert!(
        json["empirical"]
            .as_str()
            .unwrap()
            .starts_with("empirical(")
    );
    assert!(json["warnings"].as_array().unwrap().is_empty(), "{json}");
    // --json and --empirical don't go together.
    let out = Command::new(BIN)
        .args([
            "fit",
            "data/plant.xlsx",
            "--column",
            "minutes",
            "--json",
            "--empirical",
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(!out.status.success());
    let (ok, text) = fit("data/plant.xlsx#Tiems");
    assert!(!ok);
    assert!(text.contains("no sheet `Tiems`"), "{text}");
    // A binary file that isn't a workbook by name says what fit reads.
    fs::copy(dir.join("data/plant.xlsx"), dir.join("data/plant.bin")).unwrap();
    let (ok, text) = fit("data/plant.bin");
    assert!(!ok);
    assert!(text.contains("isn't text"), "{text}");
    fs::remove_dir_all(dir).unwrap();
}

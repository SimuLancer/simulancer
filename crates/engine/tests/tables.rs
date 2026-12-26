//! Tables a model looks things up in (`tables:`): by part type, or by a
//! plain-number attribute, from formulas and as a time per part type.

use simulancer_engine::{NoTrace, SimTime, Spec, TraceEvent, simulate};

struct Files(&'static [(&'static str, &'static str)]);

impl simulancer_model::DataFiles for Files {
    fn read(&self, path: &str) -> Result<String, String> {
        self.0
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, text)| text.to_string())
            .ok_or_else(|| format!("no data file `{path}`"))
    }
}

const FILES: Files = Files(&[
    (
        "data/products.csv",
        "product;cut_time [min];batch;bin\nframe;2,5;10;1\nfork;1,5;20;2\ncatalog_only;9;9;9\n",
    ),
    ("data/allowance.csv", "class,hours\n1,4\n3,8\n5,24\n"),
]);

/// Frames and forks cut for their table time; each gets a priority class
/// and a due time `now + allowance.hours * 1 h` by its class.
const MODEL: &str = r#"
format: simulancer/0.1
name: tables
entities:
  frame: {}
  fork: {}
attributes:
  class: { default: 0 }
  due: { default: "0 s" }
  bin: { default: 0 }
tables:
  products: { file: data/products.csv, key: product }
  allowance: { file: data/allowance.csv, key: class, by: class }
sources:
  arrivals:
    creates: { frame: 0.5, fork: 0.5 }
    interarrival: "10 min"
    sets: { class: "uniform(0, 6)", bin: products.bin }
servers:
  cut:
    process_time: products.cut_time
    sets: { due: "now + allowance.hours * 1 h" }
queues:
  q_in: { from: arrivals, to: cut }
  q_out: { from: cut, to: done }
sinks:
  done: {}
measures:
  allowance: { record: "(due - now) / 1 h", at: done }
experiment: { replications: 1, run_length: "100 h", seed: 1 }
"#;

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_with_data(yaml, &FILES) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

#[test]
fn a_time_per_part_type_comes_from_a_column() {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(MODEL), 1, &mut trace);
    let mut started = std::collections::HashMap::new();
    let mut seen = 0;
    for (t, e) in &trace {
        match e {
            TraceEvent::Created { part, entity, .. } => {
                started.insert(*part, (*entity, None));
            }
            TraceEvent::StartedProcess { part, .. } => {
                started.get_mut(part).unwrap().1 = Some(*t);
            }
            TraceEvent::FinishedProcess { part, .. } => {
                let (entity, start) = started[part];
                let took = (*t - start.unwrap()).as_secs_f64();
                // 2,5 min for frames, 1,5 for forks (a decimal comma).
                assert_eq!(took, [150.0, 90.0][entity]);
                seen += 1;
            }
            _ => {}
        }
    }
    assert!(seen > 500);
}

/// A time below zero in the column is an error, not zero (#377), and a
/// column with something around it is a formula.
#[test]
fn a_time_per_part_type_is_zero_or_more() {
    const NEGATIVE: Files = Files(&[
        (
            "data/products.csv",
            "product;cut_time [min];batch;bin\nframe;2,5;10;1\nfork;-1,5;20;2\n",
        ),
        ("data/allowance.csv", "class,hours\n1,4\n3,8\n5,24\n"),
    ]);
    let load = |yaml: &str| {
        simulancer_model::load_with_data(yaml, &NEGATIVE)
            .map(|m| m.spec)
            .map_err(|e| e.diagnostics()[0].message.clone())
    };
    let error = load(MODEL).unwrap_err();
    assert_eq!(
        error,
        "`products.cut_time` is below zero for `fork`: a time is zero or more"
    );
    let formula = MODEL.replace(
        "process_time: products.cut_time",
        "process_time: products.cut_time + 2 min",
    );
    let r = simulate(&load(&formula).unwrap(), 1, &mut NoTrace);
    assert_eq!(r.servers[0].not_times, 0);
    let error = load(&MODEL.replace("products.cut_time", "products.cut_tme")).unwrap_err();
    assert!(error.contains("no column `cut_tme`"), "{error}");
}

#[test]
fn formulas_look_rows_up_by_type_and_by_attribute() {
    let r = simulate(&spec(MODEL), 1, &mut NoTrace);
    // The allowance by class (0 to 6): below 1 the first row, then the last
    // row at or below: 4 h for classes up to 3, 8 h to 5, 24 h above.
    let a = &r.measures[0].time;
    assert_eq!(a.min, 4.0);
    assert_eq!(a.max, 24.0);
    let mean = a.mean();
    // Classes uniform on 0-6: 4 h half the time, 8 h a third, 24 h a sixth.
    let expected = 4.0 / 2.0 + 8.0 / 3.0 + 24.0 / 6.0;
    assert!((mean - expected).abs() < 0.6, "{mean} vs {expected}");
}

#[test]
fn table_errors() {
    let errors = |yaml: &str| match simulancer_model::load_with_data(yaml, &FILES) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let with = |from: &str, to: &str| {
        assert!(MODEL.contains(from), "test bug: {from}");
        MODEL.replacen(from, to, 1)
    };
    assert!(errors(&with("key: product", "key: sku")).contains("has no column `sku`"));
    assert!(errors(&with("bin: products.bin", "bin: products.size")).contains("no column `size`"));
    assert!(
        errors(&with(
            "process_time: products.cut_time",
            "process_time: products.batch"
        ))
        .contains("holds plain numbers")
    );
    assert!(
        errors(&with(
            "process_time: products.cut_time",
            "process_time: allowance.hours"
        ))
        .contains("gives a plain number, not a time")
    );
    assert!(errors(&with("by: class", "by: due")).contains("holds a time"));
    assert!(
        errors(&with("data/allowance.csv, key", "data/missing.csv, key")).contains("no data file")
    );
    // A table by part type needs a row for every type a formula may look up.
    let more_types = with("  fork: {}\n", "  fork: {}\n  wheel: {}\n");
    assert!(errors(&more_types).contains("no row for part type wheel"));
}

#[test]
fn a_process_time_reads_a_table_by_an_attribute() {
    // Minutes by class: 4 up to class 3, 8 up to 5, 24 above.
    let yaml = MODEL.replacen(
        "process_time: products.cut_time",
        "process_time: \"allowance.hours * 1 min\"",
        1,
    );
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(&yaml), 1, &mut trace);
    let mut started = std::collections::HashMap::new();
    let mut took = std::collections::BTreeSet::new();
    for (t, e) in &trace {
        match e {
            TraceEvent::StartedProcess { part, .. } => {
                started.insert(*part, *t);
            }
            TraceEvent::FinishedProcess { part, .. } => {
                took.insert((*t - started[part]).as_secs_f64() as u64);
            }
            _ => {}
        }
    }
    assert_eq!(took.into_iter().collect::<Vec<_>>(), [240, 480, 1440]);
}

/// Rows written in the model (#314): cells over a file's, or a whole table.
mod rows {
    use super::{FILES, MODEL};
    use simulancer_engine::Spec;

    fn load(yaml: &str) -> Result<Spec, String> {
        simulancer_model::load_with_data(yaml, &FILES)
            .map(|m| m.spec)
            .map_err(|e| {
                e.diagnostics()
                    .iter()
                    .map(|d| d.message.clone())
                    .collect::<Vec<_>>()
                    .join("\n")
            })
    }

    const FILE: &str = "products: { file: data/products.csv, key: product }";

    fn with(products: &str) -> Result<Spec, String> {
        assert!(MODEL.contains(FILE));
        load(&MODEL.replace(FILE, products))
    }

    #[test]
    fn a_cell_replaces_the_files() {
        let base = with(FILE).unwrap();
        // The file's own value changes nothing; another is that of the time written out.
        let same = with(
            "products: { file: data/products.csv, key: product, rows: { frame: { cut_time: 2.5 } } }",
        );
        assert_eq!(same.unwrap(), base);
        let changed = with(
            "products: { file: data/products.csv, key: product, rows: { frame: { cut_time: 4 } } }",
        )
        .unwrap();
        let times = MODEL.replace(
            "process_time: products.cut_time",
            "process_time: { frame: \"4 min\", fork: \"1.5 min\" }",
        );
        assert_eq!(changed.servers, load(&times).unwrap().servers);
    }

    #[test]
    fn a_table_written_in_the_model_is_the_files() {
        let written = with(
            "products: { units: { cut_time: min }, rows: { frame: { cut_time: 2.5, batch: 10, bin: 1 }, fork: { cut_time: 1.5, batch: 20, bin: 2 } } }",
        );
        assert_eq!(written.unwrap(), with(FILE).unwrap());
        // By an attribute, the keys are numbers.
        let by_class = MODEL.replace(
            "allowance: { file: data/allowance.csv, key: class, by: class }",
            "allowance: { by: class, rows: { 5: { hours: 24 }, 1: { hours: 4 }, 3: { hours: 8 } } }",
        );
        assert_eq!(load(&by_class).unwrap(), load(MODEL).unwrap());
    }

    #[test]
    fn a_cell_reads_a_variable() {
        let yaml = MODEL
            .replace("sources:", "variables: { blade: 2 }\nsources:")
            .replace(
                FILE,
                "products: { file: data/products.csv, key: product, rows: { frame: { cut_time: \"6 - blade\" } } }",
            );
        let four = with(
            "products: { file: data/products.csv, key: product, rows: { frame: { cut_time: 4 } } }",
        );
        assert_eq!(load(&yaml).unwrap().servers, four.unwrap().servers);
    }

    #[test]
    fn mistakes() {
        for (products, says) in [
            ("products: {}", "needs `file` and `key`, or its `rows`"),
            (
                "products: { file: data/products.csv }",
                "needs `key`: the column that names each row's part type",
            ),
            (
                "products: { key: product, rows: { frame: { cut_time: 1 } } }",
                "`key` names the file's column",
            ),
            (
                "products: { file: data/products.csv, key: product, rows: { frme: { cut_time: 1 } } }",
                "a row for `frme`, which isn't one of the model's part types",
            ),
            (
                "products: { file: data/products.csv, key: product, rows: { frame: { cut: 1 } } }",
                "has no column `cut` (columns: product, cut_time [min], batch, bin)",
            ),
            (
                "products: { units: { cut_time: min }, rows: { frame: { cut_time: 1, bin: 1 }, fork: { cut_time: 1 } } }",
                "the row for `fork` needs a value for `bin`",
            ),
            ("products: { rows: {} }", "`rows` are empty"),
        ] {
            let e = with(products).unwrap_err();
            assert!(e.contains(says), "{products}: {e}");
        }
        let e = load(&MODEL.replace(
            "allowance: { file: data/allowance.csv, key: class, by: class }",
            "allowance: { by: class, rows: { gold: { hours: 1 } } }",
        ))
        .unwrap_err();
        assert!(e.contains("their keys are numbers, not `gold`"), "{e}");
    }
}

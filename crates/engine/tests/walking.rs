//! Resources whose units walk between the servers that need them (`walks:`).

use simulancer_engine::{NoTrace, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// One operator runs two machines 30 m apart, each with a part every 10 min
/// arriving at the same time, 60 s of work each.
fn cell(walks: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: cell
entities:
  part: {{}}
resources:
  operator: {{ capacity: 1{walks} }}
sources:
  to_a: {{ creates: part, interarrival: "10 min" }}
  to_b: {{ creates: part, interarrival: "10 min" }}
servers:
  a: {{ process_time: "60 s", needs: {{ operator: 1 }} }}
  b: {{ process_time: "60 s", needs: {{ operator: 1 }} }}
queues:
  qa: {{ from: to_a, to: a }}
  qb: {{ from: to_b, to: b }}
  oa: {{ from: a, to: done }}
  ob: {{ from: b, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "100 h", seed: 1 }}
"#
    )
}

const WALKS: &str = r#", walks: { speed: "1 m/s", home: a, distances: { a: { b: "30 m" } } }"#;

fn finished(yaml: &str) -> Vec<(f64, usize)> {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(yaml), 1, &mut trace);
    trace
        .iter()
        .filter_map(|(t, e)| match e {
            TraceEvent::FinishedProcess { server, .. } => Some((t.as_secs_f64(), *server)),
            _ => None,
        })
        .take(2)
        .collect()
}

#[test]
fn a_unit_walks_to_the_next_server_before_the_work_starts() {
    // Without walking, b starts when a lets the operator go.
    assert_eq!(finished(&cell("")), [(60.0, 0), (120.0, 1)]);
    // Walking, b waits 30 s more for the operator to get there.
    assert_eq!(finished(&cell(WALKS)), [(60.0, 0), (150.0, 1)]);
}

#[test]
fn walking_is_busy_time_and_meters() {
    let r = simulate(&spec(&cell(WALKS)), 1, &mut NoTrace);
    let op = &r.resources[0];
    // Each 10 min: 60 s at one machine, 30 s walking, 60 s at the other,
    // and the next cycle starts where it ended: 30 s walking again.
    assert!(
        (op.walking - 60.0 / 600.0).abs() < 1e-3,
        "walking {}",
        op.walking
    );
    assert!((op.busy - 180.0 / 600.0).abs() < 1e-3, "busy {}", op.busy);
    assert!(
        (op.walked - 600.0 * 60.0).abs() < 61.0,
        "walked {}",
        op.walked
    ); // 600 cycles of 60 m
    // The machine waiting for the operator to walk there is waiting for resources, not busy.
    let b = &r.servers[1];
    assert!((b.busy - 60.0 / 600.0).abs() < 1e-3, "b busy {}", b.busy);
    assert!(b.waiting_for_resources > 0.0);
}

#[test]
fn walking_errors() {
    let errors = |yaml: &str| match simulancer_model::load_str(yaml) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(
        errors(&cell(r#", walks: { speed: "1 m/s", home: a }"#))
            .contains("no distance between a and b")
    );
    assert!(
        errors(&cell(
            r#", walks: { speed: "1 m/s", home: qa, distance: "5 m" }"#
        ))
        .contains("isn't a server")
    );
    assert!(
        errors(&cell(
            r#", walks: { speed: "1 m", home: a, distance: "5 m" }"#
        ))
        .contains("a speed is expected")
    );
    // A default distance covers every pair.
    assert!(
        simulancer_model::load_str(&cell(
            r#", walks: { speed: "1 m/s", home: a, distance: "5 m" }"#
        ))
        .is_ok()
    );
}

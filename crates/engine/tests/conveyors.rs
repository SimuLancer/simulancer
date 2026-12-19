//! Accumulating and non-accumulating conveyors, on a deterministic line where
//! the answer can be worked out by hand.
//!
//! A part every 3 s gets on a 10 m belt moving at 1 m/s (spacing 1 m), at
//! whose end a server takes 100 s per part. Part 0 gets on at 0 s and reaches
//! the end at 10 s, straight into the server. Part 1 (on at 3 s) reaches the
//! end at 13 s and has to wait for the server until 110 s.
//! - Accumulating: the parts behind it keep moving and queue up behind it;
//!   part 2 waits 1 m from the end and gets there at 111 s.
//! - Non-accumulating: the whole belt stops at 13 s with its gaps of 3 m, so
//!   part 2 is 3 m from the end and only gets there at 113 s.

use simulancer_engine::{SimTime, Spec, TraceEvent, simulate};

fn spec(kind: &str) -> Spec {
    let yaml = format!(
        r#"
format: simulancer/0.1
name: belt
entities:
  part: {{}}
sources:
  arrivals: {{ creates: part, interarrival: "3 s" }}
servers:
  slow: {{ process_time: "100 s" }}
conveyors:
  belt: {{ from: arrivals, to: slow, length: "10 m", speed: "1 m/s", spacing: "1 m", type: {kind} }}
queues:
  out: {{ from: slow, to: done }}
sinks:
  done: {{}}
experiment:
  replications: 1
  run_length: "1 h"
  seed: 1
"#
    );
    match simulancer_model::load_str(&yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", &yaml)),
    }
}

/// When each part started at the server, in seconds.
fn starts(spec: &Spec) -> Vec<f64> {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(spec, 1, &mut trace);
    trace
        .iter()
        .filter(|(_, e)| matches!(e, TraceEvent::StartedProcess { .. }))
        .map(|(t, _)| t.as_secs_f64())
        .collect()
}

/// When a part reached the end of the belt (conveyor 0), in seconds.
fn reached(spec: &Spec) -> Vec<f64> {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(spec, 1, &mut trace);
    trace
        .iter()
        .filter(|(_, e)| matches!(e, TraceEvent::ReachedEnd { conveyor: 0, .. }))
        .map(|(t, _)| t.as_secs_f64())
        .collect()
}

#[test]
fn an_accumulating_belt_queues_parts_at_its_end() {
    let s = starts(&spec("accumulating"));
    assert_eq!(&s[..4], &[10.0, 110.0, 210.0, 310.0]);
    assert_eq!(&reached(&spec("accumulating"))[..3], &[10.0, 13.0, 111.0]);
    let r = simulancer_engine::simulate(&spec("accumulating"), 1, &mut simulancer_engine::NoTrace);
    assert_eq!(r.conveyors[0].max_parts, 10);
}

#[test]
fn a_non_accumulating_belt_stops_with_its_gaps() {
    // The server is the bottleneck either way, so parts start at the same
    // times; what differs is where they wait.
    let s = starts(&spec("non_accumulating"));
    assert_eq!(&s[..3], &[10.0, 110.0, 210.0]);
    // Part 1 stops the belt at 13 s with part 2 at 7 m; at 110 s part 1
    // goes in and the belt moves on: part 2 reaches the end 3 s later.
    assert_eq!(
        &reached(&spec("non_accumulating"))[..3],
        &[10.0, 13.0, 113.0]
    );
}

/// A path with only a travel time (#322): a part every 3 s takes 60 s to
/// reach a server that takes 100 s, so parts pile up at its end with no
/// limit and no spacing.
mod travel_time {
    use simulancer_engine::{SimTime, TraceEvent, simulate};

    fn yaml(path: &str) -> String {
        format!(
            r#"
format: simulancer/0.1
name: path
entities:
  part: {{}}
sources:
  arrivals: {{ creates: part, interarrival: "3 s" }}
servers:
  slow: {{ process_time: "100 s" }}
conveyors:
  walk: {{ from: arrivals, to: slow, {path} }}
queues:
  out: {{ from: slow, to: done }}
sinks:
  done: {{}}
experiment:
  replications: 1
  run_length: "1 h"
  seed: 1
"#
        )
    }

    fn load(path: &str) -> Result<simulancer_engine::Spec, String> {
        simulancer_model::load_str(&yaml(path))
            .map(|m| m.spec)
            .map_err(|e| e.diagnostics()[0].message.clone())
    }

    #[test]
    fn parts_take_the_travel_time_with_no_limit() {
        let spec = load(r#"travel_time: "1 min""#).unwrap();
        assert_eq!(spec.conveyors[0].capacity, u32::MAX);
        let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
        let result = simulate(&spec, 1, &mut trace);
        // Every part made gets on: the source is never blocked.
        assert_eq!(result.sources[0].created, 1200);
        assert_eq!(result.sources[0].lost, 0);
        // The first part starts at the server at 60 s; the second, on at 3 s,
        // reaches the end at 63 s and waits there for the server until 160 s.
        let starts: Vec<f64> = trace
            .iter()
            .filter(|(_, e)| matches!(e, TraceEvent::StartedProcess { .. }))
            .map(|(t, _)| t.as_secs_f64())
            .take(2)
            .collect();
        assert_eq!(starts, [60.0, 160.0]);
        // About 1,200 parts arrive, 36 are done: the path holds the rest.
        let parts = result.conveyors[0].mean_parts;
        assert!(parts > 500.0, "{parts}");
    }

    #[test]
    fn a_path_has_no_belt_keys() {
        let error = load(r#"travel_time: "1 min", length: "10 m""#).unwrap_err();
        assert!(
            error.contains("has a `travel_time`, so it has no `length`"),
            "{error}"
        );
        let error = load(r#"length: "10 m", speed: "1 m/s""#).unwrap_err();
        assert!(error.contains("missing: `spacing`"), "{error}");
        let error = load(r#"travel_time: "1 min", type: non_accumulating"#).unwrap_err();
        assert!(error.contains("can't be `non_accumulating`"), "{error}");
        let error = load(r#"travel_time: "0 s""#).unwrap_err();
        assert!(error.contains("travel_time"), "{error}");
    }
}

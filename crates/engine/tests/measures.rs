//! The model's own measures (`measures:`): the time between two points,
//! counts and levels, checked against the built-in results they must agree
//! with, and measuring must not change anything else.

use simulancer_engine::{NoTrace, ReplicationResult, Spec, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

fn run(yaml: &str) -> ReplicationResult {
    simulate(&spec(yaml), 1, &mut NoTrace)
}

/// Frames and forks welded, checked, and 15% fixed and welded again.
const CELL: &str = r#"
format: simulancer/0.1
name: cell
entities:
  frame: {}
  fork: {}
attributes:
  rework: { default: 0 }
sources:
  arrivals: { creates: { frame: 0.7, fork: 0.3 }, interarrival: "exponential(2 min)" }
servers:
  weld:
    process_time: "triangular(40 s, 60 s, 90 s)"
    input: { rule: priority, order: [back, line] }
  check:
    process_time: "30 s"
    output: { rule: probability, weights: { ok: 0.85, bad: 0.15 } }
  fix:
    process_time: "exponential(2 min)"
    sets: { rework: "rework + 1" }
queues:
  line: { from: arrivals, to: weld }
  to_check: { from: weld, to: check }
  ok: { from: check, to: shipping }
  bad: { from: check, to: fix }
  back: { from: fix, to: weld }
sinks:
  shipping: {}
experiment:
  replications: 1
  warmup: "8 h"
  run_length: "200 h"
  seed: 3
"#;

const MEASURES: &str = r#"
measures:
  door_to_door: { from: arrivals, to: shipping }
  frames: { from: arrivals, to: shipping, of: frame }
  reworked_lead: { from: arrivals, to: shipping, when: "rework >= 1" }
  welding: { from: weld, to: weld }
  fixes: { count: fix }
  reworked_shipped: { count: shipping, when: "rework >= 1" }
  shipped: { count: shipping }
  waiting: { level: line }
  cell: { level: [to_check, check, bad, fix, back] }
"#;

fn with_measures() -> ReplicationResult {
    run(&format!("{CELL}{MEASURES}"))
}

#[test]
fn measuring_changes_nothing_else() {
    let mut measured = with_measures();
    assert_eq!(measured.measures.len(), 9);
    measured.measures.clear();
    assert_eq!(measured, run(CELL));
}

#[test]
fn time_from_the_source_to_the_sink_is_the_time_in_system() {
    let r = with_measures();
    let sink = &r.sinks[0];
    assert!(sink.exited > 5000, "{} shipped", sink.exited);
    assert_eq!(r.measures[0].time, sink.time_in_system);
    assert_eq!(r.measures[0].count, sink.exited);
    // Only frames, as the sink's results by type have them.
    assert_eq!(r.measures[1].time, sink.by_type[0].time_in_system);
    // Counted where they leave: as many as shipped, and as the fixer processed.
    assert_eq!(r.measures[6].count, sink.exited);
    assert_eq!(r.measures[4].count, r.servers[2].processed);
}

#[test]
fn conditions_pick_the_parts_and_the_clock_runs_through_loops() {
    let r = with_measures();
    let (all, reworked) = (&r.measures[0], &r.measures[2]);
    // About 15% fixed at least once (some twice), and they took longer.
    let share = reworked.count as f64 / all.count as f64;
    assert!((0.12..0.19).contains(&share), "share reworked {share}");
    assert_eq!(reworked.count, r.measures[5].count);
    assert!(
        reworked.time.mean() > all.time.mean() + 120.0,
        "reworked {} s, all {} s",
        reworked.time.mean(),
        all.time.mean()
    );
    // From entering the welder to leaving it, each visit apart: only the
    // weld itself, since nothing blocks it.
    let welding = &r.measures[3].time;
    assert!(welding.min >= 40.0 - 1e-6 && welding.max <= 90.0 + 1e-6);
    assert!(welding.count > r.sinks[0].exited, "rework welds again");
}

#[test]
fn a_level_adds_up_its_objects() {
    let r = with_measures();
    // One queue: its own mean.
    let line = 0;
    assert_eq!(r.measures[7].mean_parts, r.conveyors[line].mean_parts);
    // Several: the queues' means, plus what the servers hold (one slot
    // each, never off shift or failed: busy or blocked).
    let queues: f64 = [1, 3, 4].iter().map(|&q| r.conveyors[q].mean_parts).sum();
    let servers: f64 = [1, 2]
        .iter()
        .map(|&s| r.servers[s].busy + r.servers[s].blocked)
        .sum();
    let cell = r.measures[8].mean_parts;
    assert!(cell > 0.3, "cell holds {cell}");
    assert!(
        (cell - (queues + servers)).abs() < 1e-9,
        "{cell} vs {queues} + {servers}"
    );
}

#[test]
fn a_server_holds_its_parts_for_their_process_time() {
    // A part every 2 minutes, 1 minute each: half the time it holds one.
    let r = run(r#"
format: simulancer/0.1
name: steady
entities:
  part: {}
sources:
  arrivals: { creates: part, interarrival: "2 min" }
servers:
  press: { process_time: "1 min" }
queues:
  q_in: { from: arrivals, to: press }
  q_out: { from: press, to: done }
sinks:
  done: {}
experiment:
  replications: 1
  run_length: "10 h"
  seed: 1
measures:
  in_press: { level: press }
  in_and_out: { from: q_in, to: press }
"#);
    assert!((r.measures[0].mean_parts - 0.5).abs() < 1e-9);
    let t = &r.measures[1].time;
    assert_eq!((t.min, t.max), (60.0, 60.0));
}

#[test]
fn split_parts_keep_the_clock_and_each_counts() {
    let r = run(r#"
format: simulancer/0.1
name: split
entities:
  pallet: {}
  box: {}
sources:
  dock: { creates: pallet, interarrival: "10 min" }
servers:
  unpack: { process_time: "2 min", splits_into: { box: 4 } }
queues:
  q_in: { from: dock, to: unpack }
  q_out: { from: unpack, to: shelf }
sinks:
  shelf: {}
experiment:
  replications: 1
  run_length: "10 h"
  seed: 1
measures:
  dock_to_shelf: { from: dock, to: shelf, of: box }
"#);
    let m = &r.measures[0];
    assert_eq!(m.count, r.sinks[0].exited);
    assert_eq!(m.count % 4, 0);
    // Every box left within the pallet's 2 minutes of unpacking: no waits.
    assert!(
        m.time.min >= 120.0 - 1e-6 && m.time.max <= 120.0 + 1e-6,
        "{:?}",
        m.time
    );
}

#[test]
fn a_record_keeps_a_formula_for_each_part() {
    // Each part's rework count at shipping, only for frames, and the time
    // it was made recorded as `now` when it leaves the source.
    let yaml = format!(
        "{CELL}measures:\n  reworks: {{ record: rework, at: shipping, of: frame }}\n  made: {{ record: now, at: arrivals }}\n  frames_shipped: {{ count: shipping, of: frame }}\n  reworked_frames: {{ count: shipping, of: frame, when: \"rework >= 1\" }}\n"
    );
    let r = run(&yaml);
    let reworks = &r.measures[0];
    assert_eq!(
        reworks.count, r.measures[2].count,
        "one value per frame shipped"
    );
    assert_eq!(reworks.time.min, 0.0);
    assert!(reworks.time.max >= 2.0, "some frame fixed twice");
    // The mean is at least the share reworked (some count twice).
    let share = r.measures[3].count as f64 / r.measures[2].count as f64;
    assert!(
        reworks.time.mean() >= share && reworks.time.mean() < share * 1.3,
        "{} vs {share}",
        reworks.time.mean()
    );
    // `now` at the source: the times parts were made, after the warm-up.
    let made = &r.measures[1].time;
    assert!(made.min >= 8.0 * 3600.0 && made.max <= 208.0 * 3600.0);
    assert!(
        (made.mean() - 108.0 * 3600.0).abs() < 2.0 * 3600.0,
        "{}",
        made.mean()
    );
}

#[test]
fn record_errors() {
    let errors = |measures: &str| match simulancer_model::load_str(&format!(
        "{CELL}measures:\n{measures}"
    )) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(errors("  a: { record: \"rework >= 1\", at: shipping }\n").contains("is a condition"));
    assert!(
        errors("  a: { record: \"rework + uniform(1, 2)\", at: shipping }\n")
            .contains("can't draw at random")
    );
    assert!(errors("  a: { record: rework }\n").contains("needs `at`"));
    assert!(errors("  a: { at: shipping }\n").contains("has `at` but no `record`"));
    assert!(
        errors("  a: { record: rework, at: shipping, count: shipping }\n").contains("mixes kinds")
    );
    assert!(errors("  a: { record: rework, at: nowhere }\n").contains("there's no `nowhere`"));
}

#[test]
fn track_errors() {
    let errors = |measures: &str| match simulancer_model::load_str(&format!(
        "{CELL}measures:\n{measures}"
    )) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(errors("  a: { track: rework }\n").contains("not a part's attributes"));
    assert!(errors("  a: { track: \"now / 2\" }\n").contains("can't read `now`"));
    assert!(errors("  a: { track: \"uniform(1, 2)\" }\n").contains("can't draw at random"));
    assert!(errors("  a: { track: \"1\", at: shipping }\n").contains("takes no `at`"));
    assert!(errors("  a: { track: shipping }\n").contains("isn't an attribute"));
    assert!(
        errors("  a: { track: \"nowhere.parts\" }\n")
            .contains("no server, connection or resource is called `nowhere`")
    );
    assert!(errors("  a: { track: \"wedl.parts\" }\n").contains("did you mean `weld`?"));
    assert!(errors("  a: { track: \"weld.speed\" }\n").contains("server `weld` has no `speed`"));
    // Every formula reads the objects' state, not only `track`.
    assert!(
        simulancer_model::load_str(&format!(
            "{CELL}measures:\n  a: {{ record: \"weld.parts\", at: shipping }}\n"
        ))
        .is_ok()
    );
}

#[test]
fn a_list_of_ends_and_of_objects_counted() {
    let r = run(&format!(
        "{CELL}{}",
        r#"
measures:
  door_to_door: { from: arrivals, to: [shipping] }
  checked: { from: arrivals, to: [ok, bad] }
  through: { count: [shipping, fix] }
"#
    ));
    let sink = &r.sinks[0];
    // A list of one is the same as one name.
    assert_eq!(r.measures[0].time, sink.time_in_system);
    // The clock stops at the first of the ends a part leaves: after its first
    // check, so before any rework (`ok` leads straight to shipping, so only
    // reworked parts finish sooner).
    let checked = &r.measures[1];
    assert!(checked.time.mean() < r.measures[0].time.mean());
    assert!(checked.time.max <= r.measures[0].time.max);
    let shipped = sink.exited as f64;
    assert!(
        (checked.count as f64 / shipped - 1.0).abs() < 0.01,
        "{} checked",
        checked.count
    );
    // Every part leaving any of them.
    assert_eq!(r.measures[2].count, sink.exited + r.servers[2].processed);
    let error = match simulancer_model::load_str(&format!(
        "{CELL}\nmeasures:\n  twice: {{ count: [fix, fix] }}\n"
    )) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.diagnostics()[0].message.clone(),
    };
    assert!(error.contains("`fix` is listed twice"), "{error}");
}

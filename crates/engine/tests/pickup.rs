//! Parts that pick up others and drop them off elsewhere (`picks_up`,
//! `drops_off`, #223): a shuttle and its riders.

use simulancer_engine::{NoTrace, ReplicationResult, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

fn run(yaml: &str) -> ReplicationResult {
    simulate(&spec(yaml), 1, &mut NoTrace)
}

fn conserved(r: &ReplicationResult) {
    let t = &r.totals;
    assert_eq!(
        t.created + t.assembled + t.split,
        t.exited + t.lost + t.consumed + t.in_system,
        "{t:?}"
    );
}

/// One shuttle going round two stops: it picks riders up at the first
/// (1 minute) and drops them off at the second (10 minutes' drive and stop).
fn shuttle(up_to: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: shuttle
entities: {{ shuttle: {{}}, rider: {{}} }}
sources:
  riders: {{ creates: rider, interarrival: "2 min" }}
servers:
  stop_a: {{ process_time: "1 min", picks_up: {{ from: waiting{up_to} }} }}
  stop_b: {{ process_time: "10 min", drops_off: off }}
queues:
  waiting: {{ from: riders, to: stop_a }}
  to_b: {{ from: stop_a, to: stop_b }}
  to_a: {{ from: stop_b, to: stop_a, starts_with: {{ shuttle: 1 }} }}
  off: {{ from: stop_b, to: gone }}
sinks:
  gone: {{}}
experiment: {{ replications: 1, run_length: "110 h", seed: 1 }}
"#
    )
}

#[test]
fn riders_wait_for_the_shuttle_and_ride_to_the_other_stop() {
    let r = run(&shuttle(""));
    conserved(&r);
    // A ride every 11 minutes, room for everyone: they all get there.
    let created = r.sources[0].created;
    assert_eq!(created, 110 * 30);
    let gone = &r.sinks[0];
    assert!(created - gone.exited <= 12, "{} of {created}", gone.exited);
    // Their time: half a round on average waiting, then the ride (11 min).
    let mean = gone.time_in_system.mean() / 60.0;
    assert!((15.0..18.0).contains(&mean), "{mean} min");
    assert!(gone.time_in_system.max <= 22.0 * 60.0 + 1e-6);
    assert!(gone.time_in_system.min >= 11.0 * 60.0 - 1e-6);
    // The shuttle never leaves; riders on board count as in the system.
    assert!(r.totals.in_system >= 1);
}

#[test]
fn a_full_shuttle_leaves_the_rest_waiting() {
    // Two seats, 5.5 riders a round: about two a round get there.
    let r = run(&shuttle(", up_to: 2"));
    conserved(&r);
    let rounds = 110 * 60 / 11;
    let gone = r.sinks[0].exited;
    assert!(
        (2 * rounds - 6..=2 * rounds).contains(&gone),
        "{gone} riders in {rounds} rounds"
    );
}

#[test]
fn the_log_says_who_carried_whom() {
    let s = spec(&shuttle(""));
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&s, 1, &mut trace);
    let off = s.conveyors.iter().position(|c| c.name == "off").unwrap();
    let mut on_board = std::collections::HashMap::new();
    let (mut picked, mut dropped) = (0, 0);
    for (_, e) in &trace {
        match *e {
            TraceEvent::PickedUp { part, by, .. } => {
                assert!(on_board.insert(part, by).is_none());
                picked += 1;
            }
            TraceEvent::DroppedOff { part, by, conveyor } => {
                assert_eq!(on_board.remove(&part), Some(by), "dropped by who took it");
                assert_eq!(conveyor, Some(off));
                dropped += 1;
            }
            _ => {}
        }
    }
    assert!(
        picked > 3000 && picked - dropped <= 11,
        "{picked} {dropped}"
    );
    // Always the same shuttle.
    assert_eq!(
        on_board
            .values()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        on_board.len().min(1)
    );
}

/// Buses (every 10 minutes) pick riders up and leave the model themselves.
fn buses(after: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: buses
entities: {{ bus: {{}}, rider: {{}} }}
sources:
  riders: {{ creates: rider, interarrival: "2 min" }}
  depot: {{ creates: bus, interarrival: "10 min" }}
servers:
  stop: {{ process_time: "1 min", picks_up: {{ from: waiting }}, input: {{ rule: first_come }} }}
{after}
sinks:
  gone: {{}}
experiment: {{ replications: 1, run_length: "100 h", seed: 2 }}
"#
    )
}

#[test]
fn riders_still_on_board_leave_with_their_bus() {
    let r = run(&buses(
        "queues:\n  waiting: { from: riders, to: stop }\n  in: { from: depot, to: stop }\n  out: { from: stop, to: gone }",
    ));
    conserved(&r);
    // 600 buses and about 3,000 riders, every one carried out.
    let riders = r.sources[0].created;
    let exited = r.sinks[0].exited;
    assert!(exited + 10 >= riders + 600, "{exited} of {riders} + 600");
    assert_eq!(r.totals.lost, 0);
}

#[test]
fn riders_are_lost_with_a_bus_that_gives_up() {
    // A one-hour inspection buses won't wait a minute for: most give up,
    // and their riders are lost with them.
    let r = run(&buses(
        "  inspection: { process_time: \"1 h\" }\nqueues:\n  waiting: { from: riders, to: stop }\n  in: { from: depot, to: stop }\n  line: { from: stop, to: inspection, patience: \"1 min\" }\n  out: { from: inspection, to: gone }",
    ));
    conserved(&r);
    assert!(r.totals.lost > 2000, "{}", r.totals.lost);
}

#[test]
fn what_a_pickup_needs() {
    let error = |yaml: &str| match simulancer_model::load_str(yaml) {
        Ok(_) => panic!("loaded:\n{yaml}"),
        Err(e) => e.render("test.yaml", yaml),
    };
    let base = shuttle("");
    let e = error(&base.replace("from: waiting }", "from: waitng }"));
    assert!(
        e.contains(
            "`picks_up` takes parts from a queue, and `waitng` isn't one: did you mean `waiting`?"
        ),
        "{e}"
    );
    let e = error(&base.replace("from: waiting }", "from: to_b }"));
    assert!(
        e.contains("server `stop_a` picks up from queue `to_b`, so the queue has to end there (`to: stop_a`)"),
        "{e}"
    );
    let e = error(&base.replace(
        "off: { from: stop_b, to: gone }",
        "off: { from: stop_b, to: gone, capacity: 5 }",
    ));
    assert!(e.contains("queue `off` takes what server `stop_b` drops off, all at once, so it can't have a `capacity`"), "{e}");
    let e = error(&base.replace("drops_off: off", "drops_off: to_b"));
    assert!(
        e.contains("so the queue has to start there (`from: stop_b`)"),
        "{e}"
    );
    let e = error(&base.replace("{ from: waiting }", "{ from: waiting, up_to: 0 }"));
    assert!(
        e.contains("`up_to` is the most a part carries: at least 1"),
        "{e}"
    );
    // Riders alone can't feed the stop, nor leave the other: the shuttle
    // needs its own way in and out.
    let e = error(&base.replace(
        "  to_a: { from: stop_b, to: stop_a, starts_with: { shuttle: 1 } }\n",
        "",
    ));
    assert!(
        e.contains("server `stop_a` picks up from `waiting`, so the parts that carry them need another way in"),
        "{e}"
    );
    assert!(
        e.contains("server `stop_b` drops parts off on `off`, so the parts that carried them need another way out"),
        "{e}"
    );
}

#[test]
fn a_formula_counts_the_riders_waiting_as_the_carrier_starts() {
    // Five seconds a rider to board: the stop's time reads the queue
    // before they get on, so a round is longer than 11 minutes.
    let fixed = run(&shuttle(""));
    let boarding = run(&shuttle("").replace(
        "process_time: \"1 min\", picks_up",
        "process_time: \"1 min + waiting.parts * 5 s\", picks_up",
    ));
    conserved(&boarding);
    let (a, b) = (
        fixed.sinks[0].time_in_system.mean(),
        boarding.sinks[0].time_in_system.mean(),
    );
    // About 5.5 riders a round, half a minute more a round: a longer ride,
    // a longer wait (read after boarding, it would be no change at all).
    assert!(b > a + 20.0 && b < a + 120.0, "{a} -> {b}");
}

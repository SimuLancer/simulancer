//! Queues that hold parts until a signal or a condition (`hold:`), and the
//! model's variables (`variables:`, changed by `sets`).

use simulancer_engine::{Observer, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// When each part reached each sink: (sink, hours).
#[derive(Default)]
struct Exits(Vec<(usize, f64)>);

impl Observer for Exits {
    fn record(&mut self, time: SimTime, event: TraceEvent) {
        if let TraceEvent::Exited { sink, .. } = event {
            self.0.push((sink, time.as_secs_f64() / 3600.0));
        }
    }
}

/// Parts every 10 minutes wait in `held` until a bell rings on the hour.
fn bell(releases: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: bell
entities:
  part: {{}}
  ring: {{}}
sources:
  parts: {{ creates: part, interarrival: "10 min" }}
  clock: {{ creates: ring, interarrival: "1 h" }}
queues:
  held: {{ from: parts, to: out, hold: {{ signal: bell{releases} }} }}
  rings: {{ from: clock, to: bell_tower }}
sinks:
  out: {{}}
  bell_tower: {{ signals: bell }}
experiment:
  replications: 1
  run_length: "3 h"
  seed: 1
"#
    )
}

#[test]
fn a_signal_lets_the_waiting_parts_go() {
    let mut exits = Exits::default();
    simulate(&spec(&bell("")), 1, &mut exits);
    let parts: Vec<f64> = exits.0.iter().filter(|e| e.0 == 0).map(|e| e.1).collect();
    // The bell rings at 0, 1 and 2 h (and 3 h, the end): each lets go the
    // parts that came since the last; at 0 h, the part that came with it.
    assert!(
        parts.iter().all(|h| (h - h.round()).abs() < 1e-9),
        "{parts:?}"
    );
    let at = |h: f64| parts.iter().filter(|&&x| (x - h).abs() < 1e-9).count();
    assert_eq!((at(0.0), at(1.0), at(2.0)), (1, 6, 6), "{parts:?}");
}

#[test]
fn a_signal_lets_at_most_its_releases_go() {
    let mut exits = Exits::default();
    simulate(&spec(&bell(", releases: 2")), 1, &mut exits);
    let parts: Vec<f64> = exits.0.iter().filter(|e| e.0 == 0).map(|e| e.1).collect();
    // Two an hour at most: the rest keep waiting for the next ring.
    assert_eq!(parts, [0.0, 1.0, 1.0, 2.0, 2.0], "{parts:?}");
}

/// At most `limit` parts between the gate and the exit: a variable counts
/// them, `door` adds one, the sink takes one off.
fn capped(limit: u32) -> String {
    format!(
        r#"
format: simulancer/0.1
name: capped
entities:
  part: {{}}
variables:
  inside: 0
sources:
  arrivals: {{ creates: part, interarrival: "exponential(1 min)" }}
servers:
  door: {{ process_time: "0 s", sets: {{ inside: "inside + 1" }} }}
  work: {{ capacity: 10, process_time: "exponential(4 min)" }}
queues:
  gate: {{ from: arrivals, to: door, hold: {{ until: "inside < {limit}" }} }}
  in: {{ from: door, to: work }}
  out: {{ from: work, to: done }}
sinks:
  done: {{ sets: {{ inside: "inside - 1" }} }}
experiment:
  replications: 3
  run_length: "2 d"
  seed: 3
"#
    )
}

#[test]
fn a_condition_on_a_variable_caps_the_parts_inside() {
    let s = spec(&capped(3));
    for r in 1..=3 {
        let result = simulate(&s, r, &mut Exits::default());
        let inside = &result.variables[0];
        assert_eq!(inside.max, 3.0, "never more than three inside");
        assert!(inside.mean > 2.5 && inside.mean <= 3.0, "{inside:?}");
        // Three working at about 4 minutes each: about 45 an hour, of 60 arriving.
        let per_hour = result.sinks[0].exited as f64 / 48.0;
        assert!((40.0..50.0).contains(&per_hour), "{per_hour}");
        // The work server is never asked for more than three at once.
        assert!(
            result.servers[1].busy <= 0.3 + 1e-9,
            "{:?}",
            result.servers[1].busy
        );
    }
    // Without a binding cap, the variable follows the work in progress.
    let open = simulate(&spec(&capped(1000)), 1, &mut Exits::default());
    assert!(open.variables[0].max > 3.0);
}

/// Frames every 2 minutes and orders every 6: each order goes with one
/// frame (Arena's Match), each to its own sink, so both sinks get the same
/// number, an order's worth (#223).
fn matched(by: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: match
entities:
  frame: {{}}
  order: {{}}
attributes:
  size: {{ default: 0 }}
sources:
  frames: {{ creates: frame, interarrival: "2 min", sets: {{ size: "discrete(1: 50%, 2: 50%)" }} }}
  orders: {{ creates: order, interarrival: "6 min", sets: {{ size: "discrete(1: 50%, 2: 50%)" }} }}
queues:
  frames_in: {{ from: frames, to: frames_out, hold: {{ match: [orders_in]{by} }} }}
  orders_in: {{ from: orders, to: orders_out }}
sinks:
  frames_out: {{}}
  orders_out: {{}}
experiment: {{ replications: 1, run_length: "24 h", seed: 3 }}
"#
    )
}

/// What reached each sink: (sink, size) in order, from the trace.
fn arrivals_by_sink(spec: &Spec) -> Vec<(usize, f64)> {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(spec, 1, &mut trace);
    let mut size = std::collections::HashMap::new();
    let mut out = Vec::new();
    for (_, e) in trace {
        match e {
            TraceEvent::Set { part, value, .. } => {
                size.insert(part, value);
            }
            TraceEvent::Exited { part, sink, .. } => out.push((sink, size[&part])),
            _ => {}
        }
    }
    out
}

#[test]
fn a_match_lets_one_part_from_each_queue_go_together() {
    let s = spec(&matched(""));
    let exits = Exits::default();
    let mut exits = exits;
    simulate(&s, 1, &mut exits);
    let frames: Vec<f64> = exits
        .0
        .iter()
        .filter(|(k, _)| *k == 0)
        .map(|(_, t)| *t)
        .collect();
    let orders: Vec<f64> = exits
        .0
        .iter()
        .filter(|(k, _)| *k == 1)
        .map(|(_, t)| *t)
        .collect();
    assert_eq!(frames.len(), orders.len());
    // One every 6 minutes for 24 hours.
    assert!((235..=241).contains(&orders.len()), "{}", orders.len());
    // Each pair leaves at the same time.
    assert!(
        frames
            .iter()
            .zip(&orders)
            .all(|(a, b)| (a - b).abs() < 1e-9)
    );
}

#[test]
fn a_match_by_attribute_pairs_equal_values() {
    let s = spec(&matched(", by: size"));
    let exits = arrivals_by_sink(&s);
    let frames: Vec<f64> = exits
        .iter()
        .filter(|(k, _)| *k == 0)
        .map(|(_, v)| *v)
        .collect();
    let orders: Vec<f64> = exits
        .iter()
        .filter(|(k, _)| *k == 1)
        .map(|(_, v)| *v)
        .collect();
    assert_eq!(frames.len(), orders.len());
    assert!(frames.len() > 200, "{}", frames.len());
    assert_eq!(frames, orders, "each pair has the same size");
    assert!(frames.contains(&1.0) && frames.contains(&2.0));
}

#[test]
fn match_errors() {
    let err = |yaml: String| match simulancer_model::load_str(&yaml) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let m = matched("");
    assert!(
        err(m.replace("match: [orders_in]", "match: [nowhere]"))
            .contains("`nowhere` isn't a queue")
    );
    assert!(
        err(m.replace("match: [orders_in]", "match: [frames_in]"))
            .contains("listed twice, or is the queue itself")
    );
    assert!(
        err(m.replace(
            "to: orders_out }",
            "to: orders_out, hold: { until: \"1 > 0\" } }"
        ))
        .contains("has a hold of its own")
    );
    assert!(
        err(m.replace("match: [orders_in]", "match: [orders_in], by: colour")).contains("colour")
    );
    assert!(
        err(m.replace("match: [orders_in]", "match: [orders_in], signal: x"))
            .contains("give one of them")
    );
    // One error each, not a second one about signals and conditions.
    for wrong in ["match: [nowhere]", "match: [orders_in], signal: x"] {
        let e = err(m.replace("match: [orders_in]", wrong));
        assert_eq!(e.lines().count(), 1, "{e}");
    }
    // A time never matches to the microsecond.
    let by_time = m
        .replace(
            "  size: { default: 0 }",
            "  size: { default: 0 }\n  due: { default: \"0 s\" }",
        )
        .replace("match: [orders_in]", "match: [orders_in], by: due");
    assert!(err(by_time).contains("can't match by `due`: it holds a time"));
}

/// Parts every 30 minutes; `held` lets them go only while `open` holds.
fn by_the_clock(open: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: by-the-clock
entities:
  part: {{}}
sources:
  parts: {{ creates: part, interarrival: "30 min" }}
queues:
  held: {{ from: parts, to: out, hold: {{ until: "{open}" }} }}
sinks:
  out: {{}}
experiment:
  replications: 1
  run_length: "9 d"
  seed: 1
"#
    )
}

fn exit_hours(open: &str) -> Vec<f64> {
    let mut exits = Exits::default();
    simulate(&spec(&by_the_clock(open)), 1, &mut exits);
    exits.0.iter().map(|e| e.1).collect()
}

#[test]
fn a_condition_on_the_time_of_day_opens_and_closes_every_day() {
    let hours = exit_hours("time_of_day >= 08:00 and time_of_day < 20:00");
    // Every part leaves between 08:00 and 20:00, on every day of the run.
    for h in &hours {
        let of_day = h.rem_euclid(24.0);
        assert!((8.0 - 1e-9..20.0).contains(&of_day), "left at {h} h");
    }
    // The night's parts go at 08:00 sharp, each morning: from 00:00 on the
    // first day, from 20:00 the day before on the others, with the one due
    // at 08:00.
    for day in 0..9 {
        let at_eight = hours
            .iter()
            .filter(|&&h| (h - (24.0 * f64::from(day) + 8.0)).abs() < 1e-9)
            .count();
        assert_eq!(at_eight, if day == 0 { 17 } else { 25 }, "day {day}");
    }

    // 2 an hour for 9 days, less those still waiting since 20:00 on the last day.
    assert_eq!(hours.len(), 9 * 48 - 8);
}

#[test]
fn a_condition_on_the_weekday_keeps_the_weekend_closed() {
    let hours = exit_hours("weekday <= fri");
    // The run starts on a Monday: Saturday and Sunday are days 5 and 6.
    assert!(
        hours.iter().all(|h| !(120.0..168.0).contains(h)),
        "{hours:?}"
    );
    // Monday 00:00 of the second week lets go the whole weekend.
    let monday = hours.iter().filter(|&&h| (h - 168.0).abs() < 1e-9).count();
    assert_eq!(monday, 97);
}

#[test]
fn a_clock_condition_opens_within_the_minute() {
    // `now > 90 s` comes true between two whole minutes: the queue looks
    // again at 2 min.
    let hours = exit_hours("now > 90 s");
    assert!((hours[0] - 2.0 / 60.0).abs() < 1e-9, "{:?}", &hours[..2]);
    assert!((hours[1] - 0.5).abs() < 1e-9);
}

#[test]
fn a_condition_reads_the_part_at_the_front() {
    // Urgent parts go at once; the others wait for noon. A queue keeps its
    // order, so an urgent part behind a waiting one waits too.
    let yaml = r#"
format: simulancer/0.1
name: front
entities:
  part: {}
  urgent: {}
sources:
  parts: { creates: part, interarrival: "4 h" }
  rush: { creates: urgent, interarrival: "4 h" }
servers:
  door: { process_time: "0 s", input: { rule: priority, order: [a, b] } }
queues:
  a: { from: parts, to: door }
  b: { from: rush, to: door }
  held: { from: door, to: out, hold: { until: "type == urgent or time_of_day >= 12:00" } }
sinks:
  out: {}
experiment:
  replications: 1
  run_length: "11 h"
  seed: 1
"#;
    let hours = |yaml: &str| {
        let mut exits = Exits::default();
        simulate(&spec(yaml), 1, &mut exits);
        exits.0.iter().map(|e| e.1).collect::<Vec<f64>>()
    };
    // At 0, 4 and 8 h a part and an urgent one arrive, the part first:
    // nothing leaves before noon (the run ends at 11 h).
    assert_eq!(hours(yaml), [] as [f64; 0]);
    // Without the others, the urgent ones go at once.
    let urgent_only = yaml
        .replace("  parts: { creates: part, interarrival: \"4 h\" }\n", "")
        .replace("  a: { from: parts, to: door }\n", "")
        .replace(", input: { rule: priority, order: [a, b] }", "");
    assert_eq!(hours(&urgent_only), [0.0, 4.0, 8.0]);
}

/// A variable's and a `track` measure's path over the whole run (#318):
/// their mean in each of 120 bins, warm-up included.
#[test]
fn paths_over_the_run() {
    let yaml = r#"
format: simulancer/0.1
name: counter
entities: { part: {} }
variables: { made: 0 }
sources:
  door: { creates: part, interarrival: "1 min" }
servers:
  stamp: { process_time: "1 s", sets: { made: "made + 1" } }
queues:
  q: { from: door, to: stamp }
  out: { from: stamp, to: done }
sinks:
  done: {}
measures:
  half: { track: "made / 2" }
experiment: { replications: 1, warmup: "20 h", run_length: "100 h", seed: 1 }
"#;
    let spec = simulancer_model::load_str(yaml)
        .map_err(|e| e.render("test.yaml", yaml))
        .unwrap()
        .spec;
    assert_eq!(spec.path_bins(), (3600.0, 120));
    let r = simulate(&spec, 1, &mut simulancer_engine::NoTrace);
    // One a minute, each counted a second after it arrives: in hour i, made
    // climbs from 60 i to 60 (i + 1), so its mean is about 60 i + 30.
    let made = &r.variables[0].path;
    let half = &r.measures[0].path;
    assert_eq!((made.len(), half.len()), (120, 120));
    for (i, (m, h)) in made.iter().zip(half).enumerate() {
        let expected = 60.0 * i as f64 + 29.5;
        assert!((m - expected).abs() < 1.0, "hour {i}: {m} vs {expected}");
        assert!((h - m / 2.0).abs() < 0.5, "hour {i}: {h} vs {m}");
    }
    // The measured period's mean is the mean of its bins.
    let measured: f64 = made[20..].iter().sum::<f64>() / 100.0;
    assert!((measured - r.variables[0].mean).abs() < 1e-6 * measured);
}

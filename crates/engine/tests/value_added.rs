//! Where each part's time goes (`value_added` on servers): value-added
//! processing, other processing, travel and the waiting that's left.

use simulancer_engine::{NoTrace, simulate};

#[test]
fn a_parts_time_splits_into_processing_travel_and_waiting() {
    // Deterministic: a part every 10 min, a 2 min value-adding cut, a 1 min
    // check, and a 20 m belt at 0.5 m/s (40 s): nothing ever waits.
    let yaml = r#"
format: simulancer/0.1
name: va
entities:
  part: {}
sources:
  arrivals: { creates: part, interarrival: "10 min" }
servers:
  cut: { process_time: "2 min", value_added: true }
  check: { process_time: "1 min" }
queues:
  q1: { from: arrivals, to: cut }
  q2: { from: check, to: done }
conveyors:
  belt: { from: cut, to: check, length: "20 m", speed: "0.5 m/s", spacing: "1 m" }
sinks:
  done: {}
experiment:
  replications: 1
  run_length: "1 d"
  seed: 1
"#;
    let spec = simulancer_model::load_str(yaml).unwrap().spec;
    let r = simulate(&spec, 1, &mut NoTrace);
    let sink = &r.sinks[0];
    assert!(sink.exited > 100);
    assert!((sink.value_added.mean() - 120.0).abs() < 1e-6);
    assert!((sink.other_processing.mean() - 60.0).abs() < 1e-6);
    assert!((sink.travel.mean() - 40.0).abs() < 1e-6);
    assert!(
        (sink.time_in_system.mean() - 220.0).abs() < 1e-6,
        "no waiting"
    );
}

#[test]
fn a_parts_cost_follows_it() {
    // A pallet every 10 min: a 2 min cut (90 an hour, adding value), then a
    // forklift (36 an hour) fetching it 60 m away, loading 10 s, driving
    // 60 s, unloading 10 s; then split into 2 boxes checked for 1 min (18
    // an hour), which are packed in pairs at a kit station (no cost).
    let yaml = r#"
format: simulancer/0.1
name: cost
entities:
  pallet: {}
  box: {}
  pair: {}
sources:
  arrivals: { creates: pallet, interarrival: "10 min" }
vehicles:
  forklift: { count: 1, speed: "1 m/s", load_time: "10 s", unload_time: "10 s", home: split, cost: { per_hour: 36 } }
servers:
  cut: { process_time: "2 min", value_added: true, cost: { per_hour: 60, busy_per_hour: 30 } }
  split: { process_time: "0 s", splits_into: { box: 2 } }
  check: { capacity: 2, process_time: "1 min", cost: { busy_per_hour: 18 } }
  pack: { assembles: { box: 2 }, makes: pair, process_time: "0 s" }
queues:
  q1: { from: arrivals, to: cut }
  q3: { from: split, to: check }
  q4: { from: check, to: pack }
  q5: { from: pack, to: done }
transports:
  carry: { from: cut, to: split, by: forklift, distance: "60 m" }
sinks:
  done: {}
experiment:
  replications: 1
  warmup: "1 h"
  run_length: "1 d"
  seed: 1
"#;
    let spec = simulancer_model::load_str(yaml).unwrap().spec;
    assert!(spec.part_costs.is_some());
    let r = simulate(&spec, 1, &mut NoTrace);
    let cost = &r.sinks[0].cost;
    assert!(r.sinks[0].exited > 100);
    // The pallet's cut (3), shared by its 2 boxes, which come back together.
    assert!((cost[0].mean() - 3.0).abs() < 1e-9, "{}", cost[0].mean());
    // Each box's check (0.3), both in the pair.
    assert!((cost[1].mean() - 0.6).abs() < 1e-9, "{}", cost[1].mean());
    // The forklift's 140 s for the pallet (60 empty, 10 + 60 + 10), 1.4.
    assert!((cost[2].mean() - 1.4).abs() < 1e-9, "{}", cost[2].mean());
    assert_eq!(cost[3].mean(), 0.0);
}

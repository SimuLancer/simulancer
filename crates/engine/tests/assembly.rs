//! Assembly (kits of components make a new part) and batches.

use simulancer_engine::{NoTrace, ReplicationResult, Spec, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

fn run(spec: &Spec) -> ReplicationResult {
    simulate(spec, 1, &mut NoTrace)
}

/// Every part is accounted for: made by a source or an assembly, and then
/// exited, lost, used up as a component, or still in the system.
fn assert_conserved(r: &ReplicationResult) {
    let t = &r.totals;
    assert_eq!(
        t.created + t.assembled,
        t.exited + t.lost + t.consumed + t.in_system,
        "{t:?}"
    );
}

/// A frame a minute, a wheel every 30 s; a bike is a frame and two wheels.
const BIKES: &str = r#"
format: simulancer/0.1
name: bikes
entities: { frame: {}, wheel: {}, bike: {} }
sources:
  frames: { creates: frame, interarrival: "60 s" }
  wheels: { creates: wheel, interarrival: "30 s" }
servers:
  assembly:
    assembles: { frame: 1, wheel: 2 }
    makes: bike
    process_time: "20 s"
    input: { rule: first_come }
conveyors:
  c_frames: { from: frames, to: assembly, length: "10 m", speed: "1 m/s", spacing: "1 m" }
  c_wheels: { from: wheels, to: assembly, length: "10 m", speed: "1 m/s", spacing: "1 m" }
  c_bikes:  { from: assembly, to: shipping, length: "2 m", speed: "1 m/s", spacing: "1 m" }
sinks:
  shipping: {}
experiment: { replications: 1, warmup: "1 h", run_length: "10 h", seed: 5 }
"#;

#[test]
fn kits_become_new_parts() {
    let r = run(&spec(BIKES));
    assert_conserved(&r);
    assert_eq!(r.totals.consumed, 3 * r.totals.assembled);
    // 60 bikes an hour, all of type bike.
    assert_eq!(r.sinks[0].exited, 600);
    assert_eq!(r.sinks[0].by_type[2].exited, 600);
    // A bike's time in system starts with its earliest component: the frame
    // and first wheel are made at the same moment, and wait 10 s on their
    // conveyors; the second wheel comes 30 s later and travels 10 s: the
    // kit is complete 40 s after the frame was made. Then 20 s of work and
    // 2 s to shipping.
    let t = r.sinks[0].time_in_system.mean();
    assert!((t - 62.0).abs() < 1e-6, "{t}");
}

#[test]
fn an_assembly_can_keep_the_clock_of_one_component() {
    // Twice as many frames as bikes need, waiting in an unlimited queue: by
    // default a bike is timed from its earliest component, its frame, which
    // waited longer and longer; timed from its wheels, it isn't.
    let stocked = BIKES
        .replace("interarrival: \"60 s\"", "interarrival: \"30 s\"")
        .replace(
            "  c_frames: { from: frames, to: assembly, length: \"10 m\", speed: \"1 m/s\", spacing: \"1 m\" }\n",
            "",
        )
        .replace("sinks:", "queues:\n  c_frames: { from: frames, to: assembly }\nsinks:");
    let default = run(&spec(&stocked));
    let by_wheel = run(&spec(
        &stocked.replace("makes: bike", "makes: bike\n    keeps_clock_of: wheel"),
    ));
    assert_conserved(&by_wheel);
    assert_eq!(
        default.sinks[0].exited, by_wheel.sinks[0].exited,
        "only the timing changes"
    );
    assert!(
        default.sinks[0].time_in_system.mean() > 3600.0,
        "{}",
        default.sinks[0].time_in_system.mean()
    );
    // The kit's first wheel: 10 s on its conveyor, 30 s for the second, 20 s
    // of work, 2 s to shipping.
    let t = by_wheel.sinks[0].time_in_system.mean();
    assert!((t - 62.0).abs() < 1e-6, "{t}");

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
        errors(&BIKES.replace("makes: bike", "makes: bike\n    keeps_clock_of: bike"))
            .contains("in the kit")
    );
}

#[test]
fn the_scarcest_component_sets_the_pace() {
    // A wheel a minute: only 30 bikes an hour; frames back up.
    let slow = BIKES.replace("interarrival: \"30 s\"", "interarrival: \"60 s\"");
    let r = run(&spec(&slow));
    assert_conserved(&r);
    assert_eq!(r.sinks[0].exited, 300);
    assert!(
        r.sources[0].blocked > 0.4,
        "frames held back {}",
        r.sources[0].blocked
    );
}

/// A part a minute into an oven that bakes 10 at a time for 5 minutes.
const OVEN: &str = r#"
format: simulancer/0.1
name: oven
entities: { part: {} }
resources:
  baker: { capacity: 1 }
sources:
  arrivals: { creates: part, interarrival: "60 s" }
servers:
  oven: { batch: 10, process_time: "5 min", needs: { baker: 1 } }
conveyors:
  c_in:  { from: arrivals, to: oven, length: "1 m", speed: "1 m/s", spacing: "0.5 m" }
  c_out: { from: oven, to: done, length: "1 m", speed: "1 m/s", spacing: "0.05 m" }
sinks:
  done: {}
experiment: { replications: 1, run_length: "10 h", seed: 1 }
"#;

#[test]
fn batches_are_processed_together() {
    let s = spec(OVEN);
    assert_eq!(s.servers[0].capacity, 10, "one batch at a time by default");
    let r = run(&s);
    assert_conserved(&r);
    // A batch every 10 minutes: 60 parts an hour (the last batch of the run
    // is still baking or collecting).
    assert!(
        (590..=600).contains(&r.sinks[0].exited),
        "{}",
        r.sinks[0].exited
    );
    // 10 slots busy for 5 of every 10 minutes.
    assert!(
        (r.servers[0].busy - 0.5).abs() < 0.01,
        "{}",
        r.servers[0].busy
    );
    // The baker is held once per batch, not once per part.
    assert!(
        (r.resources[0].busy - 0.5).abs() < 0.01,
        "{}",
        r.resources[0].busy
    );
    // Waiting for the batch to fill: 9, 8, ..., 0 minutes, 4.5 on average,
    // plus 5 minutes of baking and 1 s on each conveyor (parts leave one by
    // one 0.05 s apart).
    let t = r.sinks[0].time_in_system.mean();
    assert!((t - (4.5 * 60.0 + 300.0 + 2.0)).abs() < 1.0, "{t}");
}

/// Kits whose size comes from the order (#316): an order every 10 minutes
/// asks for `cartons`, which wait in an unlimited queue.
const ORDERS: &str = r#"
format: simulancer/0.1
name: orders
entities: { order: {}, carton: {}, box: {} }
attributes:
  cartons: { default: 0 }
sources:
  orders: { creates: order, interarrival: "10 min", sets: { cartons: "3" } }
  cartons: { creates: carton, interarrival: "1 min" }
servers:
  pack:
    assembles: { order: 1, carton: cartons }
    keeps_clock_of: order
    makes: box
    process_time: "1 min"
    input: { rule: first_come }
queues:
  q_orders: { from: orders, to: pack }
  q_cartons: { from: cartons, to: pack }
  q_boxes: { from: pack, to: done }
sinks:
  done: {}
experiment: { replications: 1, warmup: "0 s", run_length: "20 h", seed: 3 }
"#;

mod kit_counts_from_the_order {
    use super::*;

    fn cartons_per_kit(yaml: &str) -> f64 {
        let r = run(&spec(yaml));
        assert_conserved(&r);
        assert!(r.totals.assembled > 100, "{:?}", r.totals);
        (r.totals.consumed - r.totals.assembled) as f64 / r.totals.assembled as f64
    }

    #[test]
    fn each_kit_takes_what_its_order_asks_for() {
        assert_eq!(cartons_per_kit(ORDERS), 3.0);
        let doubled = ORDERS.replace("carton: cartons }", "carton: \"cartons * 2\" }");
        assert_eq!(cartons_per_kit(&doubled), 6.0);
    }

    #[test]
    fn an_order_that_asks_for_none_is_a_kit_alone() {
        assert_eq!(
            cartons_per_kit(&ORDERS.replace("cartons: \"3\"", "cartons: \"0\"")),
            0.0
        );
        // Below zero counts as none; halves round.
        assert_eq!(
            cartons_per_kit(&ORDERS.replace("cartons: \"3\"", "cartons: \"-2\"")),
            0.0
        );
        assert_eq!(
            cartons_per_kit(&ORDERS.replace("cartons: \"3\"", "cartons: \"2.5\"")),
            3.0
        );
    }

    #[test]
    fn orders_of_different_sizes() {
        // One to three cartons, equally likely: two a kit on average.
        let mixed = ORDERS.replace("cartons: \"3\"", "cartons: \"floor(uniform(1, 4))\"");
        let mean = cartons_per_kit(&mixed);
        assert!((mean - 2.0).abs() < 0.15, "{mean}");
    }

    #[test]
    fn fixed_components_still_count() {
        let taped = ORDERS
            .replace("carton: {}, box: {}", "carton: {}, tape: {}, box: {}")
            .replace("carton: cartons }", "carton: cartons, tape: 1 }")
            .replace(
                "  cartons: { creates: carton, interarrival: \"1 min\" }\n",
                "  cartons: { creates: carton, interarrival: \"1 min\" }\n  tapes: { creates: tape, interarrival: \"2 min\" }\n",
            )
            .replace(
                "  q_boxes:",
                "  q_tapes: { from: tapes, to: pack }\n  q_boxes:",
            );
        let r = run(&spec(&taped));
        assert_conserved(&r);
        assert_eq!(r.totals.consumed, 5 * r.totals.assembled);
    }

    fn error(yaml: &str) -> String {
        match simulancer_model::load_str(yaml) {
            Ok(_) => panic!("loaded"),
            Err(e) => e.render("test.yaml", yaml),
        }
    }

    #[test]
    fn a_count_from_a_formula_needs_the_part_it_reads() {
        let e = error(&ORDERS.replace("    keeps_clock_of: order\n", ""));
        assert!(e.contains("add `keeps_clock_of:`"), "{e}");
        let e = error(&ORDERS.replace("{ order: 1, carton", "{ order: 2, carton"));
        assert!(e.contains("takes exactly 1 `order`"), "{e}");
        let e = error(&ORDERS.replace("carton: cartons }", "carton: \"cartons * 1 min\" }"));
        assert!(e.contains("which gives a time"), "{e}");
        let e = error(&ORDERS.replace("carton: cartons }", "carton: 1.5 }"));
        assert!(e.contains("a whole number of `carton`"), "{e}");
        let e = error(&ORDERS.replace("carton: cartons }", "carton: 0 }"));
        assert!(e.contains("at least 1"), "{e}");
    }
}

//! Numbers of the model written as formulas over its variables (#314), so
//! decisions on the variables reach every number that reads them.

use simulancer_engine::Spec;
use simulancer_engine::spec::{Arrivals, Count, ServerKind};

/// An inspection area of `lanes` lanes, two people each, fed by a cart.
const MODEL: &str = r#"
format: simulancer/0.1
name: numbers
entities: { a: {}, b: { units: "per_lane * 6" } }
variables: { lanes: 3, per_lane: 2, extra: 0, share: 0.25, spare: 0.5, seen: 0 }
energy_price: "share / 2"
sources:
  arrivals:
    creates: { a: "1 - share", b: "share" }
    arrivals_per_hour: { "08:00-12:00": "lanes * 20", "12:00-18:00": 30 }
    group: "per_lane"
  parts: { creates: a, restocks: stock, reorder_point: "lanes * 2", order_up_to: "lanes * 5", lead_time: "1 h" }
resources:
  people:
    capacity: { "00:00-08:00": 2, "08:00-24:00": "(lanes + extra) * per_lane" }
    cost: { per_hour: "10 + share * 4" }
  tools: { capacity: "max(lanes, 2)" }
servers:
  inspect:
    capacity: lanes
    process_time: "1 min"
    needs: { people: per_lane, tools: 1 }
    sets: { seen: "seen + 1" }
    output: { rule: probability, weights: { good: "1 - share", bad: share } }
  pack: { batch: "lanes * 4", process_time: "1 min" }
  store: { process_time: "1 min" }
vehicles:
  carts: { count: "lanes - 1", carries: "per_lane + 2", speed: "1 m/s", home: store }
queues:
  line: { from: arrivals, to: inspect, capacity: "lanes * 10" }
  stock: { from: parts, to: store }
  good: { from: inspect, to: pack }
  bad: { from: inspect, to: scrap }
  packed: { from: pack, to: out }
transports:
  out_road: { from: store, to: out, by: carts, distance: "50 m", capacity: "lanes" }
sinks: { out: {}, scrap: {} }
experiment: { replications: 1, run_length: "1 d" }
"#;

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

#[test]
fn numbers_read_the_variables() {
    let s = spec(MODEL);
    assert_eq!(s.servers[0].capacity, 3);
    assert_eq!(s.servers[0].needs, [(0, 2), (1, 1)]);
    assert_eq!(s.servers[1].kind, ServerKind::Batch(12));
    let people = s.resources[0].capacity_by_time.as_ref().unwrap();
    assert_eq!(
        people.periods.iter().map(|p| p.2).collect::<Vec<_>>(),
        [2, 6]
    );
    assert_eq!(s.resources[1].capacity, 3);
    assert_eq!((s.vehicles[0].count, s.vehicles[0].carries), (2, 4));
    assert_eq!(s.conveyors[0].capacity, 30);
    assert_eq!(s.conveyors.last().unwrap().capacity, 3);
    assert_eq!(s.sources[0].group, Some(Count::Fixed(2)));
    let Arrivals::Profile { periods, .. } = &s.sources[0].arrivals else {
        panic!()
    };
    assert!((periods[0].2 - 60.0 / 3600.0).abs() < 1e-12);
    let Arrivals::Restock(r) = &s.sources[1].arrivals else {
        panic!()
    };
    assert_eq!(r.reorder_point, 6);
}

#[test]
fn it_is_the_model_with_the_numbers_written_out() {
    // Another plan is one variable, not a change to each number.
    let more = spec(&MODEL.replace("lanes: 3,", "lanes: 5,"));
    let written = spec(
        &MODEL
            .replace("lanes: 3,", "lanes: 5,")
            .replace("\"08:00-12:00\": \"lanes * 20\"", "\"08:00-12:00\": 100")
            .replace("\"lanes * 2\"", "10")
            .replace("\"lanes * 5\"", "25")
            .replace("\"(lanes + extra) * per_lane\"", "10")
            .replace("\"max(lanes, 2)\"", "5")
            .replace("capacity: lanes\n", "capacity: 5\n")
            .replace("\"lanes * 4\"", "20")
            .replace("\"lanes - 1\"", "4")
            .replace("\"lanes * 10\"", "50")
            .replace("capacity: \"lanes\"", "capacity: 5")
            .replace("a: \"1 - share\", b: \"share\"", "a: 0.75, b: 0.25")
            .replace("good: \"1 - share\", bad: share", "good: 0.75, bad: 0.25"),
    );
    assert_eq!(more, written);
}

#[test]
fn mistakes_say_where_and_why() {
    let error = |from: &str, to: &str| {
        let yaml = MODEL.replacen(from, to, 1);
        assert_ne!(yaml, MODEL, "`{from}` isn't in the model");
        let err = simulancer_model::load_str(&yaml).unwrap_err();
        let d = err.diagnostics()[0].clone();
        assert!(d.position.is_some(), "{}", d.message);
        d.message
    };
    for (to, says) in [
        ("lanes * 1.5", "is 4.5 with the variables' starting values"),
        ("lanes - 4", "is -1 with"),
        ("lanes / extra", "isn't a number"),
        (
            "lains",
            "`lains` isn't a variable of the model (it has: lanes,",
        ),
        ("seen + 1", "changed by the `sets` of `inspect`"),
        ("lanes + weekday", "changes as the model runs"),
        ("uniform(1, 3)", "changes as the model runs"),
        ("lanes > 2", "is a condition"),
        ("2 h", "is a time"),
        ("inspect.capacity", "reads an object or a table"),
    ] {
        let m = error("capacity: \"lanes * 10\"", &format!("capacity: \"{to}\""));
        assert!(m.contains(says), "{to}: {m}");
    }
    // A number that's wrong once worked out is refused like one written so.
    let m = error("batch: \"lanes * 4\"", "batch: \"lanes - 3\"");
    assert!(m.contains("needs a batch of at least 1"), "{m}");
    // The experiment is the same in every scenario: its numbers are written out.
    let m = error("replications: 1", "replications: lanes");
    assert!(m.contains("must be a whole number"), "{m}");
    // As before, for a number that isn't one.
    let m = error("capacity: \"lanes * 10\"", "capacity: 2.5");
    assert!(m.contains("It can't have decimals"), "{m}");
    let m = error("capacity: \"lanes * 10\"", "capacity: -2");
    assert!(m.contains("It can't be negative"), "{m}");
}

//! Vehicles carrying parts along transports.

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

/// Parts made at a press are carried 60 m to storage by forklifts.
fn model(count: u32, interarrival: &str, capacity: &str) -> String {
    format!(
        r#"
format: simulancer/1
name: vehicles
entities:
  part: {{}}
vehicles:
  forklifts: {{ count: {count}, speed: "1 m/s", load_time: "10 s", unload_time: "10 s", home: press }}
sources:
  arrivals: {{ creates: part, interarrival: "{interarrival}" }}
servers:
  press: {{ process_time: "0 s" }}
queues:
  q_in: {{ from: arrivals, to: press }}
transports:
  trip: {{ from: press, to: storage, by: forklifts, distance: "60 m"{capacity} }}
sinks:
  storage: {{}}
experiment:
  replications: 1
  run_length: "100 h"
  seed: 2
"#
    )
}

fn conserved(r: &ReplicationResult) {
    let t = &r.totals;
    assert_eq!(
        t.created + t.assembled + t.split,
        t.exited + t.lost + t.consumed + t.in_system,
        "{t:?}"
    );
}

#[test]
fn a_vehicle_fetches_loads_carries_and_unloads() {
    let r = run(&model(1, "10 min", ""));
    conserved(&r);
    // The first part finds the forklift at the press: 10 s to load, 60 s to
    // drive, 10 s to unload. Every later part waits 60 s for it to come back.
    let parts = r.sinks[0].exited as f64;
    let expected = (80.0 + (parts - 1.0) * 140.0) / parts;
    let t = r.sinks[0].time_in_system.mean();
    assert!((t - expected).abs() < 1e-6, "{t} vs {expected}");
    assert!((r.conveyors[1].pickup_wait.mean() - 60.0 * (parts - 1.0) / parts).abs() < 1e-6);
    // 140 s of every 600 busy, 60 of them empty.
    let f = &r.vehicles[0];
    assert!((f.busy - 140.0 / 600.0).abs() < 1e-3, "busy {}", f.busy);
    assert!((f.empty - 60.0 / 600.0).abs() < 1e-3, "empty {}", f.empty);
    assert_eq!(f.trips, r.sinks[0].exited);
}

#[test]
fn more_vehicles_wait_less() {
    // A part a minute: one forklift (140 s a trip) can't keep up; three can.
    let one = run(&model(1, "1 min", ""));
    let three = run(&model(3, "1 min", ""));
    conserved(&one);
    conserved(&three);
    assert!(one.vehicles[0].busy > 0.99);
    assert!(
        one.conveyors[1].pickup_wait.mean() > 3600.0,
        "an ever longer wait"
    );
    assert!(
        three.conveyors[1].pickup_wait.mean() < 120.0,
        "{}",
        three.conveyors[1].pickup_wait.mean()
    );
    assert!(
        (three.vehicles[0].busy - 140.0 / 180.0).abs() < 0.02,
        "{}",
        three.vehicles[0].busy
    );
}

#[test]
fn a_full_transport_blocks_the_object_feeding_it() {
    // Room for 2 on the transport (waiting or carried): the press blocks.
    let r = run(&model(1, "1 min", ", capacity: 2"));
    conserved(&r);
    assert!(r.servers[0].blocked > 0.3, "{}", r.servers[0].blocked);
    assert!(r.conveyors[1].max_parts <= 2);
}

#[test]
fn vehicle_errors() {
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
        errors(&model(1, "1 min", "").replace("by: forklifts", "by: carts"))
            .contains("there are no vehicles `carts`")
    );
    assert!(errors(&model(0, "1 min", "")).contains("count of at least 1"));
    assert!(
        errors(&model(1, "1 min", "").replace("home: press", "home: q_in"))
            .contains("`home` is a source, server or sink")
    );
    assert!(
        errors(&model(1, "1 min", "").replace("distance: \"60 m\"", "distance: \"60 s\""))
            .contains("a length is expected")
    );
}

/// The forklifts of [`model`] with more settings, and parts every `interarrival`.
fn fleet(settings: &str, interarrival: &str) -> String {
    model(1, interarrival, "").replace("home: press }", &format!("home: press{settings} }}"))
}

#[test]
fn a_vehicle_carries_several_parts_a_trip() {
    // A part a minute, a 2-minute round trip: waiting up to an hour, it
    // always leaves full, with 5.
    let full = run(&fleet(", carries: 5, max_wait: \"1 h\"", "1 min"));
    conserved(&full);
    let f = &full.vehicles[0];
    assert!(
        f.delivered >= 5 * (f.trips - 1) && f.delivered <= 5 * f.trips,
        "{f:?}"
    );
    assert!(f.trips > 1100, "{}", f.trips);
    // Without waiting it leaves with what's there. A trip of k parts takes
    // 120 s of driving and 20 s of handling each, while k parts come: k = 3.
    let ready = run(&fleet(", carries: 5", "1 min"));
    conserved(&ready);
    let per_trip = ready.vehicles[0].delivered as f64 / ready.vehicles[0].trips as f64;
    assert!((per_trip - 3.0).abs() < 0.05, "{per_trip}");
    // Waiting at most 2 minutes, between the two.
    let some = run(&fleet(", carries: 5, max_wait: \"2 min\"", "1 min"));
    let between = some.vehicles[0].delivered as f64 / some.vehicles[0].trips as f64;
    assert!(between > per_trip + 0.3 && between < 5.0, "{between}");
    // Parts take longer to arrive with a vehicle that waits to fill up
    // (they wait on board, so not for pickup).
    assert!(full.sinks[0].time_in_system.mean() > ready.sinks[0].time_in_system.mean());
}

#[test]
fn several_parts_are_loaded_and_unloaded_one_by_one() {
    // One trip of 3 parts loads in 30 s and unloads in 30 s.
    let yaml = fleet(", carries: 3, max_wait: \"1 h\"", "1 min");
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(&yaml), 1, &mut trace);
    let loads: Vec<f64> = trace
        .iter()
        .filter(|(_, e)| matches!(e, TraceEvent::Loaded { .. }))
        .map(|(t, _)| t.as_secs_f64())
        .take(3)
        .collect();
    // The first part at once, the next two as they come (a minute apart).
    assert_eq!(loads, [0.0, 60.0, 120.0]);
    let delivered: Vec<f64> = trace
        .iter()
        .filter(|(_, e)| matches!(e, TraceEvent::Delivered { .. }))
        .map(|(t, _)| t.as_secs_f64())
        .take(3)
        .collect();
    // Full after the third loads (10 s), 60 s to drive, then 10 s each.
    assert_eq!(delivered, [200.0, 210.0, 220.0]);
}

#[test]
fn vehicles_off_shift_fetch_nothing() {
    let yaml = fleet(", schedule: day", "5 min").replace(
        "sinks:",
        "schedules:\n  day: { shifts: [\"08:00-16:00\"] }\nsinks:",
    );
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&spec(&yaml), 1, &mut trace);
    conserved(&r);
    let f = &r.vehicles[0];
    // 16 h off a day, and the last 4 h of the 100 (00:00 to 04:00).
    assert!((f.off_shift - 0.68).abs() < 1e-9, "{}", f.off_shift);
    // Every trip to fetch a part starts on shift.
    for (t, e) in &trace {
        if let TraceEvent::VehicleTrip { part: None, .. } = e {
            let hour = (t.as_secs_f64() / 3600.0) % 24.0;
            assert!((8.0..16.0).contains(&hour), "a trip at {hour} h");
        }
    }
    // Parts made at night wait for the morning.
    assert!(r.conveyors[1].pickup_wait.mean() > 3600.0);
}

#[test]
fn vehicles_fail_between_trips() {
    // Always busy (parts every 10 s): up 100 min of busy time, then down 10.
    let yaml = fleet(
        ", failures: [{ name: battery, uptime: \"100 min\", downtime: \"10 min\" }]",
        "10 s",
    );
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&spec(&yaml), 1, &mut trace);
    conserved(&r);
    let f = &r.vehicles[0];
    // The trip it's on ends first, so a cycle is a little over 110 min.
    assert!(
        f.failed > 0.085 && f.failed < 10.0 / 110.0 + 1e-9,
        "{}",
        f.failed
    );
    assert!((50..=55).contains(&f.failures), "{}", f.failures);
    // Nothing is on board when it fails.
    let mut on_board = 0i64;
    for (_, e) in &trace {
        match e {
            TraceEvent::Loaded { .. } => on_board += 1,
            TraceEvent::Delivered { .. } => on_board -= 1,
            TraceEvent::VehicleFailed { .. } => assert_eq!(on_board, 0),
            _ => {}
        }
    }
}

#[test]
fn fleet_errors() {
    let errors = |yaml: &str| match simulancer_model::load_str(yaml) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(errors(&fleet(", carries: 0", "1 min")).contains("carry from 1 to 1000 parts"));
    // One part a trip with a wait loads (#319): the wait never applies.
    assert!(simulancer_model::load_str(&fleet(", max_wait: \"1 min\"", "1 min")).is_ok());
    assert!(
        errors(&fleet(", schedule: night", "1 min")).contains("isn't listed under `schedules`")
    );
    assert!(
        errors(&fleet(
            ", failures: [{ name: f, counts: parts, uptime: 5, downtime: \"1 min\" }]",
            "1 min"
        ))
        .contains("count time")
    );
}

#[test]
fn vehicles_finishing_the_work_carry_what_waits_then_stop() {
    // The press makes a part a minute until 18:00, more than the forklift
    // carries (140 s a trip), which works until 16:00, finishing the work in
    // hand: after 16:00 it carries only parts that were waiting at 16:00.
    let yaml = fleet(", schedule: day", "1 min")
        .replace(
            "interarrival: \"1 min\" }",
            "interarrival: \"1 min\", schedule: long_day }",
        )
        .replace(
            "sinks:",
            "schedules:\n  day: { shifts: [\"08:00-16:00\"], finish_work: true }\n  long_day: { shifts: [\"08:00-18:00\"] }\nsinks:",
        );
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&spec(&yaml), 1, &mut trace);
    conserved(&r);
    let day = 86400.0;
    let mut waiting_since = std::collections::HashMap::new();
    let mut late = 0;
    for (t, e) in &trace {
        let t = t.as_secs_f64();
        match e {
            TraceEvent::EnteredConveyor { part, conveyor: 1 } => {
                waiting_since.insert(*part, t);
            }
            TraceEvent::Loaded { part, .. } if !(8.0..16.0).contains(&(t % day / 3600.0)) => {
                late += 1;
                // The last 16:00 before it was loaded.
                let shift_end = ((t - 16.0 * 3600.0) / day).floor() * day + 16.0 * 3600.0;
                assert!(
                    waiting_since[part] <= shift_end,
                    "loaded at {t} a part made after {shift_end}"
                );
            }
            _ => {}
        }
    }
    assert!(late > 0, "it finishes the work in hand");
}

mod speeds_and_parking {
    use simulancer_engine::spec::Node;
    use simulancer_engine::{SimTime, Spec, TraceEvent, simulate};

    fn spec(yaml: &str) -> Spec {
        match simulancer_model::load_str(yaml) {
            Ok(model) => model.spec,
            Err(err) => panic!("{}", err.render("test.yaml", yaml)),
        }
    }

    /// One cart based at the dock carries a part every hour 100 m from the
    /// press to storage: 1 m/s loaded, 2 m/s empty. No transport joins the
    /// dock and the press, so trips between them count 100 m too.
    fn cart(extra: &str) -> String {
        format!(
            r#"
format: simulancer/1
name: cart
entities:
  part: {{}}
vehicles:
  cart: {{ count: 1, speed: "1 m/s", empty_speed: "2 m/s", home: dock{extra} }}
sources:
  arrivals: {{ creates: part, interarrival: "1 h" }}
servers:
  press: {{ process_time: "0 s" }}
  storage: {{ process_time: "0 s" }}
queues:
  to_press: {{ from: arrivals, to: press }}
  shipped: {{ from: storage, to: dock }}
transports:
  move: {{ from: press, to: storage, by: cart, distance: "100 m", target_wait: "2 min" }}
sinks:
  dock: {{}}
experiment:
  replications: 1
  run_length: "5 h"
  seed: 1
"#
        )
    }

    /// When, from, to, how long, and whether it carried a part.
    type Trip = (f64, Node, Node, f64, bool);

    fn trips(yaml: &str) -> (Spec, Vec<Trip>) {
        let s = spec(yaml);
        let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
        simulate(&s, 1, &mut trace);
        let trips = trace
            .iter()
            .filter_map(|(t, e)| match e {
                TraceEvent::VehicleTrip {
                    from,
                    to,
                    until,
                    part,
                    ..
                } => Some((
                    t.as_secs_f64(),
                    *from,
                    *to,
                    until.as_secs_f64() - t.as_secs_f64(),
                    part.is_some(),
                )),
                _ => None,
            })
            .collect();
        (s, trips)
    }

    #[test]
    fn empty_trips_go_at_the_empty_speed() {
        let (s, trips) = trips(&cart(""));
        let press = Node::Server(0);
        let storage = Node::Server(1);
        assert_eq!(s.servers[1].name, "storage");
        // From the dock to the press, empty: 100 m at 2 m/s.
        assert_eq!(
            (trips[0].1, trips[0].2, trips[0].4),
            (Node::Sink(0), press, false)
        );
        assert!((trips[0].3 - 50.0).abs() < 1e-6, "{:?}", trips[0]);
        // Loaded: 100 m at 1 m/s.
        assert_eq!((trips[1].1, trips[1].2, trips[1].4), (press, storage, true));
        assert!((trips[1].3 - 100.0).abs() < 1e-6, "{:?}", trips[1]);
        // Without parking it waits at storage, and goes back empty for the next.
        assert_eq!(
            (trips[2].1, trips[2].2, trips[2].4),
            (storage, press, false)
        );
        assert!((trips[2].3 - 50.0).abs() < 1e-6, "{:?}", trips[2]);
    }

    #[test]
    fn an_idle_vehicle_parks_at_the_nearest_place() {
        let (_, stays) = trips(&cart(", park_at: [dock, storage]"));
        // It unloads at storage, one of its places: it stays there.
        assert!(stays.iter().all(|t| t.2 != Node::Sink(0)), "{stays:?}");
        let (_, trips) = trips(&cart(", park_at: [dock]"));
        // After each delivery it drives empty from storage to the dock (50 s),
        // and from there to the press for the next part.
        let parking: Vec<_> = trips
            .iter()
            .filter(|t| t.1 == Node::Server(1) && t.2 == Node::Sink(0))
            .collect();
        assert!(parking.len() >= 4, "{trips:?}");
        assert!(parking.iter().all(|t| (t.3 - 50.0).abs() < 1e-6 && !t.4));
        assert!(
            trips
                .iter()
                .filter(|t| t.1 == Node::Server(1))
                .all(|t| t.2 == Node::Sink(0)),
            "it never drives from storage straight to the press"
        );
    }

    #[test]
    fn pickups_report_a_service_level() {
        let r = simulate(&spec(&cart("")), 1, &mut simulancer_engine::NoTrace);
        let s = spec(&cart(""));
        let mv = s.conveyors.iter().position(|c| c.name == "move").unwrap();
        let c = &r.conveyors[mv];
        // The cart waits at storage and is back at the press in 50 s, well
        // within the 2-min target (the first part too: 50 s from the dock).
        assert!(c.pickup_wait.count >= 4);
        assert_eq!(c.within_target, c.pickup_wait.count);
        assert!(c.times.as_ref().is_some_and(|h| h.quantile(0.9) <= 51.0));
    }

    #[test]
    fn one_part_a_trip_may_have_a_wait() {
        assert!(simulancer_model::load_str(&cart(", carries: 1, max_wait: \"5 min\"")).is_ok());
        let error = match simulancer_model::load_str(&cart(", park_at: [press_line]")) {
            Ok(_) => panic!("expected an error"),
            Err(e) => e.diagnostics()[0].message.clone(),
        };
        assert!(
            error.contains("`park_at` lists sources, servers or sinks"),
            "{error}"
        );
    }
}

/// Breaks taken in turn (#315): from 12:00, one forklift goes for an hour,
/// then the other. A part a minute needs both, so from 12:00 to 14:00 the
/// one on duty makes half the trips.
#[test]
fn breaks_taken_in_turn() {
    let with_breaks = model(2, "1 min", "").replace(
        r#"home: press }"#,
        r#"home: press, breaks: { at: ["12:00"], duration: "1 h" } }"#,
    );
    let s = spec(&with_breaks);
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&s, 1, &mut trace);
    conserved(&r);
    // Off duty an hour a day each, less the end of a trip: 1/24 of the time.
    let f = &r.vehicles[0];
    assert!((f.off_shift - 1.0 / 24.0).abs() < 2e-3, "{}", f.off_shift);
    // Trips sent out per hour, by the hour of day.
    let mut by_hour = [0.0; 24];
    for (t, e) in &trace {
        if let TraceEvent::VehicleTrip { part: None, .. } = e {
            by_hour[((t.as_secs_f64() / 3600.0) % 24.0) as usize] += 1.0;
        }
    }
    let both: f64 = by_hour[2..12].iter().sum::<f64>() / 10.0;
    let one: f64 = (by_hour[12] + by_hour[13]) / 2.0;
    assert!((one / both - 0.5).abs() < 0.05, "{one} vs {both} an hour");
    // Without breaks, nothing is off shift.
    assert_eq!(run(&model(2, "1 min", "")).vehicles[0].off_shift, 0.0);
    // Breaks in turn that don't fit in a day are refused.
    let long = with_breaks.replace(r#"duration: "1 h""#, r#"duration: "13 h""#);
    let e = simulancer_model::load_str(&long).unwrap_err().diagnostics()[0]
        .message
        .clone();
    assert!(
        e.contains("vehicles `forklifts`: 2 breaks this long in turn last more than a day"),
        "{e}"
    );
}

/// Several fleets on one transport (#315): `by` is a list, and each part
/// goes with the vehicle that gets to it first.
mod several_fleets {
    use super::{conserved, model, run, spec};
    use simulancer_engine::{SimTime, TraceEvent, simulate};

    /// The trip of [`model`] carried by fleets `a` and `b`, one vehicle each,
    /// with more settings on each.
    fn two(a: &str, b: &str, interarrival: &str) -> String {
        let fleet = |name: &str, settings: &str| {
            format!(
                r#"  {name}: {{ count: 1, speed: "1 m/s", load_time: "10 s", unload_time: "10 s", home: press{settings} }}
"#
            )
        };
        let yaml = model(1, interarrival, "").replace("by: forklifts", "by: [a, b]");
        let old = yaml
            .lines()
            .find(|l| l.contains("forklifts:"))
            .unwrap()
            .to_string()
            + "\n";
        yaml.replace(&old, &(fleet("a", a) + &fleet("b", b)))
    }

    #[test]
    fn two_equal_fleets_work_as_one() {
        for gap in ["1 min", "90 s", "3 min", "10 min"] {
            let one = run(&model(2, gap, ""));
            let both = run(&two("", "", gap));
            conserved(&both);
            assert_eq!(one.sinks[0].exited, both.sinks[0].exited, "{gap}");
            assert!(
                (one.conveyors[1].pickup_wait.mean() - both.conveyors[1].pickup_wait.mean()).abs()
                    < 1e-9,
                "{gap}"
            );
            let trips: u64 = both.vehicles.iter().map(|f| f.trips).sum();
            assert_eq!(trips, one.vehicles[0].trips, "{gap}");
        }
    }

    #[test]
    fn each_keeps_its_own_shift() {
        // Days and nights: someone always comes, and neither works the
        // other's hours.
        let shifts = |yaml: String| {
            yaml.replace(
                "sinks:",
                "schedules:\n  days: { shifts: [\"06:00-18:00\"] }\n  nights: { shifts: [\"18:00-06:00\"] }\nsinks:",
            )
        };
        let covered = shifts(two(", schedule: days", ", schedule: nights", "10 min"));
        let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
        let r = simulate(&spec(&covered), 1, &mut trace);
        conserved(&r);
        assert!(
            r.conveyors[1].pickup_wait.mean() < 61.0,
            "{}",
            r.conveyors[1].pickup_wait.mean()
        );
        for (t, e) in &trace {
            if let TraceEvent::VehicleTrip {
                fleet, part: None, ..
            } = e
            {
                let hour = (t.as_secs_f64() / 3600.0) % 24.0;
                assert_eq!(*fleet == 0, (6.0..18.0).contains(&hour), "at {hour}");
            }
        }
        // Both on days, parts wait for the morning.
        let nights_off = run(&shifts(two(
            ", schedule: days",
            ", schedule: days",
            "10 min",
        )));
        assert!(nights_off.conveyors[1].pickup_wait.mean() > 3600.0);
    }

    #[test]
    fn the_first_to_get_there_goes() {
        // The slow one, listed first, only goes when it's as near: with a
        // part every 10 minutes both are back at the store, and the fast
        // one gets to the press sooner every time after the first.
        let r = run(&two(", empty_speed: \"0.5 m/s\"", "", "10 min"));
        conserved(&r);
        assert_eq!(r.vehicles[0].trips, 1);
        assert_eq!(r.vehicles[1].trips, r.sinks[0].exited - 1);
        // Its time on the road is its own speed's.
        let fast = two("", "", "10 min").replacen(
            "b: { count: 1, speed: \"1 m/s\"",
            "b: { count: 1, speed: \"6 m/s\"",
            1,
        );
        let r = run(&fast);
        let (a, b) = (r.vehicles[0].trips as f64, r.vehicles[1].trips as f64);
        assert!(a > 0.0 && b > a, "{a} and {b}");
        let travel = r.sinks[0].travel.mean();
        let expected = (a * 60.0 + b * 10.0) / (a + b);
        assert!((travel - expected).abs() < 1e-6, "{travel} vs {expected}");
    }

    #[test]
    fn a_fleet_finishing_its_work_stops_when_another_took_the_last() {
        // `a` works until 16:00 and carries what waits then, but breaks down
        // at 15:50 for four hours; `b` alone clears what waited by 18:47, so
        // `a` is off from then, not from its repair at 19:50.
        let yaml = two(
            ", schedule: day, failures: [{ name: battery, uptime: \"470 min\", downtime: \"4 h\", counts: clock_time }]",
            "",
            "1 min",
        )
        .replace(
            "interarrival: \"1 min\" }",
            "interarrival: \"1 min\", schedule: all_day }",
        )
        .replace(
            "sinks:",
            "schedules:\n  day: { shifts: [\"08:00-16:00\"], finish_work: true }\n  all_day: { shifts: [\"08:00-16:00\"] }\nsinks:",
        )
        .replace("run_length: \"100 h\"", "run_length: \"24 h\"");
        let r = run(&yaml);
        conserved(&r);
        let on = (1.0 - r.vehicles[0].off_shift) * 24.0;
        assert!((10.7..10.9).contains(&on), "on shift {on} h");
    }

    #[test]
    fn errors() {
        let error = |by: &str| {
            let yaml = two("", "", "1 min").replace("by: [a, b]", by);
            simulancer_model::load_str(&yaml).unwrap_err().diagnostics()[0]
                .message
                .clone()
        };
        assert!(error("by: [a, carts]").contains("there are no vehicles `carts`"));
        assert!(error("by: [a, a]").contains("lists `a` twice"));
        assert!(error("by: []").contains("at least one fleet"));
        assert!(
            error("by: 3").contains("a name or a list of names"),
            "{}",
            error("by: 3")
        );
    }
}

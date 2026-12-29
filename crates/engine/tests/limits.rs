//! Models that would take all the memory, or never end: a run stops with a
//! reason, and what can be known when the model loads is an error there.

use std::sync::atomic::AtomicBool;

use simulancer_engine::{Limits, NoTrace, SimTime, Spec, Stopped, simulate, simulate_within};

/// A source, an unlimited queue and a server.
fn yaml(source: &str, server: &str, queue: &str, more: &str) -> String {
    format!(
        r#"
format: simulancer/1
name: desk
entities: {{ part: {{}} }}
{more}
sources:
  arrivals: {{ creates: part, {source} }}
servers:
  desk: {{ {server} }}
queues:
  line: {{ from: arrivals, to: desk{queue} }}
  out: {{ from: desk, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "10 d", seed: 1 }}
"#
    )
}

fn load(yaml: &str) -> Result<Spec, String> {
    simulancer_model::load_str(yaml)
        .map(|m| m.spec)
        .map_err(|e| e.diagnostics()[0].message.clone())
}

fn stopped(yaml: &str, limits: &Limits) -> Stopped {
    let spec = load(yaml).unwrap();
    simulate_within(&spec, 1, &mut NoTrace, limits).expect_err("the run should stop")
}

const MINUTE: &str = r#"interarrival: "exponential(1 min)""#;

#[test]
fn a_huge_capacity_costs_nothing() {
    // Never more than some 20 parts at once: any capacity above gives the
    // same run, but for the shares of a capacity (busy, blocked).
    let run = |capacity: &str| {
        let server = format!(r#"process_time: "exponential(5 min)", capacity: {capacity}"#);
        simulate(
            &load(&yaml(MINUTE, &server, "", "")).unwrap(),
            1,
            &mut NoTrace,
        )
    };
    let (some, huge) = (run("100"), run("4000000000"));
    assert_eq!(some.sinks, huge.sinks);
    assert_eq!(some.conveyors, huge.conveyors);
    assert_eq!(some.totals, huge.totals);
    // M/M/∞: 5 parts in service on average.
    let in_service = huge.servers[0].busy * 4e9;
    assert!((in_service - 5.0).abs() < 0.3, "{in_service}");
}

#[test]
fn a_huge_batch_never_fills() {
    let spec = load(&yaml(
        MINUTE,
        r#"process_time: "5 min", batch: 4000000000"#,
        "",
        "",
    ))
    .unwrap();
    let r = simulate(&spec, 1, &mut NoTrace);
    assert_eq!(r.totals.exited, 0);
    assert_eq!(r.totals.in_system, r.totals.created);
}

#[test]
fn a_huge_team_takes_breaks_in_turn() {
    let resources = |capacity: u32, length: &str| {
        let more = format!(
            r#"resources: {{ team: {{ capacity: {capacity}, breaks: {{ at: ["12:00", "12:01"], duration: "{length}" }} }} }}"#
        );
        load(&yaml(
            MINUTE,
            r#"process_time: "5 min", needs: { team: 1 }"#,
            "",
            &more,
        ))
    };
    let spec = resources(3_000_000_000, "0.00001 s").unwrap();
    let periods = &spec.resources[0].capacity_by_time.as_ref().unwrap().periods;
    // From 12:00 and from 12:01, one away for 30,000 s.
    let at = |s: i64| SimTime::from_micros(s * 1_000_000);
    let noon = 12 * 3600;
    let all = 3_000_000_000;
    assert_eq!(
        periods,
        &[
            (at(0), at(noon), all),
            (at(noon), at(noon + 60), all - 1),
            (at(noon + 60), at(noon + 30_000), all - 2),
            (at(noon + 30_000), at(noon + 30_060), all - 1),
            (at(noon + 30_060), at(24 * 3600), all),
        ]
    );
    let error = resources(3_000_000_000, "1 s").unwrap_err();
    assert!(error.contains("last more than a day"), "{error}");
}

#[test]
fn vehicles_and_walking_units_are_limited() {
    let vehicles = |count: &str| {
        load(&yaml(
            MINUTE,
            r#"process_time: "5 min""#,
            "",
            &format!(r#"vehicles: {{ carts: {{ count: {count}, speed: "1 m/s", home: desk }} }}"#),
        ))
    };
    assert!(vehicles("10000").is_ok());
    let error = vehicles("4000000000").unwrap_err();
    assert!(
        error.contains("with vehicles `carts`, the model has more than 10000 vehicles"),
        "{error}"
    );
    let walking = r#"resources: { crew: { capacity: 4000000000, walks: { speed: "1 m/s", home: desk, distance: "5 m" } } }"#;
    let error = load(&yaml(
        MINUTE,
        r#"process_time: "5 min", needs: { crew: 1 }"#,
        "",
        walking,
    ))
    .unwrap_err();
    assert!(
        error.contains("with resource `crew`, the model has more than 10000"),
        "{error}"
    );
}

#[test]
fn parts_piling_up_stop_the_run() {
    let limits = Limits {
        parts: 5_000,
        cancel: None,
    };
    let slow = r#"process_time: "1 min""#;
    // One a millisecond: 5,000 waiting after 5 s.
    let model = yaml(r#"interarrival: "0.001 s""#, slow, "", "");
    let Stopped::TooManyParts {
        at,
        limit,
        fullest: Some((queue, n)),
    } = stopped(&model, &limits)
    else {
        panic!("stopped for another reason");
    };
    assert_eq!((limit, queue), (5_000, 0));
    assert!(at.as_secs_f64() <= 5.1 && n >= 4_999, "{at:?} {n}");
    // The same parts, all at once, already waiting, or ordered.
    let group = yaml(r#"interarrival: "1 min", group: 100000"#, slow, "", "");
    let stock = yaml(MINUTE, slow, ", starts_with: 100000", "");
    let ordered = yaml(
        r#"restocks: line, reorder_point: 4000000000, order_quantity: 1, lead_time: "1 d""#,
        slow,
        "",
        "",
    );
    for model in [group, stock, ordered] {
        assert!(
            matches!(stopped(&model, &limits), Stopped::TooManyParts { .. }),
            "{model}"
        );
    }
    // Below the limit nothing changes.
    let spec = load(&yaml(MINUTE, slow, "", "")).unwrap();
    assert_eq!(
        simulate_within(&spec, 1, &mut NoTrace, &limits).unwrap(),
        simulate(&spec, 1, &mut NoTrace)
    );
}

#[test]
fn a_clock_that_stops_moving_stops_the_run() {
    let model = yaml(
        r#"interarrival: "0 s", when_blocked: drop"#,
        r#"process_time: "1 min""#,
        ", capacity: 1",
        "",
    );
    assert!(matches!(
        stopped(&model, &Limits::default()),
        Stopped::Stuck { at: SimTime::ZERO }
    ));
}

#[test]
fn cancelling_stops_a_replication() {
    let cancel = AtomicBool::new(true);
    let limits = Limits {
        cancel: Some(&cancel),
        ..Limits::default()
    };
    let model = yaml(MINUTE, r#"process_time: "30 s""#, "", "");
    assert_eq!(stopped(&model, &limits), Stopped::Cancelled);
}

#[test]
fn rates_the_clock_cant_follow_are_errors() {
    let with = |rate: &str, factor: &str| {
        load(&yaml(
            &format!(r#"arrivals_per_hour: {{ "00:00-24:00": {rate} }}, day_factor: "{factor}""#),
            r#"process_time: "30 s""#,
            "",
            "variables: { x: 1, y: 0 }",
        ))
    };
    for factor in ["x / y", "y / y", "if(weekday == 1, 1, x / y)"] {
        let error = with("1", factor).unwrap_err();
        assert!(
            error.contains("`day_factor` isn't a number on day"),
            "{error}"
        );
    }
    let error = with("1", "if(weekday == 7, x / y, 1)").unwrap_err();
    assert!(error.contains("on day 7 of the run"), "{error}");
    let error = with("1", "if(weekday == 3, 1000000000000, 1)").unwrap_err();
    assert!(
        error.contains("on day 3 of the run") && error.contains("per microsecond"),
        "{error}"
    );
    let error = with("1e300", "1").unwrap_err();
    assert!(error.contains("per microsecond"), "{error}");
    // Below zero still counts as zero.
    assert!(with("20", "0 - x").is_ok());
}

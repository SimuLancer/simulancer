//! Repairs that hold a technician, scrap on failure, and the measured
//! length of a stop (#312).

use simulancer_engine::{NoTrace, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// Two presses that fail together every 2 h (clock time) and take 30 min
/// to repair, with `technicians` to repair them.
fn presses(technicians: u32, extra: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: presses
entities:
  part: {{}}
resources:
  technician: {{ capacity: {technicians} }}
sources:
  parts: {{ creates: part, interarrival: "1 min", output: {{ rule: first_available }} }}
servers:
  a:
    process_time: "5 min"
    failures:
      - {{ name: jam, counts: clock_time, uptime: "2 h", downtime: "30 min", needs: {{ technician: 1 }}{extra} }}
  b:
    process_time: "5 min"
    failures:
      - {{ name: jam, counts: clock_time, uptime: "2 h", downtime: "30 min", needs: {{ technician: 1 }}{extra} }}
queues:
  to_a: {{ from: parts, to: a, capacity: 5 }}
  to_b: {{ from: parts, to: b, capacity: 5 }}
  out_a: {{ from: a, to: done }}
  out_b: {{ from: b, to: done }}
sinks:
  done: {{}}
experiment:
  replications: 1
  run_length: "20 h"
  seed: 1
"#
    )
}

#[test]
fn two_stops_wait_for_one_technician() {
    // One technician: at 2 h both fail; a is repaired first (30 min), b
    // waits for it (60 min down). Uptime counts from each repair, so from
    // then on b fails half an hour after a, when a's repair is done: only
    // b's first stop waits.
    let one = simulate(&spec(&presses(1, "")), 1, &mut NoTrace);
    let two = simulate(&spec(&presses(2, "")), 1, &mut NoTrace);
    let (a1, b1) = (&one.servers[0], &one.servers[1]);
    assert!(
        (two.servers[0].mean_stop.unwrap() - 1800.0).abs() < 1e-6,
        "{:?}",
        two.servers[0].mean_stop
    );
    assert!((two.servers[1].mean_stop.unwrap() - 1800.0).abs() < 1e-6);
    assert!(
        (a1.mean_stop.unwrap() - 1800.0).abs() < 1e-6,
        "a goes first: {:?}",
        a1.mean_stop
    );
    let n = b1.failures as f64;
    let expected = (3600.0 + (n - 1.0) * 1800.0) / n;
    assert!(
        (b1.mean_stop.unwrap() - expected).abs() < 1e-6,
        "b waits for a repair once: {:?}",
        b1.mean_stop
    );
    // The technician is busy only with repairs: one 30-min repair per press per cycle.
    let busy = one.resources[0].busy;
    assert!(busy > 0.3 && busy < 0.5, "{busy}");
}

#[test]
fn a_waiting_repair_goes_before_parts() {
    // The packer needs the technician for every part, all the time; the
    // press's repair still gets the next unit that comes free.
    let yaml = r#"
format: simulancer/0.1
name: before-parts
entities:
  part: {}
resources:
  technician: { capacity: 1 }
sources:
  parts: { creates: part, interarrival: "1 min" }
servers:
  press:
    process_time: "30 s"
    failures:
      - { name: jam, counts: clock_time, uptime: "1 h", downtime: "10 min", needs: { technician: 1 } }
  packer: { process_time: "50 s", needs: { technician: 1 } }
queues:
  in: { from: parts, to: press }
  mid: { from: press, to: packer }
  out: { from: packer, to: done }
sinks:
  done: {}
experiment:
  replications: 1
  run_length: "10 h"
  seed: 1
"#;
    let r = simulate(&spec(yaml), 1, &mut NoTrace);
    // At most one packing (50 s) between the failure and the repair's start.
    let stop = r.servers[0].mean_stop.unwrap();
    assert!((600.0..=650.0).contains(&stop), "{stop}");
}

#[test]
fn a_failure_can_scrap_the_parts_in_hand() {
    let yaml = presses(2, ", on_failure: scrap");
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&spec(&yaml), 1, &mut trace);
    let scrapped = trace
        .iter()
        .filter(|(_, e)| matches!(e, TraceEvent::Scrapped { .. }))
        .count() as u64;
    let failures = r.servers[0].failures + r.servers[1].failures;
    // Both presses are always busy, so every failure scraps one part.
    assert_eq!(r.servers[0].scrapped + r.servers[1].scrapped, scrapped);
    assert_eq!(scrapped, failures);
    assert_eq!(r.totals.lost, scrapped);
    // Conservation holds with the scrapped parts counted lost.
    let t = &r.totals;
    assert_eq!(
        t.created + t.assembled + t.split,
        t.exited + t.lost + t.consumed + t.in_system
    );
}

#[test]
fn repairs_are_checked() {
    let errors = |yaml: &str| match simulancer_model::load_str(yaml) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let base = presses(1, "");
    assert!(
        errors(&base.replacen("needs: { technician: 1 }", "needs: { mechanic: 1 }", 1))
            .contains("isn't listed under `resources`")
    );
    assert!(
        errors(&base.replacen("needs: { technician: 1 }", "needs: { technician: 2 }", 1))
            .contains("there are only 1")
    );
    let preempt = base.replacen(
        "to_a: { from: parts, to: a, capacity: 5 }",
        "to_a: { from: parts, to: a, capacity: 5, order: { highest: \"type == part\" }, preempts: true, on_preempt: scrap }",
        1,
    );
    assert!(errors(&preempt).contains("`on_preempt` is `resume` or `restart`"));
}

//! Formulas that read the objects' state (`queue.parts`, `server.busy`,
//! `server.free`, `server.capacity`, `server.down`, and a resource's `busy`,
//! `free` and `capacity`), worked out when the formula is evaluated.

use simulancer_engine::{NoTrace, Observer, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// Customers join the lane only while fewer than four wait in it, and give
/// up after a while: the count is read from the lane, so giving up can't
/// make it drift (as a variable kept by `sets` did).
const LANE: &str = r#"
format: simulancer/0.1
name: lane
entities:
  customer: {}
sources:
  arrivals: { creates: customer, interarrival: "exponential(1 min)" }
servers:
  door:
    process_time: "0 s"
    output:
      rule: by_condition
      routes:
        - { when: "lane.parts < 4", to: lane }
        - { to: walk_away }
  till: { process_time: "exponential(1.5 min)" }
queues:
  in: { from: arrivals, to: door }
  lane: { from: door, to: till, patience: "exponential(3 min)" }
  walk_away: { from: door, to: lost }
  out: { from: till, to: served }
sinks:
  served: {}
  lost: {}
measures:
  waiting: { track: "lane.parts" }
experiment:
  replications: 1
  run_length: "200 h"
  seed: 4
"#;

#[test]
fn a_route_reads_how_many_wait_in_a_queue() {
    let r = simulate(&spec(LANE), 1, &mut NoTrace);
    let lane = &r.conveyors[1];
    assert!(lane.gave_up > 100, "some give up: {}", lane.gave_up);
    let waiting = r.measures[0].over_time;
    assert_eq!(waiting.max, 4.0, "never more than four in the lane");
    assert!(waiting.mean > 1.0, "{waiting:?}");
    // About 12,000 customers in 200 hours: served, gave up or walked away.
    let all = r.sinks[0].exited + r.sinks[1].exited + lane.gave_up;
    assert!(r.sinks[1].exited > 100, "some walk away");
    assert!((11_500..12_500).contains(&all), "{all}");
}

/// When each part reached each sink: (sink, minutes).
#[derive(Default)]
struct Exits(Vec<(usize, f64)>);

impl Observer for Exits {
    fn record(&mut self, time: SimTime, event: TraceEvent) {
        if let TraceEvent::Exited { sink, .. } = event {
            self.0.push((sink, time.as_secs_f64() / 60.0));
        }
    }
}

#[test]
fn a_held_queue_opens_when_the_state_it_reads_changes() {
    // The press works 3 minutes every 10; the quiet parts wait while it
    // does, and go the moment it's done: nothing else happens then but the
    // press finishing.
    let yaml = r#"
format: simulancer/0.1
name: quiet
entities:
  job: {}
  quiet: {}
sources:
  jobs: { creates: job, interarrival: "10 min" }
  quiet: { creates: quiet, interarrival: "1 min" }
servers:
  press: { process_time: "3 min" }
queues:
  in: { from: jobs, to: press }
  out: { from: press, to: done }
  wait: { from: quiet, to: calm, hold: { until: "press.busy == 0" } }
sinks:
  done: {}
  calm: {}
experiment:
  replications: 1
  run_length: "1 h"
  seed: 1
"#;
    let mut exits = Exits::default();
    simulate(&spec(yaml), 1, &mut exits);
    let calm: Vec<f64> = exits.0.iter().filter(|e| e.0 == 1).map(|e| e.1).collect();
    for m in &calm {
        let into_cycle = m.rem_euclid(10.0);
        assert!(
            !(1e-9..3.0 - 1e-9).contains(&into_cycle),
            "a quiet part left at {m} min, while the press worked"
        );
    }
    // At 3, 13, 23... the parts that came while the press worked go at once.
    let at = |m: f64| calm.iter().filter(|&&x| (x - m).abs() < 1e-9).count();
    assert_eq!(at(3.0), 3, "{calm:?}");
    assert_eq!(at(13.0), 3, "{calm:?}");
}

#[test]
fn servers_and_resources_report_their_state() {
    // Two operators run the cell 08:00-16:00; the mill fails now and then.
    let yaml = r#"
format: simulancer/0.1
name: state
entities:
  part: {}
schedules:
  day: { shifts: ["08:00-16:00"] }
resources:
  crew: { capacity: 2, schedule: day }
sources:
  parts: { creates: part, interarrival: "exponential(5 min)" }
servers:
  mill:
    capacity: 2
    needs: { crew: 1 }
    process_time: "exponential(8 min)"
    failures:
      - { name: jam, uptime: "exponential(2 h)", downtime: "exponential(20 min)" }
queues:
  in: { from: parts, to: mill }
  out: { from: mill, to: done }
sinks:
  done: {}
measures:
  working: { track: "mill.busy" }
  open: { track: "mill.capacity" }
  free: { track: "mill.free" }
  down: { track: "mill.down" }
  crew_busy: { track: "crew.busy" }
  crew_on: { track: "crew.capacity" }
  crew_free: { track: "crew.free" }
experiment:
  replications: 1
  run_length: "20 d"
  seed: 9
"#;
    let r = simulate(&spec(yaml), 1, &mut NoTrace);
    let m = |i: usize| r.measures[i].over_time;
    let mill = &r.servers[0];
    // The tracks follow what the server's results report: `busy` also
    // counts the parts a failure paused, which its results count as failed.
    let working = m(0).mean / 2.0;
    assert!(
        working >= mill.busy && working <= mill.busy + mill.failed,
        "{working} vs {mill:?}"
    );
    assert!(
        (m(3).mean - mill.failed).abs() < 1e-6,
        "{:?} vs {}",
        m(3),
        mill.failed
    );
    assert_eq!((m(0).min, m(0).max), (0.0, 2.0));
    // The mill has no schedule; the crew is on 8 hours a day.
    assert_eq!((m(1).min, m(1).max), (2.0, 2.0));
    assert!((m(5).mean - 2.0 / 3.0).abs() < 1e-6, "{:?}", m(5));
    // Units in use plus free are those on duty, or more: a part in hand at
    // the end of the shift keeps its unit while the crew is off.
    assert!(m(4).mean + m(6).mean >= m(5).mean - 1e-9);
    assert!(
        (m(4).mean + m(6).mean - m(5).mean).abs() < 0.05,
        "{:?} {:?} {:?}",
        m(4),
        m(6),
        m(5)
    );
    assert!(m(2).max <= 2.0 && m(2).min == 0.0);
}

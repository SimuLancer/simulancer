//! Shared resources: servers hold units while processing.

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

/// Two lathes fed in turn, a part every 20 s, 30 s each: without help, both
/// keep up (each gets a part every 40 s). Both need the one operator.
const SHARED: &str = r#"
format: simulancer/1
name: shared
entities: { part: {} }
resources:
  operator: { capacity: 1 }
sources:
  arrivals: { creates: part, interarrival: "20 s", when_blocked: drop, output: { rule: round_robin } }
servers:
  lathe_a: { process_time: "30 s", needs: { operator: 1 } }
  lathe_b: { process_time: "30 s", needs: { operator: 1 } }
conveyors:
  c_a:   { from: arrivals, to: lathe_a, length: "2 m", speed: "1 m/s", spacing: "0.5 m" }
  c_b:   { from: arrivals, to: lathe_b, length: "2 m", speed: "1 m/s", spacing: "0.5 m" }
  c_a_out: { from: lathe_a, to: done, length: "2 m", speed: "1 m/s", spacing: "0.5 m" }
  c_b_out: { from: lathe_b, to: done, length: "2 m", speed: "1 m/s", spacing: "0.5 m" }
sinks:
  done: {}
experiment: { replications: 1, warmup: "1 h", run_length: "100 h", seed: 3 }
"#;

#[test]
fn one_operator_limits_two_machines() {
    let r = run(&spec(SHARED));
    // One part every 30 s at most: 120 parts per hour, operator always busy.
    let per_hour = r.sinks[0].exited as f64 / 100.0;
    assert!((per_hour - 120.0).abs() < 0.5, "{per_hour} parts/h");
    assert!(
        r.resources[0].busy > 0.999,
        "operator busy {}",
        r.resources[0].busy
    );
    // The lathes share the work, and each spends time waiting for the operator.
    let busy = r.servers[0].busy + r.servers[1].busy;
    assert!((busy - 1.0).abs() < 0.001, "lathes busy {busy} in total");
    assert!(r.servers[0].waiting_for_resources > 0.2);
    assert!(r.servers[1].waiting_for_resources > 0.2);

    // With two operators, each lathe keeps up: 180 parts per hour.
    let two = SHARED.replace("operator: { capacity: 1 }", "operator: { capacity: 2 }");
    let r = run(&spec(&two));
    let per_hour = r.sinks[0].exited as f64 / 100.0;
    assert!((per_hour - 180.0).abs() < 0.5, "{per_hour} parts/h");
    assert!(
        (r.resources[0].busy - 0.75).abs() < 0.01,
        "{}",
        r.resources[0].busy
    );
    assert_eq!(r.servers[0].waiting_for_resources, 0.0);
}

#[test]
fn an_operator_limits_a_multi_slot_server_like_one_slot() {
    // M/M/1 in disguise: three slots, but one operator. Utilization λ/μ = 0.6.
    let yaml = r#"
format: simulancer/1
name: mm1
entities: { part: {} }
resources:
  operator: { capacity: 1 }
sources:
  arrivals: { creates: part, interarrival: "exponential(100 s)" }
servers:
  machine: { capacity: 3, process_time: "exponential(60 s)", needs: { operator: 1 } }
conveyors:
  c_in:  { from: arrivals, to: machine, length: "500 m", speed: "1 m/s", spacing: "0.01 m" }
  c_out: { from: machine, to: done, length: "2 m", speed: "1 m/s", spacing: "0.5 m" }
sinks:
  done: {}
experiment: { replications: 1, warmup: "10 h", run_length: "4000 h", seed: 11 }
"#;
    let r = run(&spec(yaml));
    assert!(
        (r.resources[0].busy - 0.6).abs() < 0.01,
        "{}",
        r.resources[0].busy
    );
    // At most one slot works at a time: the server's busy share is a third of that.
    assert!(
        (r.servers[0].busy - 0.2).abs() < 0.005,
        "{}",
        r.servers[0].busy
    );
}

#[test]
fn units_are_given_back_when_processing_ends_not_when_parts_leave() {
    // Lathe A's output is a tiny conveyor into a slow machine: A ends up
    // blocked most of the time, but the operator is free to serve B.
    let yaml = SHARED
        .replace(
            "c_a_out: { from: lathe_a, to: done,",
            "c_a_out: { from: lathe_a, to: slow,",
        )
        .replace(
            "lathe_b: { process_time: \"30 s\", needs: { operator: 1 } }",
            "lathe_b: { process_time: \"30 s\", needs: { operator: 1 } }\n  slow: { process_time: \"600 s\" }",
        )
        .replace(
            "sinks:\n  done: {}",
            "  c_slow: { from: slow, to: done, length: \"2 m\", speed: \"1 m/s\", spacing: \"0.5 m\" }\nsinks:\n  done: {}",
        );
    let r = run(&spec(&yaml));
    assert!(
        r.servers[0].blocked > 0.9,
        "lathe A blocked {}",
        r.servers[0].blocked
    );
    // B gets a part every 40 s and takes 30 s: busy 75%, never short of the operator for long.
    assert!(
        (r.servers[1].busy - 0.75).abs() < 0.02,
        "lathe B busy {}",
        r.servers[1].busy
    );
}

/// The event log says which units a server takes for which part and when
/// they come back, and which slot each part is processed in, so a viewer can
/// follow the operators: never more units out than there are, every unit
/// taken comes back for the same part at the same server, and no two parts
/// share a slot.
#[test]
fn the_log_says_who_holds_the_units_and_which_slot_works() {
    use simulancer_engine::{SimTime, TraceEvent};
    use std::collections::HashMap;
    let two_slots = SHARED
        .replace("operator: { capacity: 1 }", "operator: { capacity: 2 }")
        .replace(r#"interarrival: "20 s""#, r#"interarrival: "10 s""#)
        .replace(
            r#"lathe_a: { process_time: "30 s", needs: { operator: 1 } }"#,
            r#"lathe_a: { capacity: 2, process_time: "30 s", needs: { operator: 1 } }"#,
        );
    let spec = spec(&two_slots);
    let mut log: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec, 1, &mut log);
    let mut out = 0u32;
    let mut held: HashMap<u64, (usize, u32)> = HashMap::new();
    let mut slots: HashMap<(usize, usize), u64> = HashMap::new();
    let (mut taken, mut started) = (0, 0);
    for (_, e) in &log {
        match *e {
            TraceEvent::ResourceTaken {
                resource,
                units,
                server,
                part,
            } => {
                assert_eq!(resource, 0);
                out += units;
                assert!(out <= 2, "{out} operators out of 2");
                assert!(held.insert(part, (server, units)).is_none());
                taken += 1;
            }
            TraceEvent::ResourceReturned {
                units,
                server,
                part,
                ..
            } => {
                assert_eq!(held.remove(&part), Some((server, units)));
                out -= units;
            }
            TraceEvent::StartedProcess { part, server, slot } => {
                assert!(slot < spec.servers[server].capacity as usize);
                assert!(held.contains_key(&part), "a part starts with its operator");
                if let Some(other) = slots.insert((server, slot), part) {
                    assert!(
                        !held.contains_key(&other),
                        "slot {slot} of server {server} is taken"
                    );
                }
                started += 1;
            }
            _ => {}
        }
    }
    assert!(
        taken > 1000 && taken == started,
        "{taken} taken, {started} started"
    );
    assert!(
        slots.keys().any(|&(s, slot)| s == 0 && slot == 1),
        "lathe_a uses its second slot"
    );
}

#[test]
fn a_part_paused_overnight_doesnt_count_its_resource_busy() {
    // A repair takes 5 h; the bench and the technician work 08:00-16:00, so
    // most nights a repair is left on the bench, holding the technician
    // (issue #298). The technician can't be busier than the bench, and busy
    // plus off shift can't pass 100%.
    let s = spec(
        r#"
format: simulancer/1
name: overnight
entities: { part: {} }
schedules:
  day: { shifts: ["08:00-16:00"] }
resources:
  technician: { capacity: 1, schedule: day }
sources:
  arrivals: { creates: part, interarrival: "exponential(24 h)" }
servers:
  bench: { process_time: "5 h", needs: { technician: 1 }, schedule: day }
queues:
  line: { from: arrivals, to: bench }
  out: { from: bench, to: done }
sinks:
  done: {}
experiment: { replications: 1, run_length: "60 d", seed: 7 }
"#,
    );
    let r = run(&s);
    let (bench, tech) = (&r.servers[0], &r.resources[0]);
    assert!(
        (tech.busy - bench.busy).abs() < 1e-9,
        "technician busy {}, bench busy {}",
        tech.busy,
        bench.busy
    );
    assert!(tech.busy > 0.3 && tech.busy < 0.9, "{}", tech.busy);
    assert!(
        (tech.off_shift - 2.0 / 3.0).abs() < 1e-9,
        "{}",
        tech.off_shift
    );
}

/// Waiting split by resource (#318). `job` needs a fitter (on 08:00-16:00)
/// and a welder (on 12:00-20:00), and always has a part waiting: it works
/// only from 12:00 to 16:00. The rest of the day it waits for both
/// (20:00-08:00, 12 h), for the welder alone (08:00-12:00) or for the
/// fitter alone (16:00-20:00).
#[test]
fn waiting_split_by_resource() {
    let s = spec(
        r#"
format: simulancer/1
name: split
entities: { part: {} }
schedules:
  early: { shifts: ["08:00-16:00"] }
  late: { shifts: ["12:00-20:00"] }
resources:
  fitter: { capacity: 1, schedule: early }
  welder: { capacity: 1, schedule: late }
sources:
  stock: { creates: part, interarrival: "10 s" }
servers:
  job: { process_time: "1 min", needs: { fitter: 1, welder: 1 } }
queues:
  line: { from: stock, to: job, capacity: 5 }
  out: { from: job, to: done }
sinks:
  done: {}
experiment: { replications: 1, warmup: "1 d", run_length: "20 d", seed: 7 }
"#,
    );
    let r = run(&s);
    let job = &r.servers[0];
    let (fitter, welder) = (job.waiting_for[0], job.waiting_for[1]);
    assert_eq!((fitter.0, welder.0), (0, 1));
    // A minute's part may run past a shift's end: a minute a day at most.
    let close = |share: f64, hours: f64| (share - hours / 24.0).abs() < 2.0 / 1440.0;
    assert!(close(fitter.1, 4.0), "only the fitter {}", fitter.1);
    assert!(close(welder.1, 4.0), "only the welder {}", welder.1);
    assert!(
        close(job.waiting_for_several, 12.0),
        "both {}",
        job.waiting_for_several
    );
    let parts = fitter.1 + welder.1 + job.waiting_for_several;
    assert!(
        (parts - job.waiting_for_resources).abs() < 1e-9,
        "{parts} vs {}",
        job.waiting_for_resources
    );
}

/// A unit walking to a server holds it up for that resource alone.
#[test]
fn walking_counts_for_the_resource_that_walks() {
    let s = spec(
        r#"
format: simulancer/1
name: walk_split
entities: { part: {} }
resources:
  operator: { capacity: 1, walks: { speed: "1 m/s", home: a, distances: { a: { b: "30 m" } } } }
  tool: { capacity: 1 }
sources:
  stock: { creates: part, interarrival: "10 min", when_blocked: drop }
servers:
  a: { process_time: "1 min", needs: { operator: 1 } }
  b: { process_time: "1 min", needs: { operator: 1, tool: 1 } }
queues:
  q1: { from: stock, to: a }
  q2: { from: a, to: b }
  q3: { from: b, to: done }
sinks:
  done: {}
experiment: { replications: 1, run_length: "100 h", seed: 3 }
"#,
    );
    let b = &run(&s).servers[1];
    // Each 10 minutes, the part waits 30 s at b for the operator to walk there.
    assert!(
        (b.waiting_for[0].1 - 30.0 / 600.0).abs() < 1e-3,
        "{:?}",
        b.waiting_for
    );
    assert_eq!(b.waiting_for[1].1, 0.0);
    assert_eq!(b.waiting_for_several, 0.0);
}

/// The shares are of the whole run, however long ago the last wait was: `b`
/// waits an hour for the one operator, and nothing more happens in the
/// other 98 of the run's 100.
#[test]
fn a_wait_long_ago_is_a_share_of_the_whole_run() {
    let s = spec(
        r#"
format: simulancer/1
name: long_ago
entities: { part: {} }
resources:
  operator: { capacity: 1 }
  tool: { capacity: 2 }
sources:
  one: { creates: part, interarrival: "1000 h" }
  two: { creates: part, interarrival: "1000 h" }
servers:
  a: { process_time: "1 h", needs: { operator: 1, tool: 1 } }
  b: { process_time: "1 h", needs: { operator: 1, tool: 1 } }
queues:
  q1: { from: one, to: a }
  q2: { from: two, to: b }
  q3: { from: a, to: done }
  q4: { from: b, to: done }
sinks:
  done: {}
experiment: { replications: 1, run_length: "100 h", seed: 1 }
"#,
    );
    let b = &run(&s).servers[1];
    assert_eq!(b.waiting_for_resources, 0.01);
    assert_eq!(b.waiting_for, [(0, 0.01), (1, 0.0)]);
    assert_eq!(b.waiting_for_several, 0.0);
}

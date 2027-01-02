//! A more urgent part taking a server from one in service (`preempts`).

use simulancer_engine::{NoTrace, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// Every 30 min a routine part starts its 10 min at the machine; an urgent
/// one gets there 5 min later, and takes the machine.
fn clinic(preempt: &str) -> String {
    format!(
        r#"
format: simulancer/1
name: clinic
entities:
  urgent: {{}}
  routine: {{}}
sources:
  routines: {{ creates: routine, interarrival: "30 min" }}
  urgents: {{ creates: urgent, interarrival: "30 min" }}
servers:
  triage: {{ process_time: "5 min" }}
  machine:
    process_time: "10 min"
    input: {{ rule: priority, order: [q_urgent, q_routine] }}
queues:
  q_routine: {{ from: routines, to: machine }}
  to_triage: {{ from: urgents, to: triage }}
  q_urgent: {{ from: triage, to: machine, order: {{ by_type: [urgent, routine] }}{preempt} }}
  out: {{ from: machine, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "10 h", seed: 1 }}
"#
    )
}

/// When the machine finished each of the first two parts, and their types.
fn finished(yaml: &str) -> Vec<(f64, usize)> {
    let s = spec(yaml);
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&s, 1, &mut trace);
    let mut types = std::collections::HashMap::new();
    trace
        .iter()
        .filter_map(|(t, e)| match e {
            TraceEvent::Created { part, entity, .. } => {
                types.insert(*part, *entity);
                None
            }
            TraceEvent::FinishedProcess {
                part, server: 1, ..
            } => Some((t.as_secs_f64(), types[part])),
            _ => None,
        })
        .take(2)
        .collect()
}

#[test]
fn an_urgent_part_takes_the_machine() {
    // Without preemption the urgent part waits for the routine one.
    assert_eq!(finished(&clinic("")), [(600.0, 1), (1200.0, 0)]);
    // With it, the routine part goes back in line with 5 min left...
    assert_eq!(
        finished(&clinic(", preempts: true")),
        [(900.0, 0), (1200.0, 1)]
    );
    // ...or starts over.
    assert_eq!(
        finished(&clinic(", preempts: true, on_preempt: restart")),
        [(900.0, 0), (1500.0, 1)]
    );
}

#[test]
fn preemptions_are_counted_and_nothing_is_lost() {
    let r = simulate(&spec(&clinic(", preempts: true")), 1, &mut NoTrace);
    let machine = &r.servers[1];
    assert_eq!(machine.preempted, 20, "one each half hour for 10 h");
    let t = &r.totals;
    assert_eq!(t.created, t.exited + t.lost + t.consumed + t.in_system);
    // The machine still works 20 min of each 30.
    assert!(
        (machine.busy - 20.0 / 30.0).abs() < 0.01,
        "{}",
        machine.busy
    );
}

/// What the log says is held never passes what there is: a part taken out of
/// service gives back what the machine held for it.
#[test]
fn the_log_has_the_resources_a_preempted_part_gives_back() {
    let yaml = clinic(", preempts: true")
        .replace("  machine:\n", "  machine:\n    needs: { operator: 1 }\n")
        .replace(
            "queues:\n",
            "resources:\n  operator: { capacity: 1 }\nqueues:\n",
        );
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    let r = simulate(&spec(&yaml), 1, &mut trace);
    assert_eq!(r.servers[1].preempted, 20);
    let mut holder = None;
    let mut given_back = 0;
    for (at, e) in &trace {
        match e {
            TraceEvent::ResourceTaken { part, .. } => {
                assert_eq!(holder, None, "one operator, taken twice at {at:?}");
                holder = Some(*part);
            }
            TraceEvent::ResourceReturned { part, .. } => {
                assert_eq!(holder.take(), Some(*part), "at {at:?}");
            }
            TraceEvent::Preempted { .. } => {
                assert_eq!(holder, None, "still held at {at:?}");
                given_back += 1;
            }
            _ => {}
        }
    }
    assert_eq!(given_back, 20);
}

#[test]
fn preemption_errors() {
    let errors = |yaml: &str| match simulancer_model::load_str(yaml) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    let first_in = clinic(", preempts: true").replace(
        ", order: { by_type: [urgent, routine] }",
        ", order: first_in",
    );
    assert!(errors(&first_in).contains("ranks parts"));
    // Patience goes with preemption since #317.
    assert!(simulancer_model::load_str(&clinic(", preempts: true, patience: \"1 h\"")).is_ok());
    assert!(errors(&clinic(", on_preempt: restart")).contains("doesn't preempt"));
}

mod with_patience {
    use simulancer_engine::{SimTime, Spec, TraceEvent, simulate};

    fn spec(yaml: &str) -> Spec {
        match simulancer_model::load_str(yaml) {
            Ok(model) => model.spec,
            Err(err) => panic!("{}", err.render("test.yaml", yaml)),
        }
    }

    /// A doctor; routine patients every 10 min (15 min each), urgent ones
    /// every hour (5 min each) who take the doctor. Everyone waits 30 min at
    /// most, then goes to the walk-in clinic instead.
    const CLINIC: &str = r#"
format: simulancer/1
name: clinic
entities:
  routine: {}
  urgent: {}
sources:
  routine_in: { creates: routine, interarrival: "10 min" }
  urgent_in: { creates: urgent, interarrival: "1 h" }
servers:
  triage: { process_time: "0 s", input: { rule: first_come }, output: { rule: first_available } }
  doctor: { process_time: { routine: "15 min", urgent: "5 min" } }
  clinic: { process_time: "1 min", capacity: 10 }
queues:
  in_routine: { from: routine_in, to: triage }
  in_urgent: { from: urgent_in, to: triage }
  line:
    from: triage
    to: doctor
    order: { highest: "type == urgent" }
    preempts: true
    patience: "30 min"
    on_give_up: elsewhere
  elsewhere: { from: triage, to: clinic }
  out: { from: doctor, to: done }
  out_clinic: { from: clinic, to: done }
sinks:
  done: {}
experiment:
  replications: 1
  run_length: "48 h"
  seed: 1
"#;

    #[test]
    fn a_preempting_queue_can_have_patience_and_send_those_who_give_up_elsewhere() {
        let s = spec(CLINIC);
        let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
        let r = simulate(&s, 1, &mut trace);
        let line = s.conveyors.iter().position(|c| c.name == "line").unwrap();
        let elsewhere = s
            .conveyors
            .iter()
            .position(|c| c.name == "elsewhere")
            .unwrap();
        let mut gave_up = 0;
        let mut preempted = std::collections::HashSet::new();
        for (_, e) in &trace {
            match e {
                TraceEvent::Preempted { part, .. } => {
                    preempted.insert(*part);
                }
                TraceEvent::GaveUp { part, conveyor, to } => {
                    assert_eq!(*conveyor, line);
                    assert_eq!(*to, Some(elsewhere), "the clinic always has room");
                    assert!(!preempted.contains(part), "a part put back doesn't give up");
                    gave_up += 1;
                }
                _ => {}
            }
        }
        // Too many routine patients for one doctor: many give up, none is lost.
        assert!(gave_up > 20, "{gave_up}");
        assert_eq!(r.conveyors[line].gave_up, gave_up);
        assert_eq!(r.totals.lost, 0);
        assert!(r.conveyors[elsewhere].entered >= gave_up);
        // Preempted parts wait again, reported apart; the line's waits are
        // those before service, so none is over the patience.
        assert!(!preempted.is_empty());
        assert!(r.conveyors[line].requeued.count > 0);
        assert!(
            r.conveyors[line].time.max <= 1800.0 + 1e-6,
            "{}",
            r.conveyors[line].time.max
        );
    }

    #[test]
    fn on_give_up_is_checked() {
        let error = |from: &str, to: &str| {
            assert!(CLINIC.contains(from), "test bug: {from}");
            match simulancer_model::load_str(&CLINIC.replacen(from, to, 1)) {
                Ok(_) => panic!("expected an error for {to}"),
                Err(e) => e.diagnostics()[0].message.clone(),
            }
        };
        assert!(
            error("on_give_up: elsewhere", "on_give_up: line").contains("names another connection")
        );
        assert!(error("on_give_up: elsewhere", "on_give_up: out").contains(
            "another connection from `triage`, where the part goes back to choose: `elsewhere`"
        ));
        assert!(
            error("    patience: \"30 min\"\n", "").contains("`on_give_up` goes with `patience`")
        );
    }
}

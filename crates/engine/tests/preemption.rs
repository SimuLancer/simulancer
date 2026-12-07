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
format: simulancer/0.1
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
    assert!(errors(&clinic(", preempts: true, patience: \"1 h\"")).contains("patience"));
    assert!(errors(&clinic(", on_preempt: restart")).contains("doesn't preempt"));
}

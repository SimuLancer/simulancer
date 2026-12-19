//! Process times and patience worked out by a formula over the part
//! (`process_time: "30 s + items * 3 s"`).

use std::collections::HashMap;

use simulancer_engine::{SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// Shoppers with 1 to 20 items; a till scans 3 s an item after 30 s to pay.
/// Express shoppers (5 items or fewer) give up after 2 minutes in line,
/// the others never.
const TILL: &str = r#"
format: simulancer/0.1
name: till
entities:
  shopper: {}
attributes:
  items: { default: 0 }
sources:
  shoppers:
    creates: shopper
    interarrival: "exponential(1 min)"
    sets: { items: "floor(uniform(1, 21))" }
servers:
  till: { process_time: "30 s + items * 3 s" }
queues:
  line: { from: shoppers, to: till, patience: "if(items <= 5, 2 min, 1000 h)" }
  out: { from: till, to: home }
sinks:
  home: {}
experiment:
  replications: 1
  run_length: "50 h"
  seed: 3
"#;

#[test]
fn a_process_time_reads_the_part() {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(TILL), 1, &mut trace);
    let mut items = HashMap::new();
    let mut started = HashMap::new();
    let (mut checked, mut gave_up, mut small_served) = (0, 0, 0);
    for (t, e) in &trace {
        match e {
            TraceEvent::Set { part, value, .. } => {
                items.insert(*part, *value);
            }
            TraceEvent::StartedProcess { part, .. } => {
                started.insert(*part, *t);
            }
            TraceEvent::FinishedProcess { part, .. } => {
                let took = (*t - started[part]).as_secs_f64();
                let n = items[part];
                assert!((1.0..=20.0).contains(&n) && n.fract() == 0.0, "{n}");
                assert!(
                    (took - (30.0 + 3.0 * n)).abs() < 1e-6,
                    "{n} items took {took} s"
                );
                if n <= 5.0 {
                    small_served += 1;
                }
                checked += 1;
            }
            TraceEvent::GaveUp { part, .. } => {
                assert!(items[part] <= 5.0, "only express shoppers give up");
                gave_up += 1;
            }
            _ => {}
        }
    }
    // A till busy 61.5 s a shopper of 60 s: the line grows, and express
    // shoppers give up.
    assert!(checked > 2000, "{checked}");
    assert!(
        gave_up > 100 && small_served > 0,
        "{gave_up} {small_served}"
    );
}

#[test]
fn a_time_formula_is_checked() {
    let errors = |from: &str, to: &str| {
        assert!(TILL.contains(from), "test bug: {from}");
        match simulancer_model::load_str(&TILL.replacen(from, to, 1)) {
            Ok(_) => panic!("expected an error for {to}"),
            Err(e) => e
                .diagnostics()
                .iter()
                .map(|d| d.message.clone())
                .collect::<Vec<_>>()
                .join("\n"),
        }
    };
    let till = "\"30 s + items * 3 s\"";
    assert!(errors(till, "\"30 + items * 3\"").contains("gives a plain number, not a time"));
    assert!(errors(till, "\"30 s + itemz * 3 s\"").contains("`itemz`"));
    assert!(errors(till, "\"items > 3\"").contains("gives a condition, not a time"));
    // A distribution still reads as one, with its own messages.
    assert!(errors(till, "\"exponential(-1 min)\"").contains("exponential"));
    // A negative time counts as zero: no error, nothing goes back in time.
    let r = simulate(
        &spec(&TILL.replacen(till, "\"10 s - items * 1 h\"", 1)),
        1,
        &mut simulancer_engine::NoTrace,
    );
    assert!(r.servers[0].busy < 1e-9);
}

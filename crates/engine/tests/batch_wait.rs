//! Batches that start after a maximum wait (#313).

use simulancer_engine::{SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// An oven for 8, fed one part every `gap`, that waits at most 30 min.
fn oven(gap: &str, extra: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: oven
entities:
  part: {{}}
sources:
  parts: {{ creates: part, interarrival: "{gap}" }}
servers:
  oven: {{ batch: 8, max_wait: "30 min", process_time: "10 min"{extra} }}
queues:
  to_oven: {{ from: parts, to: oven }}
  out: {{ from: oven, to: done }}
sinks:
  done: {{}}
experiment:
  replications: 1
  run_length: "10 h"
  seed: 1
"#
    )
}

/// The sizes of the batches the oven started, with when.
fn batches(yaml: &str) -> Vec<(f64, usize)> {
    let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
    simulate(&spec(yaml), 1, &mut trace);
    let mut out: Vec<(f64, usize)> = Vec::new();
    for (t, e) in &trace {
        if let TraceEvent::StartedProcess { .. } = e {
            let minutes = t.as_secs_f64() / 60.0;
            match out.last_mut() {
                Some((at, n)) if (*at - minutes).abs() < 1e-9 => *n += 1,
                _ => out.push((minutes, 1)),
            }
        }
    }
    out
}

#[test]
fn a_partial_batch_starts_once_its_first_part_has_waited_its_longest() {
    // A part every 12 min from time 0: the batch starts at 30 min with the
    // parts of 0, 12 and 24 min; the next waits from 36 min to 66.
    let b = batches(&oven("12 min", ""));
    assert_eq!(b[..2], [(30.0, 3), (66.0, 3)], "{b:?}");
    assert!(b.iter().all(|&(_, n)| n == 3), "{b:?}");
}

#[test]
fn a_full_batch_starts_at_once() {
    // A part a minute from time 0: full at 7 min, well before the longest wait.
    let b = batches(&oven("1 min", ""));
    assert_eq!(b[0], (7.0, 8), "{b:?}");
    assert!(b.iter().all(|&(_, n)| n == 8), "{b:?}");
}

#[test]
fn a_batch_starts_with_at_least_its_minimum() {
    // A part every 20 min, at least 3: at 30 min (the first part's longest
    // wait) it has 2, so it starts when the third comes, at 40 min.
    let b = batches(&oven("20 min", ", min_batch: 3"));
    assert_eq!(b[..2], [(40.0, 3), (100.0, 3)], "{b:?}");
}

#[test]
fn max_wait_is_checked() {
    let error = |extra: &str| match simulancer_model::load_str(&oven("1 min", extra)) {
        Ok(_) => panic!("expected an error for {extra}"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(error(", min_batch: 9").contains("`min_batch` is from 1 to the batch (8)"));
    assert!(error(", min_batch: 0").contains("`min_batch` is from 1"));
    let no_batch = oven("1 min", "").replace("batch: 8, ", "");
    let message = match simulancer_model::load_str(&no_batch) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.diagnostics()[0].message.clone(),
    };
    assert!(
        message.contains("`max_wait` goes with `batch`"),
        "{message}"
    );
}

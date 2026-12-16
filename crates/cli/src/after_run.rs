//! Mistakes in a model that only its results show (issue #254): a queue in a
//! match that never gets a part, so the match never lets any go on, and a
//! measure followed over time that was undefined, like a division by zero.
//! Said after the run, in the CLI and the report, rather than left to a
//! throughput of 0 or an empty cell.

use simulancer_engine::results::ReplicationResult;
use simulancer_engine::spec::{MeasureKind, Spec};

/// The warnings, as sentences; `duration` writes a time in seconds.
pub fn warnings(
    spec: &Spec,
    results: &[ReplicationResult],
    duration: impl Fn(f64) -> String,
) -> Vec<String> {
    let mut out = Vec::new();
    for m in &spec.matches {
        for &q in &m.queues {
            if results.iter().any(|r| r.conveyors[q].entered > 0) {
                continue;
            }
            let others: Vec<String> = m
                .queues
                .iter()
                .filter(|&&o| o != q)
                .map(|&o| format!("`{}`", spec.conveyors[o].name))
                .collect();
            out.push(format!(
                "queue `{}` never got a part, so its match with {} let none go on: check what feeds it",
                spec.conveyors[q].name,
                others.join(" and ")
            ));
        }
    }
    for (i, measure) in spec.measures.iter().enumerate() {
        let MeasureKind::Track { formula, .. } = &measure.kind else {
            continue;
        };
        let undefined: Vec<(u32, f64)> = results
            .iter()
            .filter_map(|r| {
                r.measures[i]
                    .over_time
                    .undefined_at
                    .map(|t| (r.replication, t))
            })
            .collect();
        let Some(&(replication, at)) = undefined.iter().min_by(|a, b| a.1.total_cmp(&b.1)) else {
            continue;
        };
        out.push(format!(
            "measure `{}` (`{formula}`) was undefined, by a division by zero most likely, in {} of {} replications, first {} into replication {replication}: a replication where that happened after the warm-up has no mean for it",
            measure.name,
            undefined.len(),
            results.len(),
            duration(at),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulancer_engine::simulate;

    fn warned(yaml: &str) -> Vec<String> {
        let model = simulancer_model::load_str(yaml).expect("valid model");
        let spec = &model.spec;
        let results: Vec<_> = (1..=2)
            .map(|r| simulate(spec, r, &mut simulancer_engine::trace::NoTrace))
            .collect();
        warnings(spec, &results, |s| format!("{s} s"))
    }

    /// The orders wait for a press slower than the run: none reach the match.
    const MATCHED: &str = r#"
format: simulancer/0.1
name: match
entities:
  frame: {}
  order: {}
sources:
  frames: { creates: frame, interarrival: "2 min" }
  orders: { creates: order, interarrival: "6 min" }
servers:
  press: { process_time: "100 h" }
queues:
  frames_in: { from: frames, to: frames_out, hold: { match: [orders_in] } }
  orders_q: { from: orders, to: press }
  orders_in: { from: press, to: orders_out }
sinks:
  frames_out: {}
  orders_out: {}
experiment: { replications: 2, run_length: "8 h" }
"#;

    #[test]
    fn a_matched_queue_that_never_gets_a_part() {
        let w = warned(MATCHED);
        assert_eq!(
            w,
            [
                "queue `orders_in` never got a part, so its match with `frames_in` let none go on: check what feeds it"
            ]
        );
    }

    #[test]
    fn a_tracked_division_by_zero() {
        let yaml = r#"
format: simulancer/0.1
name: track
entities:
  part: {}
sources:
  arrivals: { creates: part, interarrival: "10 min" }
servers:
  mill: { process_time: "1 min" }
queues:
  q: { from: arrivals, to: mill }
  out: { from: mill, to: done }
sinks:
  done: {}
measures:
  ratio: { track: "q.parts / mill.parts" }
  fine: { track: "q.parts + mill.parts" }
experiment: { replications: 2, run_length: "8 h" }
"#;
        let w = warned(yaml);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].starts_with("measure `ratio` (`q.parts / mill.parts`) was undefined, by a division by zero most likely, in 2 of 2 replications, first 0 s into replication 1"),
            "{}",
            w[0]
        );
    }
}

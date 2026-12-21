//! Variables and `track` measures over the whole run (#318): each one's
//! mean in equal bins, warm-up included, averaged across replications, for
//! the report's chart. The bins are the warm-up check's.

use serde::Serialize;
use simulancer_engine::ReplicationResult;
use simulancer_engine::spec::{MeasureKind, Spec};

#[derive(Debug, Serialize)]
pub struct OverTime {
    /// Bin width in seconds.
    pub bin: f64,
    pub series: Vec<Series>,
}

#[derive(Debug, Serialize)]
pub struct Series {
    /// `variable` or `measure`.
    pub kind: &'static str,
    pub name: String,
    /// `time` (seconds), `share` (a condition: 0 to 1) or `number`.
    pub unit: &'static str,
    /// Per bin: the mean across the replications where it was defined;
    /// `None` where it never was.
    pub mean: Vec<Option<f64>>,
}

/// The paths of the model's variables and `track` measures; `None` without any.
pub fn collect(spec: &Spec, results: &[ReplicationResult]) -> Option<OverTime> {
    let (bin, bins) = spec.path_bins();
    let average = |path: &dyn Fn(&ReplicationResult) -> &[f64]| -> Vec<Option<f64>> {
        (0..bins)
            .map(|b| {
                let values: Vec<f64> = results
                    .iter()
                    .filter_map(|r| path(r).get(b).copied())
                    .filter(|v| v.is_finite())
                    .collect();
                (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
            })
            .collect()
    };
    let mut series = Vec::new();
    for (i, v) in spec.variables.iter().enumerate() {
        series.push(Series {
            kind: "variable",
            name: v.name.clone(),
            unit: "number",
            mean: average(&|r| &r.variables[i].path),
        });
    }
    for (i, m) in spec.measures.iter().enumerate() {
        if let MeasureKind::Track { time, share, .. } = m.kind {
            series.push(Series {
                kind: "measure",
                name: m.name.clone(),
                unit: if time {
                    "time"
                } else if share {
                    "share"
                } else {
                    "number"
                },
                mean: average(&|r| &r.measures[i].path),
            });
        }
    }
    (!series.is_empty()).then_some(OverTime { bin, series })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulancer_engine::{NoTrace, simulate};

    #[test]
    fn variables_and_tracks_averaged_across_replications() {
        let yaml = r#"
format: simulancer/0.1
name: paths
entities: { part: {} }
variables: { made: 0 }
sources:
  door: { creates: part, interarrival: "exponential(1 min)" }
servers:
  stamp: { process_time: "30 s", sets: { made: "made + 1" } }
queues:
  q: { from: door, to: stamp }
  out: { from: stamp, to: done }
sinks:
  done: {}
measures:
  busy_share: { track: "stamp.busy == 1" }
  per_part: { record: "made", at: done }
experiment: { replications: 3, run_length: "10 h", seed: 1 }
"#;
        let spec = simulancer_model::load_str(yaml).unwrap().spec;
        let results: Vec<_> = (1..=3).map(|r| simulate(&spec, r, &mut NoTrace)).collect();
        let o = collect(&spec, &results).unwrap();
        assert_eq!(o.bin, 300.0);
        // The variable and the track measure, not the record.
        let names: Vec<_> = o
            .series
            .iter()
            .map(|s| (s.kind, s.name.as_str(), s.unit))
            .collect();
        assert_eq!(
            names,
            [
                ("variable", "made", "number"),
                ("measure", "busy_share", "share")
            ]
        );
        // Each bin is the mean of the replications' bins.
        for b in [0, 60, 119] {
            let made: f64 = results.iter().map(|r| r.variables[0].path[b]).sum::<f64>() / 3.0;
            assert!((o.series[0].mean[b].unwrap() - made).abs() < 1e-9);
        }
        // Nothing to draw without variables or tracks.
        let plain = yaml
            .replace("variables: { made: 0 }\n", "")
            .replace(", sets: { made: \"made + 1\" }", "")
            .replace("  busy_share: { track: \"stamp.busy == 1\" }\n", "")
            .replace("record: \"made\"", "record: \"1\"");
        let spec = simulancer_model::load_str(&plain).unwrap().spec;
        let results = vec![simulate(&spec, 1, &mut NoTrace)];
        assert!(collect(&spec, &results).is_none());
    }
}

//! How much the observed data's sample size adds to the results' uncertainty
//! (`experiment.input_uncertainty`). The data files are resampled with
//! replacement B times; each resample runs the experiment's R replications
//! (independent of the main run's and of each other's). The spread of the
//! resamples' means beyond what simulation noise explains is the input's
//! variance (Song and Nelson's decomposition, with Barton and Schruben's
//! bootstrap):
//!
//! Var(mean of resample b) = σ²_input + σ²_sim / R, so
//! σ²_input = max(0, S²(means) − mean(S²_within) / R).
//!
//! The interval with the input's uncertainty widens the run's own by it:
//! half-width² = (simulation half-width)² + (t · σ_input)², t at B − 1 degrees
//! of freedom.

use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use simulancer_engine::stats::{Summary, t_quantile};
use simulancer_engine::{NoTrace, Spec, parallel_replications, simulate};
use simulancer_model::Model;

use crate::measures::{self, Measure};

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub object_type: &'static str,
    pub object: String,
    pub measure: String,
    /// Half-widths of the 95% interval: the run's own, and with the input's
    /// uncertainty; the input's standard deviation; its share of the
    /// variance of the mean.
    pub simulation_half_width: f64,
    pub input_sd: f64,
    pub half_width: f64,
    pub input_share: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InputUncertainty {
    pub resamples: u32,
    pub replications: u32,
    pub rows: Vec<Row>,
}

/// Runs the resamples (`resampled(b)` is the model's spec with its data
/// resampled for b, 1-based) and works out each measure's input share.
pub fn assess(
    model: &Model,
    spec: &Spec,
    main: &[(Measure, Summary)],
    resamples: u32,
    resampled: &dyn Fn(u32) -> Result<Spec, String>,
    threads: usize,
    progress: Option<&AtomicU32>,
) -> Result<InputUncertainty, String> {
    let r = spec.experiment.replications;
    // Per resample, each measure's mean and variance over its replications.
    let mut per_resample: Vec<Vec<(f64, f64)>> = Vec::new();
    for b in 1..=resamples {
        let mut spec_b = resampled(b)?;
        spec_b.experiment.replications = r;
        let results = parallel_replications(r, threads, |k| {
            // Replications no other resample (or the main run) uses.
            let result = simulate(&spec_b, b * r + k, &mut NoTrace);
            if let Some(p) = progress {
                p.fetch_add(1, Ordering::Relaxed);
            }
            result
        });
        let measures = measures::collect(&spec_b, &model.outputs, &results);
        per_resample.push(
            main.iter()
                .map(|(m, _)| {
                    measures
                        .iter()
                        .find(|x| {
                            x.object_type == m.object_type
                                && x.object == m.object
                                && x.name == m.name
                        })
                        .map_or((f64::NAN, f64::NAN), |x| {
                            let s = Summary::of(&x.values, 0.95);
                            (s.mean, s.sd * s.sd)
                        })
                })
                .collect(),
        );
    }
    let t = t_quantile(0.975, f64::from(resamples - 1));
    let rows = main
        .iter()
        .enumerate()
        .filter_map(|(i, (m, summary))| {
            let pairs: Vec<(f64, f64)> = per_resample
                .iter()
                .map(|p| p[i])
                .filter(|(mean, var)| mean.is_finite() && var.is_finite())
                .collect();
            if pairs.len() < 2 || !summary.half_width.is_finite() {
                return None;
            }
            let n = pairs.len() as f64;
            let grand = pairs.iter().map(|p| p.0).sum::<f64>() / n;
            let between = pairs.iter().map(|p| (p.0 - grand).powi(2)).sum::<f64>() / (n - 1.0);
            let within = pairs.iter().map(|p| p.1).sum::<f64>() / n;
            let input_var = (between - within / f64::from(r)).max(0.0);
            let sim_var = summary.sd * summary.sd / summary.n.max(1) as f64;
            let half = (summary.half_width.powi(2) + (t * input_var.sqrt()).powi(2)).sqrt();
            Some(Row {
                object_type: m.object_type,
                object: m.object.clone(),
                measure: m.name.clone(),
                simulation_half_width: summary.half_width,
                input_sd: input_var.sqrt(),
                half_width: half,
                input_share: if input_var + sim_var > 0.0 {
                    input_var / (input_var + sim_var)
                } else {
                    0.0
                },
            })
        })
        .collect();
    Ok(InputUncertainty {
        resamples,
        replications: r,
        rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{MemData, resampled};

    /// A desk serving from observed times, `n` of them spread from 30 to 90 s.
    fn share(n: usize) -> f64 {
        share_of(n, "empirical(file: data/service.csv, unit: s)")
    }

    fn share_of(n: usize, service: &str) -> f64 {
        let values: String = (0..n)
            .map(|i| format!("{}\n", 30.0 + 60.0 * i as f64 / (n - 1) as f64))
            .collect();
        let data = vec![("data/service.csv".to_string(), format!("seconds\n{values}"))];
        let source = &r#"
format: simulancer/0.1
name: desk
entities: { customer: {} }
sources:
  door: { creates: customer, interarrival: "exponential(2 min)" }
servers:
  desk: { process_time: "SERVICE" }
queues:
  line: { from: door, to: desk }
  out: { from: desk, to: exit }
sinks:
  exit: {}
experiment: { replications: 10, warmup: "2 h", run_length: "40 h", seed: 5, input_uncertainty: { resamples: 12 } }
"#
        .replace("SERVICE", service);
        let mem = MemData(&data);
        let model = simulancer_model::load_with_data(source, &mem).unwrap();
        let spec = &model.spec;
        let results: Vec<_> = (1..=10).map(|r| simulate(spec, r, &mut NoTrace)).collect();
        let main: Vec<_> = measures::collect(spec, &model.outputs, &results)
            .into_iter()
            .map(|m| {
                let s = Summary::of(&m.values, 0.95);
                (m, s)
            })
            .collect();
        let u = assess(
            &model,
            spec,
            &main,
            12,
            &|b| resampled(source, &mem, b),
            2,
            None,
        )
        .unwrap();
        assert_eq!((u.resamples, u.replications), (12, 10));
        let row = u
            .rows
            .iter()
            .find(|r| r.object == "line" && r.measure == "waiting time")
            .unwrap();
        assert!(row.half_width >= row.simulation_half_width);
        row.input_share
    }

    #[test]
    fn little_data_adds_more_uncertainty_than_much() {
        let (few, many) = (share(5), share(400));
        assert!(few > many, "{few} vs {many}");
        assert!(many < 0.5, "{many}");
    }

    #[test]
    fn a_distribution_fitted_when_the_model_loads_is_refitted_on_each_resample() {
        // (#324) Fitted once, it would add nothing; refitted, few values
        // leave its parameters uncertain.
        let fitted = "gamma(fit: data/service.csv, unit: s)";
        let (few, many) = (share_of(5, fitted), share_of(400, fitted));
        assert!(few > many && few > 0.2, "{few} vs {many}");
    }
}

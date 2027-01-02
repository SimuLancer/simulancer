//! Calibration (`simulancer calibrate`): the values of some numbers in a
//! model, within limits, that make its results closest to what the real
//! system did (`observed:`). The distance is the sum of the observed
//! results' squared relative errors (model mean − observed mean, over the
//! observed mean), every candidate run on the same random numbers so
//! differences between candidates aren't noise. The search is a pattern
//! search: from the current values, it tries each number a step up and
//! down, moves to the best that's closer, and halves the step when none is,
//! until the step is a 64th of the range or the runs run out.

use serde_json::{Map, Value};
use simulancer_engine::Limits;
use simulancer_engine::stats::Summary;
use simulancer_model::DataFiles;

use crate::checks::observed;
use crate::results::measures;
use crate::results::output::CONFIDENCE;

/// A number to calibrate: where it is in the model, its limits, and the
/// unit it's written in (`"4 min"`), if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Parameter {
    pub path: String,
    pub low: f64,
    pub high: f64,
    pub unit: Option<String>,
}

impl Parameter {
    /// `servers.mill.failures.0.downtime=4 min..20 min`.
    pub fn parse(text: &str) -> Result<Parameter, String> {
        let (path, range) = text
            .split_once('=')
            .ok_or_else(|| format!("`{text}`: write path=low..high, like `servers.mill.failures.0.downtime=4 min..20 min`"))?;
        let (low, high) = range
            .split_once("..")
            .ok_or_else(|| format!("`{text}`: the range is low..high"))?;
        let (low, lu) = number(low)?;
        let (high, hu) = number(high)?;
        if lu != hu {
            return Err(format!("`{text}`: both limits need the same unit"));
        }
        if low.is_nan() || high.is_nan() || low >= high {
            return Err(format!(
                "`{text}`: the low limit must be below the high one"
            ));
        }
        Ok(Parameter {
            path: path.trim().to_string(),
            low,
            high,
            unit: lu,
        })
    }

    fn value(&self, x: f64) -> Value {
        let x = (x * 1e9).round() / 1e9;
        match &self.unit {
            Some(u) => Value::String(format!("{x} {u}")),
            None => serde_json::json!(x),
        }
    }

    pub fn text(&self, x: f64) -> String {
        match self.value(x) {
            Value::String(s) => s,
            v => v.to_string(),
        }
    }
}

/// `4 min` -> (4, Some("min")); `12` -> (12, None).
fn number(text: &str) -> Result<(f64, Option<String>), String> {
    let text = text.trim();
    let (n, unit) = match text.split_once(char::is_whitespace) {
        Some((n, u)) => (n, Some(u.trim().to_string())),
        None => (text, None),
    };
    let n: f64 = n
        .parse()
        .map_err(|_| format!("`{text}` isn't a number, or a number and a unit"))?;
    Ok((n, unit))
}

/// The value at `path` of a model tree, read as a number in the
/// parameter's unit (None when it isn't one).
fn current(tree: &Value, p: &Parameter) -> Option<f64> {
    let mut at = tree;
    for key in p.path.split('.') {
        at = match at {
            Value::Object(m) => m.get(key)?,
            Value::Array(a) => a.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    match at {
        Value::Number(n) if p.unit.is_none() => n.as_f64(),
        Value::String(s) => match number(s).ok()? {
            (n, u) if u == p.unit => Some(n),
            _ => None,
        },
        _ => None,
    }
}

/// One observed result, before and after.
#[derive(Debug, Clone)]
pub struct Compared {
    pub before: observed::Outcome,
    pub after: observed::Outcome,
}

#[derive(Debug, Clone)]
pub struct Calibration {
    pub start: Vec<f64>,
    pub values: Vec<f64>,
    pub distance_before: f64,
    pub distance: f64,
    pub runs: usize,
    pub observed: Vec<Compared>,
    /// The changes that give the calibrated values, for a scenario file.
    pub changes: Map<String, Value>,
}

/// Most candidates tried.
const MOST_RUNS: usize = 80;

pub fn calibrate(
    source: &str,
    data: &dyn DataFiles,
    params: &[Parameter],
    replications: Option<u32>,
    threads: usize,
    limits: &Limits,
) -> Result<Calibration, String> {
    if params.is_empty() {
        return Err("name at least one number to calibrate (--vary)".into());
    }
    let base =
        simulancer_model::load_with_data(source, data).map_err(|e| e.render("model", source))?;
    if base.observations.is_empty() {
        return Err("the model has no `observed:` values to calibrate against".into());
    }
    if base.observations.iter().all(|o| o.holdout) {
        return Err(
            "every `observed:` value is held out (`holdout: true`): leave some to calibrate against"
                .into(),
        );
    }
    let tree = simulancer_model::to_tree(source).map_err(|e| e.render("model", source))?;
    let start: Vec<f64> = params
        .iter()
        .map(|p| {
            current(&tree, p)
                .map(|x| x.clamp(p.low, p.high))
                .ok_or_else(|| {
                    format!(
                        "`{}` isn't a number{} in the model",
                        p.path,
                        p.unit
                            .as_ref()
                            .map(|u| format!(" in {u}"))
                            .unwrap_or_default()
                    )
                })
        })
        .collect::<Result<_, _>>()?;
    let changes_for = |x: &[f64]| -> Map<String, Value> {
        params
            .iter()
            .zip(x)
            .map(|(p, &v)| (p.path.clone(), p.value(v)))
            .collect()
    };
    // Runs the model with these values: its outcomes against `observed`, and the distance.
    let evaluate = |x: &[f64]| -> Result<(f64, Vec<observed::Outcome>), String> {
        let scenario_text = format!(
            "format: simulancer-scenario/1\nname: calibration\nbase: model.yaml\nchanges: {}\n",
            Value::Object(changes_for(x))
        );
        let scenario = simulancer_model::parse_scenario(&scenario_text)
            .map_err(|e| e.render("calibration", &scenario_text))?;
        let model = simulancer_model::load_scenario_with_data(&scenario, source, data)
            .map_err(|e| format!("with {}: {e:?}", describe(params, x)))?;
        let mut spec = model.spec.clone();
        if let Some(r) = replications {
            spec.experiment.replications = r;
        }
        let n = spec.experiment.replications;
        let results = crate::runner::replicate(&spec, n, 0, threads, limits, None)
            .map_err(|e| format!("with {}: {e}", describe(params, x)))?;
        let measures: Vec<_> = measures::collect(&spec, &model.outputs, &results)
            .into_iter()
            .map(|m| {
                let s = Summary::of(&m.values, CONFIDENCE);
                (m, s)
            })
            .collect();
        let resolved = observed::resolve(&model).map_err(|p| p.join("\n"))?;
        let outcomes = observed::compare(&resolved, &measures);
        // Held-out values are only compared, after (#324).
        let distance = outcomes
            .iter()
            .filter(|o| !o.holdout)
            .map(|o| match o.model_mean {
                Some(m) if o.observed_mean != 0.0 => {
                    ((m - o.observed_mean) / o.observed_mean).powi(2)
                }
                Some(m) => m * m,
                None => f64::INFINITY,
            })
            .sum::<f64>();
        Ok((distance, outcomes))
    };
    let (distance_before, before) = evaluate(&start)?;
    let mut runs = 1;
    let mut at = start.clone();
    let (mut best, mut outcomes) = (distance_before, before.clone());
    let mut steps: Vec<f64> = params.iter().map(|p| (p.high - p.low) / 4.0).collect();
    'search: while params
        .iter()
        .zip(&steps)
        .any(|(p, s)| *s > (p.high - p.low) / 64.0)
    {
        let mut moved = false;
        for i in 0..params.len() {
            for dir in [1.0, -1.0] {
                let mut x = at.clone();
                x[i] = (x[i] + dir * steps[i]).clamp(params[i].low, params[i].high);
                if x[i] == at[i] {
                    continue;
                }
                if runs >= MOST_RUNS {
                    break 'search;
                }
                runs += 1;
                let (d, o) = evaluate(&x)?;
                if d < best {
                    (best, outcomes, at) = (d, o, x);
                    moved = true;
                    break;
                }
            }
        }
        if !moved {
            steps.iter_mut().for_each(|s| *s /= 2.0);
        }
    }
    Ok(Calibration {
        changes: changes_for(&at),
        start,
        values: at,
        distance_before,
        distance: best,
        runs,
        observed: before
            .into_iter()
            .zip(outcomes)
            .map(|(before, after)| Compared { before, after })
            .collect(),
    })
}

fn describe(params: &[Parameter], x: &[f64]) -> String {
    params
        .iter()
        .zip(x)
        .map(|(p, &v)| format!("{} = {}", p.path, p.text(v)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulancer_engine::{NoTrace, simulate};

    #[test]
    fn reads_parameters() {
        let p = Parameter::parse("servers.mill.failures.0.downtime=4 min..20 min").unwrap();
        assert_eq!(
            (p.path.as_str(), p.low, p.high, p.unit.as_deref()),
            ("servers.mill.failures.0.downtime", 4.0, 20.0, Some("min"))
        );
        assert_eq!(p.text(7.5), "7.5 min");
        assert!(
            Parameter::parse("resources.operator.capacity=1..4")
                .unwrap()
                .unit
                .is_none()
        );
        assert!(Parameter::parse("x=4 min..20 s").is_err());
        assert!(Parameter::parse("x=9..3").is_err());
        assert!(Parameter::parse("x").is_err());
    }

    #[test]
    fn finds_the_value_the_real_system_shows() {
        // The machine's true process time is 48 s (75 parts an hour if it
        // were always fed); the model starts at 30 s, and the observed time in
        // system is what 48 s gives.
        let model = |t: &str, observed: &str| {
            format!(
                r#"
format: simulancer/1
name: line
entities: {{ part: {{}} }}
sources:
  arrivals: {{ creates: part, interarrival: "exponential(1 min)" }}
servers:
  machine: {{ process_time: "{t}" }}
queues:
  q: {{ from: arrivals, to: machine }}
  out: {{ from: machine, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 10, warmup: "2 h", run_length: "40 h", seed: 7 }}
{observed}"#
            )
        };
        // What the model says with 48 s: the "real system".
        let truth = simulancer_model::load_str(&model("exponential(48 s)", "")).unwrap();
        let results: Vec<_> = (1..=10)
            .map(|r| simulate(&truth.spec, r, &mut NoTrace))
            .collect();
        let tis = measures::collect(&truth.spec, &truth.outputs, &results)
            .into_iter()
            .find(|m| m.object == "done" && m.name == "time in system")
            .map(|m| Summary::of(&m.values, CONFIDENCE).mean)
            .unwrap();
        let observed = format!(
            "observed:\n  - {{ object: done, measure: time in system, value: \"{tis} s\" }}\n"
        );
        // A constant time stands in for the mean: calibrate it.
        let source = model("30 s", &observed);
        let p = Parameter::parse("servers.machine.process_time=10 s..58 s").unwrap();
        let c = calibrate(
            &source,
            &simulancer_model::NoDataFiles,
            &[p],
            None,
            2,
            &Limits::default(),
        )
        .unwrap();
        assert!(c.distance < c.distance_before, "{c:?}");
        assert!(c.values[0] > 35.0, "moved toward the truth: {:?}", c.values);
        assert!(c.runs <= MOST_RUNS);
        assert_eq!(c.changes.len(), 1);

        // (#324) The mean of a distribution, through a variable it reads;
        // a held-out value counts only after.
        let source = model("exponential(mean_time s)", &observed)
            .replace("entities:", "variables: { mean_time: 30 }\nentities:")
            + "  - { object: done, measure: time in system, value: \"1 s\", holdout: true }\n";
        let p = Parameter::parse("variables.mean_time=10..58").unwrap();
        let c = calibrate(
            &source,
            &simulancer_model::NoDataFiles,
            &[p],
            None,
            2,
            &Limits::default(),
        )
        .unwrap();
        assert!(c.values[0] > 35.0, "moved toward the truth: {:?}", c.values);
        // The held-out 1 s, far off, didn't pull it down; it's reported.
        let held: Vec<_> = c.observed.iter().filter(|o| o.after.holdout).collect();
        assert_eq!(held.len(), 1);
        assert_eq!(held[0].after.verdict, "off");
        assert!(held[0].after.text.contains("(held out)"));
        let only_held = source.replace(
            &format!("value: \"{tis} s\" }}"),
            &format!("value: \"{tis} s\", holdout: true }}"),
        );
        let p = Parameter::parse("variables.mean_time=10..58").unwrap();
        let error = calibrate(
            &only_held,
            &simulancer_model::NoDataFiles,
            &[p],
            None,
            2,
            &Limits::default(),
        )
        .unwrap_err();
        assert!(
            error.contains("every `observed:` value is held out"),
            "{error}"
        );
    }
}

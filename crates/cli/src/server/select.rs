//! Finding the best of several alternatives, in stages of comparisons.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::projects::decisions::Better;

use super::AppState;
use super::access::Viewer;
use super::comparisons::ComparisonJob;
use super::errors::error;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SelectRequest {
    /// A finished comparison: this stage's runs.
    comparison: String,
    /// The key result to find the best of, by its label.
    result: String,
    /// The alternatives still in the running, by name ("Current setup" for
    /// the current one); all of the comparison's when absent.
    candidates: Option<Vec<String>>,
    /// The first stage's replications, and how many alternatives started.
    first: usize,
    alternatives: usize,
    /// The smallest difference that matters, in the result's unit; or
    /// `share`, a share of the best mean at this stage (for the first stage,
    /// whose answer says the difference to use from then on).
    difference: Option<f64>,
    share: Option<f64>,
    /// Only alternatives whose other key result meets a target count.
    constraint: Option<SelectConstraint>,
}

/// A key result an alternative must keep at least or at most at a value
/// (written as for `expect:`: `60`, `30 min`, `85%`).
#[derive(Deserialize)]
struct SelectConstraint {
    result: String,
    at_least: Option<String>,
    at_most: Option<String>,
}

/// Most replications a selection may ask for.
const SELECT_LIMIT: u32 = 2000;

/// One stage of selecting the best alternative (Kim and Nelson's procedure,
/// see `kn.rs`): which are still in the running after a comparison, and how
/// many replications the next stage needs. The page runs the stages as
/// ordinary comparisons.
pub(super) async fn select_step(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(request): Json<SelectRequest>,
) -> Response {
    let Some(comparison) = state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .iter()
        .find(|c| c.id == request.comparison && viewer.may(&c.project).simulation)
        .cloned()
    else {
        return error(
            StatusCode::NOT_FOUND,
            format!("no comparison `{}`", request.comparison),
        );
    };
    let Some(spec) = comparison
        .exposed
        .results
        .iter()
        .find(|r| r.label == request.result)
    else {
        return error(
            StatusCode::BAD_REQUEST,
            format!("this version has no key result `{}`", request.result),
        );
    };
    let sign = match spec.better {
        Better::Higher => 1.0,
        Better::Lower => -1.0,
        Better::Neither => {
            return error(
                StatusCode::BAD_REQUEST,
                format!(
                    "`{}` has no better direction (higher or lower), so there's no best",
                    spec.label
                ),
            );
        }
    };
    let names: Vec<String> = comparison.items.iter().map(|i| i.name.clone()).collect();
    let values: Vec<Vec<f64>> = {
        let jobs = state.jobs.lock().expect("jobs lock");
        let mut values = Vec::new();
        for item in &comparison.items {
            let Some(measures) = jobs
                .iter()
                .find(|j| j.id == item.run)
                .and_then(|j| j.measures.clone())
            else {
                return error(
                    StatusCode::CONFLICT,
                    "the comparison isn't finished: select once every run is done",
                );
            };
            values.push(
                measures
                    .iter()
                    .find(|m| m.object == spec.object && m.name == spec.measure)
                    .map(|m| m.values.clone())
                    .unwrap_or_default(),
            );
        }
        values
    };
    let candidates: Vec<usize> = match &request.candidates {
        None => (0..names.len()).collect(),
        Some(list) => {
            let mut out = Vec::new();
            for name in list {
                match names.iter().position(|n| n == name) {
                    Some(i) => out.push(i),
                    None => {
                        return error(
                            StatusCode::BAD_REQUEST,
                            format!("the comparison has no alternative `{name}`"),
                        );
                    }
                }
            }
            out
        }
    };
    let r = candidates
        .iter()
        .map(|&i| values[i].len())
        .min()
        .unwrap_or(0);
    let delta = match (request.difference, request.share) {
        (Some(d), None) => d,
        (None, Some(share)) if share > 0.0 => {
            let best = candidates
                .iter()
                .map(|&i| sign * values[i][..r].iter().sum::<f64>() / r.max(1) as f64)
                .fold(f64::NEG_INFINITY, f64::max);
            share * best.abs()
        }
        _ => {
            return error(
                StatusCode::BAD_REQUEST,
                "give the smallest difference that matters: `difference`, or `share` of the best",
            );
        }
    };
    let setup = crate::compare::kn::Setup {
        n0: request.first,
        k0: request.alternatives,
        sign,
        delta,
        alpha: 0.05,
        limit: SELECT_LIMIT,
    };
    // With a constraint: whether each alternative meets it (None: not known
    // yet), from its interval at this stage.
    let meets: Vec<Option<bool>> = match &request.constraint {
        None => vec![Some(true); names.len()],
        Some(c) => match constraint_check(&state, &comparison, c, r, request.alternatives) {
            Ok(meets) => meets,
            Err(message) => return error(StatusCode::BAD_REQUEST, message),
        },
    };
    let candidates: Vec<usize> = candidates
        .into_iter()
        .filter(|&i| meets[i] != Some(false))
        .collect();
    let dropped: Vec<&str> = request
        .candidates
        .iter()
        .flatten()
        .filter(|n| {
            names
                .iter()
                .position(|x| x == *n)
                .is_some_and(|i| meets[i] == Some(false))
        })
        .map(String::as_str)
        .collect();
    if candidates.is_empty() {
        return Json(json!({
            "survivors": [],
            "dropped": dropped,
            "next": null,
            "replications": r,
            "difference": delta,
            "limited": false,
            "unit": spec.unit.file_name(),
        }))
        .into_response();
    }
    match crate::compare::kn::step_with(&values, &candidates, setup, &|i| meets[i] == Some(true)) {
        Ok(step) => {
            let mean = |i: usize| values[i][..r].iter().sum::<f64>() / r as f64;
            Json(json!({
                "survivors": step.survivors.iter().map(|&i| json!({ "name": names[i], "mean": mean(i), "meets": meets[i] })).collect::<Vec<_>>(),
                "dropped": dropped,
                "next": step.next,
                "replications": r,
                "most": step.most,
                "difference": delta,
                "limited": step.next.is_none() && (step.survivors.len() > 1 || step.survivors.first().is_some_and(|&i| meets[i].is_none())),
                "unit": spec.unit.file_name(),
            }))
            .into_response()
        }
        Err(e) => error(StatusCode::UNPROCESSABLE_ENTITY, e),
    }
}

/// Whether each of a comparison's alternatives meets a constraint on a key
/// result, over its first `r` replications: yes when its one-sided interval
/// is wholly on the right side of the target, no when wholly on the wrong
/// side, unknown otherwise. Each at 1 − 0.05 / `alternatives` (Bonferroni),
/// so the answer for all of them together holds with 95% confidence.
fn constraint_check(
    state: &AppState,
    comparison: &ComparisonJob,
    c: &SelectConstraint,
    r: usize,
    alternatives: usize,
) -> Result<Vec<Option<bool>>, String> {
    let Some(spec) = comparison
        .exposed
        .results
        .iter()
        .find(|x| x.label == c.result)
    else {
        return Err(format!("this version has no key result `{}`", c.result));
    };
    let (text, at_least) = match (&c.at_least, &c.at_most) {
        (Some(t), None) => (t, true),
        (None, Some(t)) => (t, false),
        _ => return Err("a constraint has `at_least` or `at_most`, one of them".into()),
    };
    let target = crate::checks::expect::read_value(spec.unit, &simulancer_model::read_limit(text))
        .map_err(|wanted| format!("the target for `{}` is {wanted}, not `{text}`", c.result))?;
    let jobs = state.jobs.lock().expect("jobs lock");
    let alpha = 0.05 / alternatives.max(1) as f64;
    let mut out = Vec::new();
    for item in &comparison.items {
        let values: Vec<f64> = jobs
            .iter()
            .find(|j| j.id == item.run)
            .and_then(|j| j.measures.clone())
            .and_then(|m| {
                m.iter()
                    .find(|m| m.object == spec.object && m.name == spec.measure)
                    .map(|m| m.values.iter().take(r).copied().collect())
            })
            .unwrap_or_default();
        let n = values.len();
        if n < 2 || values.iter().any(|v| !v.is_finite()) {
            out.push(None);
            continue;
        }
        let mean = values.iter().sum::<f64>() / n as f64;
        let sd = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt();
        let half = simulancer_engine::stats::t_quantile(1.0 - alpha, (n - 1) as f64) * sd
            / (n as f64).sqrt();
        let (low, high) = (mean - half, mean + half);
        out.push(if at_least {
            if low >= target {
                Some(true)
            } else if high < target {
                Some(false)
            } else {
                None
            }
        } else if high <= target {
            Some(true)
        } else if low > target {
            Some(false)
        } else {
            None
        });
    }
    Ok(out)
}

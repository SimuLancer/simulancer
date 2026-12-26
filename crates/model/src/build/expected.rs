//! What results are checked against: `expect:` and `observed:`.

use crate::diagnostic::{Diagnostic, Position};
use crate::raw::{RawModel, Scalar};
use crate::units::{DefaultUnits, Dimension, parse_quantity};

/// The `expect:` list, read into bounds; checked against the measures after a run.
pub(super) fn expectations(
    raw: &RawModel,
    defaults: &DefaultUnits,
) -> (Vec<crate::Expectation>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for item in &raw.expect {
        let e = &item.value;
        let line = Position::from_location(&item.referenced).map(|p| p.line);
        let mut problem = |message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&item.referenced),
                message,
            })
        };
        if e.at_least.is_none() && e.at_most.is_none() {
            problem(format!(
                "the expectation on `{}` {} needs `at_least`, `at_most` or both",
                e.object, e.measure
            ));
            continue;
        }
        let whole_interval = match e.check.as_deref() {
            None | Some("mean") => false,
            Some("interval") => true,
            Some(other) => {
                problem(format!(
                    "`check` is `mean` (the mean must be in range) or `interval` (the whole 95% interval must be), got `{other}`"
                ));
                continue;
            }
        };
        let bound = |s: &Scalar| read_bound(s, defaults);
        out.push(crate::Expectation {
            label: e.label.clone(),
            object: e.object.clone(),
            measure: e.measure.clone(),
            at_least: e.at_least.as_ref().map(bound),
            at_most: e.at_most.as_ref().map(bound),
            whole_interval,
            line,
        });
    }
    (out, diagnostics)
}

pub(crate) fn read_limit(text: &str) -> crate::Bound {
    read_bound(&Scalar::Text(text.to_string()), &DefaultUnits::default())
}

/// A limit or an observed value as written, with every reading it allows.
fn read_bound(s: &Scalar, defaults: &DefaultUnits) -> crate::Bound {
    match s {
        Scalar::Number(n) => crate::Bound {
            text: n.to_string(),
            number: Some(*n),
            seconds: parse_quantity(&n.to_string(), Dimension::Time, defaults).ok(),
            share: None,
        },
        Scalar::Text(t) => {
            let t = t.trim();
            crate::Bound {
                text: t.to_string(),
                number: t.parse::<f64>().ok().filter(|v| v.is_finite()),
                seconds: parse_quantity(t, Dimension::Time, defaults).ok(),
                share: t
                    .strip_suffix('%')
                    .and_then(|n| n.trim().parse::<f64>().ok())
                    .map(|n| n / 100.0),
            }
        }
    }
}

/// The `observed:` list: values of the real system, one per period.
pub(super) fn observations(
    raw: &RawModel,
    defaults: &DefaultUnits,
) -> (Vec<crate::Observation>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for item in &raw.observed {
        let o = &item.value;
        let mut problem = |message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&item.referenced),
                message,
            })
        };
        let values: Vec<crate::Bound> = match (&o.value, &o.values) {
            (Some(v), None) => vec![read_bound(v, defaults)],
            (None, Some(vs)) if !vs.is_empty() => {
                vs.iter().map(|v| read_bound(v, defaults)).collect()
            }
            (Some(_), Some(_)) => {
                problem(format!(
                    "the observation of `{}` {} has both `value` and `values`: give one",
                    o.object, o.measure
                ));
                continue;
            }
            _ => {
                problem(format!(
                    "the observation of `{}` {} needs `value` (one period) or `values` (one per period)",
                    o.object, o.measure
                ));
                continue;
            }
        };
        let close_within = match &o.close_within {
            None => None,
            Some(t) => match t
                .trim()
                .strip_suffix('%')
                .and_then(|n| n.trim().parse::<f64>().ok())
                .filter(|n| *n > 0.0 && *n < 100.0)
            {
                Some(n) => Some(n / 100.0),
                None => {
                    problem(format!(
                        "`close_within` is a percentage between 0% and 100%, like `10%`, got `{t}`"
                    ));
                    continue;
                }
            },
        };
        out.push(crate::Observation {
            label: o.label.clone(),
            object: o.object.clone(),
            measure: o.measure.clone(),
            values,
            source: o.source.clone(),
            close_within,
            holdout: o.holdout,
            line: Position::from_location(&item.referenced).map(|p| p.line),
        });
    }
    (out, diagnostics)
}

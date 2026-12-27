//! What formulas can name and `sets` can change: attributes, variables and
//! signals.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{Attribute, Expr, MAX_ATTRIBUTES, SetTarget, Variable};

use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel, Scalar};
use crate::units::{DefaultUnits, Dimension, parse_quantity};

use super::{Builder, Links};

impl Builder<'_> {
    /// The model's attributes, and what kind each is. They have their own
    /// namespace: only formulas and `sets` name them.
    pub(super) fn attributes<'r>(
        &mut self,
        raw: &'r RawModel,
    ) -> (Vec<Attribute>, Vec<(&'r str, FormulaKind)>) {
        let mut attributes = Vec::new();
        let mut kinds: Vec<(&str, FormulaKind)> = Vec::new();
        for (i, (name, a)) in raw.attributes.0.iter().enumerate() {
            self.check_name(name);
            if let Some(message) = formula::reserved(&name.value) {
                self.error(name, message);
            }
            if i == MAX_ATTRIBUTES {
                self.error(
                    name,
                    format!("a model can have at most {MAX_ATTRIBUTES} attributes"),
                );
            }
            let default = match &a.default.value {
                Scalar::Number(n) if n.is_finite() => Some((*n, FormulaKind::Number)),
                Scalar::Text(t) => parse_quantity(t, Dimension::Time, &DefaultUnits::default())
                    .map(|v| (v, FormulaKind::Time))
                    .ok()
                    .or_else(|| {
                        t.trim()
                            .parse::<f64>()
                            .ok()
                            .filter(|v| v.is_finite())
                            .map(|v| (v, FormulaKind::Number))
                    }),
                Scalar::Number(_) => None,
            };
            match default {
                Some((value, kind)) => {
                    attributes.push(Attribute {
                        name: name.value.clone(),
                        time: kind == FormulaKind::Time,
                        default: value,
                    });
                    kinds.push((&name.value, kind));
                }
                None => self.error(
                    &a.default,
                    format!(
                        "the default of `{}` is a plain number (`0`) or a time (`0 s`)",
                        name.value
                    ),
                ),
            }
        }
        (attributes, kinds)
    }

    /// The model's variables, and their names. They share the formulas'
    /// namespace with attributes.
    pub(super) fn variables<'r>(
        &mut self,
        raw: &'r RawModel,
        attributes: &[(&str, FormulaKind)],
    ) -> (Vec<Variable>, Vec<&'r str>) {
        let mut variables = Vec::new();
        let mut names: Vec<&str> = Vec::new();
        for (name, v) in &raw.variables.0 {
            self.check_name(name);
            if let Some(message) = formula::reserved(&name.value) {
                self.error(name, message.replace("an attribute's", "a variable's"));
            }
            if attributes.iter().any(|(n, _)| *n == name.value) {
                self.error(
                    name,
                    format!(
                        "`{}` is already an attribute; a variable needs a name of its own",
                        name.value
                    ),
                );
            }
            let initial = match &v.value {
                Scalar::Number(n) => Some(*n),
                Scalar::Text(t) => t.trim().parse::<f64>().ok(),
            };
            match initial {
                Some(n) if n.is_finite() => {
                    variables.push(Variable {
                        name: name.value.clone(),
                        initial: n,
                    });
                    names.push(&name.value);
                }
                _ => self.error(
                    v,
                    format!(
                        "the starting value of `{}` is a plain number, like `0`",
                        name.value
                    ),
                ),
            }
        }
        (variables, names)
    }

    /// Signals nothing waits for.
    pub(super) fn check_signals(&mut self, signals: &Signals, links: &Links) {
        for ((signal, sent), awaited) in signals.iter().zip(&links.awaited) {
            if !awaited {
                self.error(
                    *sent,
                    format!(
                        "no queue holds for the signal `{signal}`: give a queue `hold: {{ signal: {signal} }}`, or remove it"
                    ),
                );
            }
        }
    }

    /// The index of a declared attribute, or an error at `name`.
    pub(super) fn attribute(&mut self, name: &Spanned<String>, names: &Names) -> Option<usize> {
        let found = names.attributes.iter().position(|(n, _)| *n == name.value);
        if found.is_none() {
            let known: Vec<String> = names
                .attributes
                .iter()
                .map(|(n, _)| format!("`{n}`"))
                .collect();
            self.error(
                name,
                format!(
                    "`{}` isn't listed under `attributes` (attributes: {})",
                    name.value,
                    if known.is_empty() {
                        "none".into()
                    } else {
                        known.join(", ")
                    }
                ),
            );
        }
        found
    }

    /// `sets`: attribute -> formula, each giving what its attribute holds.
    pub(super) fn sets(
        &mut self,
        raw: &raw::OrderedMap<Spanned<Scalar>>,
        names: &Names,
    ) -> Option<Vec<(SetTarget, Expr)>> {
        let mut sets = Vec::new();
        let mut ok = true;
        for (attribute, value) in &raw.0 {
            let target = if let Some(i) = names
                .attributes
                .iter()
                .position(|(n, _)| *n == attribute.value)
            {
                (SetTarget::Attribute(i), names.attributes[i].1)
            } else if let Some(i) = names.variables.iter().position(|n| *n == attribute.value) {
                (SetTarget::Variable(i), FormulaKind::Number)
            } else {
                let known: Vec<String> = names
                    .attributes
                    .iter()
                    .map(|(n, _)| format!("`{n}`"))
                    .collect();
                let variables: Vec<String> =
                    names.variables.iter().map(|n| format!("`{n}`")).collect();
                let list = |v: Vec<String>| {
                    if v.is_empty() {
                        "none".to_string()
                    } else {
                        v.join(", ")
                    }
                };
                self.error(
                    attribute,
                    if variables.is_empty() {
                        format!(
                            "`{}` isn't listed under `attributes` (attributes: {})",
                            attribute.value,
                            list(known)
                        )
                    } else {
                        format!(
                            "`{}` isn't listed under `attributes` or `variables` (attributes: {}; variables: {})",
                            attribute.value,
                            list(known),
                            list(variables)
                        )
                    },
                );
                ok = false;
                continue;
            };
            let text = match &value.value {
                Scalar::Number(n) => n.to_string(),
                Scalar::Text(t) => t.clone(),
            };
            match formula::parse(&text, names) {
                Ok((expr, kind)) if kind == target.1 => sets.push((target.0, expr)),
                Ok((_, kind)) => {
                    self.error(
                        value,
                        format!(
                            "`{}` holds {}, but `{}` is {}",
                            attribute.value,
                            target.1.describe(),
                            text.trim(),
                            kind.describe()
                        ),
                    );
                    ok = false;
                }
                Err(wrong) => {
                    self.wrong_formula(value, wrong);
                    ok = false;
                }
            }
        }
        ok.then_some(sets)
    }

    /// A sink's `sets`: variables only, since the part leaves the model.
    pub(super) fn sets_only_variables(
        &mut self,
        name: &Spanned<String>,
        raw: &raw::OrderedMap<Spanned<Scalar>>,
        names: &Names,
    ) -> Option<Vec<(SetTarget, Expr)>> {
        let sets = self.sets(raw, names)?;
        let mut ok = true;
        for ((key, _), (target, _)) in raw.0.iter().zip(&sets) {
            if matches!(target, SetTarget::Attribute(_)) {
                self.error(
                    key,
                    format!(
                        "sink `{}` sets only variables: `{}` is an attribute, and the part leaves the model here",
                        name.value, key.value
                    ),
                );
                ok = false;
            }
        }
        ok.then_some(sets)
    }

    /// The signals an object sends, as indices into the model's signals.
    pub(super) fn signals_sent(
        &mut self,
        raw: &Option<Spanned<raw::RawNames>>,
        signals: &[String],
    ) -> Vec<usize> {
        let Some(raw) = raw else {
            return Vec::new();
        };
        for name in &raw.value.0 {
            self.check_name(&Spanned {
                value: name.clone(),
                referenced: raw.referenced,
                defined: raw.defined,
            });
        }
        raw.value
            .0
            .iter()
            .map(|n| signals.iter().position(|s| s == n).expect("collected"))
            .collect()
    }
}

/// The model's signals, in the order first sent, and where each is.
pub(super) type Signals<'r> = Vec<(&'r str, &'r Spanned<raw::RawNames>)>;

/// Signals are named by the objects that send them.
pub(super) fn signals(raw: &RawModel) -> Signals<'_> {
    let mut signals: Signals = Vec::new();
    for sent in raw
        .sources
        .0
        .iter()
        .filter_map(|(_, s)| s.signals.as_ref())
        .chain(raw.servers.0.iter().filter_map(|(_, s)| s.signals.as_ref()))
        .chain(raw.sinks.0.iter().filter_map(|(_, s)| s.signals.as_ref()))
    {
        for signal in &sent.value.0 {
            if signals.iter().all(|(s, _)| s != signal) {
                signals.push((signal, sent));
            }
        }
    }
    signals
}

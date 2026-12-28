//! Times and counts: distributions, formulas and one value per part type.

use serde_saphyr::Spanned;
use simulancer_engine::SimTime;
use simulancer_engine::spec::{Count, Distribution, Expr, LookupKey, PerType, Timing};

use crate::data::{FileArgs, frequencies, read_column};
use crate::expr::{constant, parse_time_distribution_with, split_fixed};
use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel, Scalar};
use crate::units::{Dimension, convert_number};

use super::tables::is_name;
use super::{Builder, Types};

impl Builder<'_> {
    /// Named distributions, before anything uses them. Each is read where it's
    /// defined, so a mistake in one is reported once, at its own line.
    pub(super) fn named_distributions(&mut self, raw: &RawModel) {
        for (name, value) in &raw.distributions.0 {
            self.check_name(name);
            let d = self.distribution_at(
                value,
                &value.value,
                &format!("distribution `{}`: ", name.value),
            );
            self.named.insert(name.value.clone(), d);
        }
    }

    pub(super) fn distribution(&mut self, value: &Spanned<Scalar>) -> Option<Distribution> {
        self.distribution_at(value, &value.value, "")
    }

    /// A distribution, with errors reported at `at` (prefixed with `what`).
    pub(super) fn distribution_at<T>(
        &mut self,
        at: &Spanned<T>,
        value: &Scalar,
        what: &str,
    ) -> Option<Distribution> {
        let result = match value {
            Scalar::Number(n) => {
                convert_number(*n, Dimension::Time, &self.defaults).and_then(constant)
            }
            // A bare name: one of the model's distributions. A distribution written
            // out always has parentheses or a number, so a name can't be one.
            Scalar::Text(t) if is_name(t.trim()) => match self.named.get(t.trim()) {
                Some(Some(d)) => Ok(d.clone()),
                Some(None) => return None,
                // A variable alone: its starting value, a constant time.
                None if self.constants.contains_key(t.trim()) => self
                    .with_variables(t)
                    .and_then(|t| parse_time_distribution_with(&t, &self.defaults, self.data)),
                None => Err(if self.named.is_empty() {
                    format!(
                        "`{}` isn't a distribution: write one such as \"exponential(4 min)\", or define `{}` under `distributions:`",
                        t.trim(),
                        t.trim()
                    )
                } else {
                    let mut names: Vec<&str> = self.named.keys().map(String::as_str).collect();
                    names.sort_unstable();
                    format!(
                        "no distribution `{}` (the model has: {})",
                        t.trim(),
                        names.join(", ")
                    )
                }),
            },
            Scalar::Text(t) => self
                .with_variables(t)
                .and_then(|t| parse_time_distribution_with(&t, &self.defaults, self.data)),
        };
        result
            .map_err(|message| self.error(at, format!("{what}{message}")))
            .ok()
    }

    /// A distribution's text with the variables written where a number goes
    /// replaced by their starting values (#314): `exponential(gap min)` with
    /// `gap: 4` is `exponential(4 min)`. Only at the start of the text or of
    /// an argument, so units and the distribution's name are never read as
    /// variables.
    fn with_variables(&self, text: &str) -> Result<String, String> {
        if self.constants.is_empty() {
            return Ok(text.to_string());
        }
        // Lists (`empirical`, `discrete`) and distributions fitted to a file
        // (`gamma(fit: ...)`) name files and columns: left as written, except
        // for the fixed time before one.
        let split = split_fixed(text);
        let drawn = split.map_or(text, |(_, drawn)| drawn);
        let (name, inner) = drawn.split_once('(').unwrap_or((drawn, ""));
        if ["empirical", "discrete"].contains(&name.trim())
            || inner.trim_start().starts_with("fit:")
        {
            return match split {
                Some((fixed, _)) => Ok(format!("{} + {drawn}", self.with_variables(fixed)?)),
                None => Ok(text.to_string()),
            };
        }
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        let mut value_starts = true;
        while i < chars.len() {
            let c = chars[i];
            if value_starts && (c.is_ascii_alphabetic() || c == '_') {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let next = chars[i..].iter().find(|c| !c.is_whitespace());
                // A distribution's name or a parameter's: not a value.
                let is_value = !matches!(next, Some('(' | ':'));
                match self.constants.get(&word) {
                    Some(Ok(v)) if is_value => out.push_str(&format!("{v}")),
                    Some(Err(object)) if is_value => {
                        return Err(format!(
                            "`{word}` is changed by the `sets` of `{object}`, so a distribution can't read it: a distribution's numbers are fixed when the model loads, from the variables' starting values"
                        ));
                    }
                    _ => out.push_str(&word),
                }
                value_starts = false;
                continue;
            }
            if !c.is_whitespace() {
                value_starts = matches!(c, '(' | ',' | ':');
            }
            out.push(c);
            i += 1;
        }
        Ok(out)
    }

    /// A whole number of parts (at least 1), fixed or a uniform range.
    pub(super) fn count(&mut self, at: &Spanned<raw::RawCount>, what: &str) -> Option<Count> {
        self.count_from(at, what, 1)
    }

    /// A count of at least `least` (0 or 1).
    pub(super) fn count_from(
        &mut self,
        at: &Spanned<raw::RawCount>,
        what: &str,
        least: u64,
    ) -> Option<Count> {
        const MOST: u64 = 100_000;
        let ok = |n: u64| (least..=MOST).contains(&n);
        match &at.value {
            raw::RawCount::Fixed(n) if ok(*n) => Some(Count::Fixed(*n as u32)),
            raw::RawCount::Range { min, max } if ok(*min) && ok(*max) && min <= max => {
                Some(Count::Uniform {
                    min: *min as u32,
                    max: *max as u32,
                })
            }
            raw::RawCount::Text(text) => {
                let parsed = text
                    .trim()
                    .strip_prefix("discrete(")
                    .and_then(|rest| rest.trim_end().strip_suffix(')'))
                    .ok_or_else(|| {
                        format!("{what} is a whole number, `{{ min, max }}` or `discrete(1: 30%, 2: 70%)`, got `{text}`")
                    })
                    .and_then(|inner| {
                        if let Some(args) = FileArgs::parse("discrete", inner) {
                            let args = args?;
                            let values = read_column(self.data, &args.file, args.column.as_deref())?;
                            if let Some(v) = values.iter().find(|v| v.fract() != 0.0 || !ok(**v as u64)) {
                                return Err(format!(
                                    "the values in {what} are whole numbers from {least} to {MOST}, and {} has {v}",
                                    args.file
                                ));
                            }
                            let (values, cumulative) = frequencies(&values);
                            return Ok((values.iter().map(|v| *v as u32).collect(), cumulative));
                        }
                        crate::expr::discrete_items("discrete", inner, |v| {
                            v.parse::<u64>().ok().filter(|n| ok(*n)).map(|n| n as u32).ok_or_else(|| {
                                format!("the values in {what} are whole numbers from {least} to {MOST}, got `{v}`")
                            })
                        })
                    });
                match parsed {
                    Ok((values, cumulative)) => Some(Count::Discrete {
                        values: values.into(),
                        cumulative: cumulative.into(),
                    }),
                    Err(message) => {
                        self.error(at, message);
                        None
                    }
                }
            }
            _ => {
                self.error(
                    at,
                    format!("{what} is a whole number from {least} to {MOST}, `{{ min, max }}` with min ≤ max, or `discrete(..)`"),
                );
                None
            }
        }
    }

    /// One distribution, or one per part type; `what` starts errors about
    /// unknown types ("server `mill` has a process time for").
    /// A time per part (a process time, a patience): a distribution, the
    /// same for every part type or one per type (a map, or a table column
    /// by part type), or a formula over the part.
    pub(super) fn per_type_timing(
        &mut self,
        value: &Spanned<raw::RawPerType>,
        types: &Types,
        what: &str,
        names: &Names,
    ) -> Option<PerType<Timing>> {
        // A time column of a table by part type: one constant time per type.
        // (One found by an attribute is a formula, below.)
        if let raw::RawPerType::Same(Scalar::Text(text)) = &value.value
            && let Some((table, column)) = text.trim().split_once('.')
            && let Some(t) = self.tables.iter().find(|t| t.name == table)
            && t.key == LookupKey::Type
            // `times.cut + 1 min` is a formula.
            && (is_name(column) || t.columns.iter().any(|c| c.0 == column))
        {
            let t = t.clone();
            let Some((_, kind, values)) = t.columns.iter().find(|(c, _, _)| c == column) else {
                let columns: Vec<String> = t.columns.iter().map(|c| format!("`{}`", c.0)).collect();
                self.error(
                    value,
                    format!(
                        "table `{table}` has no column `{column}` (columns: {})",
                        columns.join(", ")
                    ),
                );
                return None;
            };
            if *kind != FormulaKind::Time {
                self.error(
                    value,
                    format!("`{table}.{column}` holds plain numbers: give the column a unit, in its header (`{column} [min]`) or in the table's `units`"),
                );
                return None;
            }
            if let Some(e) = values.iter().position(|v| *v < 0.0) {
                self.error(
                    value,
                    format!(
                        "`{table}.{column}` is below zero for `{}`: a time is zero or more",
                        types.names[e]
                    ),
                );
                return None;
            }
            // Part types without a row have no time: the same check as a
            // per-type map that leaves one out says so if they get here.
            return Some(PerType::ByType(
                values
                    .iter()
                    .map(|v| (!v.is_nan()).then_some(Timing::Draw(Distribution::Constant(*v))))
                    .collect(),
            ));
        }
        match &value.value {
            raw::RawPerType::Same(v) => Some(PerType::Same(self.timing_at(value, v, "", names)?)),
            raw::RawPerType::ByType(map) => {
                let mut out: Vec<Option<Timing>> = vec![None; types.names.len()];
                let mut ok = true;
                for (name, v) in map {
                    let e = self.part_type(value, name, types, what);
                    let d = self.timing_at(value, v, &format!("`{name}`: "), names);
                    match (e, d) {
                        (Some(e), Some(d)) => out[e] = Some(d),
                        _ => ok = false,
                    }
                }
                ok.then_some(PerType::ByType(out))
            }
        }
    }

    /// A time per part: a distribution (as every time field takes), or else
    /// a formula that gives a time (`0.5 min + items * 3 s`).
    fn timing_at<T>(
        &mut self,
        at: &Spanned<T>,
        value: &Scalar,
        what: &str,
        names: &Names,
    ) -> Option<Timing> {
        let Scalar::Text(text) = value else {
            return self.distribution_at(at, value, what).map(Timing::Draw);
        };
        let t = text.trim();
        let named = is_name(t) && self.named.contains_key(t);
        if named || !formula::looks_like_formula(t, names) {
            return self.distribution_at(at, value, what).map(Timing::Draw);
        }
        // A formula that happens to be a distribution stays one.
        if let Ok(d) = parse_time_distribution_with(t, &self.defaults, self.data) {
            return Some(Timing::Draw(d));
        }
        // So does a fixed time plus a distribution that reads variables,
        // which formulas don't put inside one: `5 min + exponential(gap min)`.
        if split_fixed(t).is_some()
            && let Ok(d) = self
                .with_variables(t)
                .and_then(|t| parse_time_distribution_with(&t, &self.defaults, self.data))
        {
            return Some(Timing::Draw(d));
        }
        match formula::parse(t, names) {
            Ok((expr, FormulaKind::Time)) => Some(Timing::Formula(expr)),
            Ok((_, kind)) => {
                self.error(
                    at,
                    format!(
                        "{what}`{t}` gives {}, not a time: a time formula ends up in time units, like `items * 3 s`",
                        kind.describe()
                    ),
                );
                None
            }
            Err(wrong) => {
                self.wrong_formula(at, wrong.explained(|message| format!("{what}{message}")));
                None
            }
        }
    }

    pub(super) fn duration(
        &mut self,
        value: &Spanned<Scalar>,
        allow_zero: bool,
        what: &str,
    ) -> Option<SimTime> {
        let seconds = self.quantity(value, Dimension::Time)?;
        if seconds < 0.0 || (!allow_zero && seconds == 0.0) {
            let bound = if allow_zero {
                "negative"
            } else {
                "zero or negative"
            };
            self.error(value, format!("{what} can't be {bound}"));
            return None;
        }
        self.fixed_time(value, seconds, what)
    }

    /// A time the model fixes, refused when it's longer than the engine's clock can hold.
    pub(super) fn fixed_time(
        &mut self,
        value: &Spanned<Scalar>,
        seconds: f64,
        what: &str,
    ) -> Option<SimTime> {
        if seconds > SimTime::LONGEST.as_secs_f64() {
            self.error(
                value,
                format!(
                    "{what} is too long: the longest time a model can hold is about 36,000 years"
                ),
            );
            return None;
        }
        Some(SimTime::from_secs_f64(seconds))
    }
}

/// Whether a formula draws at random.
pub(super) fn draws(e: &Expr) -> bool {
    e.any(&mut |x| matches!(x, Expr::Draw { .. }))
}

/// Whether a formula reads a part: its attributes, its type or a table value.
pub(super) fn reads_a_part(e: &Expr) -> bool {
    e.any(&mut |x| {
        matches!(
            x,
            Expr::Attribute(_) | Expr::IsType(_) | Expr::Lookup { .. }
        )
    })
}

pub(super) fn reads_now(e: &Expr) -> bool {
    e.any(&mut |x| matches!(x, Expr::Now | Expr::Calendar { .. }))
}

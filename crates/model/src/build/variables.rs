//! Numbers written as formulas over the model's variables, and what each
//! variable starts at.

use std::cell::RefCell;

use serde_saphyr::Location;
use simulancer_engine::spec::Expr;

use crate::diagnostic::{Diagnostic, Position};
use crate::formula::{self, Kind as FormulaKind, Names, Wrong};
use crate::raw::{self, RawModel, Scalar};

use super::Builder;

impl Builder<'_> {
    /// Notes each variable's starting value, or where `sets` changes it (a
    /// distribution's numbers are fixed when the model loads, so it can't
    /// follow a variable that changes), and works out the numbers written as
    /// formulas over them (#314).
    pub(super) fn numbers(&mut self, raw: &mut RawModel) {
        for (name, value) in &raw.variables.0 {
            if let Scalar::Number(n) = value.value {
                self.constants.insert(name.value.clone(), Ok(n));
            }
        }
        let setters = raw
            .sources
            .0
            .iter()
            .map(|(n, s)| (n, &s.sets))
            .chain(raw.servers.0.iter().map(|(n, s)| (n, &s.sets)))
            .chain(raw.sinks.0.iter().map(|(n, s)| (n, &s.sets)));
        for (object, sets) in setters {
            for (key, _) in &sets.0 {
                if let Some(v) = self.constants.get_mut(&key.value)
                    && v.is_ok()
                {
                    *v = Err(object.value.clone());
                }
            }
        }
        let variables: Vec<String> =
            (raw.variables.0.iter().map(|(n, _)| n.value.clone())).collect();
        raw.numbers(&mut VariableFormulas {
            b: self,
            variables: &variables,
        });
    }
}

/// Numbers written as formulas over the model's variables (#314), worked out
/// when it loads from the variables' starting values.
struct VariableFormulas<'a, 'b> {
    b: &'a mut Builder<'b>,
    variables: &'a [String],
}

impl VariableFormulas<'_, '_> {
    fn value(&self, text: &str, what: &str) -> Result<f64, Wrong> {
        let variables: Vec<&str> = self.variables.iter().map(String::as_str).collect();
        let readings = RefCell::new(Vec::new());
        let names = Names {
            attributes: &[],
            entities: &[],
            variables: &variables,
            tables: &[],
            objects: &[],
            readings: &readings,
            first_day: None,
        };
        let here = format!(
            "this is {what}, written out or worked out from the model's variables when it loads, like `\"lanes * 2\"`"
        );
        let (expr, kind) = formula::parse(text, &names).map_err(|wrong| wrong.explained(|message| {
            // A name that means nothing here: no part's attributes, no objects.
            let unknown = text
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .find(|w| message.starts_with(&format!("`{w}` in ")));
            match unknown {
                Some(w) if variables.is_empty() => {
                    format!("`{w}` isn't a variable of the model, which has none: {here}")
                }
                Some(w) => format!(
                    "`{w}` isn't a variable of the model (it has: {}): {here}",
                    variables.join(", ")
                ),
                // `mill.capacity`, `woods.saw`: what formulas elsewhere read.
                None if text.contains(|c: char| c.is_alphabetic() || c == '_')
                    && message.contains(" is called `") =>
                {
                    format!("`{text}` reads an object or a table, which change as the model runs or by part: {here}")
                }
                None => format!("{message}: {here}"),
            }
        }))?;
        if kind != FormulaKind::Number {
            return Err(format!("`{text}` is {}, and this is {what}", kind.describe()).into());
        }
        let mut values = Vec::new();
        for (i, name) in variables.iter().enumerate() {
            values.push(match self.b.constants.get(*name) {
                Some(Ok(v)) => *v,
                Some(Err(object)) if expr.any(&mut |x| *x == Expr::Variable(i)) => {
                    let message = format!(
                        "`{name}` is changed by the `sets` of `{object}`, so a number of the model can't read it: these are fixed when the model loads, from the variables' starting values"
                    );
                    return Err(Wrong::word(message, text, name));
                }
                _ => f64::NAN,
            });
        }
        let value = expr
            .constant(&values)
            .ok_or_else(|| format!("`{text}` changes as the model runs, and {here}"))?;
        if !value.is_finite() {
            return Err(
                format!("`{text}` isn't a number with the variables' starting values").into(),
            );
        }
        Ok(value)
    }

    fn report<T>(&mut self, at: Location, result: Result<T, Wrong>) -> Option<T> {
        result
            .map_err(|wrong| {
                self.b.diagnostics.push(Diagnostic {
                    span: wrong.span,
                    ..Diagnostic::new(Position::from_location(&at), wrong.message)
                })
            })
            .ok()
    }
}

impl raw::Formulas for VariableFormulas<'_, '_> {
    fn whole(&mut self, at: Location, text: &str, what: &str) -> Option<u32> {
        let result = self.value(text, what).and_then(|v| {
            let n = v.round();
            if (v - n).abs() > 1e-9 || !(0.0..=f64::from(u32::MAX)).contains(&n) {
                return Err(format!(
                    "`{text}` is {} with the variables' starting values, and this takes a whole number, zero or more",
                    (v * 1e6).round() / 1e6
                )
                .into());
            }
            Ok(n as u32)
        });
        self.report(at, result)
    }

    fn plain(&mut self, at: Location, text: &str, what: &str) -> Option<f64> {
        let result = self.value(text, what);
        self.report(at, result)
    }
}

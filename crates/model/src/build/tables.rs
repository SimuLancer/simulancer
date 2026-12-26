//! Tables: from a file, or written in the model.

use serde_saphyr::Spanned;
use simulancer_engine::spec::LookupKey;

use crate::data::{TableText, read_table};
use crate::formula::{self, Kind as FormulaKind};
use crate::raw::{self, RawModel};
use crate::units::{DefaultUnits, Dimension, parse_quantity};

use super::Builder;

impl Builder<'_> {
    /// A table's `rows` (#314): a file's cells replaced, and rows it lacks
    /// added. Says whether they were all right.
    fn table_cells(
        &mut self,
        table: &Spanned<String>,
        rows: &Spanned<raw::OrderedMap<raw::OrderedMap<Spanned<raw::Plain>>>>,
        text: &mut TableText,
        key_column: usize,
        by_type: bool,
        entities: &[&str],
    ) -> bool {
        let mut ok = true;
        if rows.value.0.is_empty() {
            self.error(
                rows,
                format!(
                    "table `{}`'s `rows` are empty: a row is its key and its values, like `oak: {{ cut_time: 6 }}`",
                    table.value
                ),
            );
            return false;
        }
        for (key, cells) in &rows.value.0 {
            let number = key
                .value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|k| k.is_finite());
            if by_type && !entities.contains(&key.value.as_str()) {
                self.error(
                    key,
                    format!(
                        "table `{}` has a row for `{}`, which isn't one of the model's part types",
                        table.value, key.value
                    ),
                );
                ok = false;
                continue;
            }
            if !by_type && number.is_none() {
                self.error(
                    key,
                    format!(
                        "table `{}`: rows are found by an attribute, so their keys are numbers, not `{}`",
                        table.value, key.value
                    ),
                );
                ok = false;
                continue;
            }
            let found = text.rows.iter().position(|row| {
                let field = row.get(key_column).map_or("", |f| f.as_str());
                if by_type {
                    field == key.value
                } else {
                    text.number(field) == number
                }
            });
            let row = found.unwrap_or_else(|| {
                let mut row = vec![String::new(); text.header.len()];
                row[key_column] = key.value.clone();
                text.rows.push(row);
                text.rows.len() - 1
            });
            for (column, cell) in &cells.0 {
                let Some(c) = (0..text.header.len())
                    .find(|&c| c != key_column && column_name(&text.header[c]).0 == column.value)
                else {
                    self.error(
                        column,
                        format!(
                            "table `{}` has no column `{}` (columns: {})",
                            table.value,
                            column.value,
                            shown(&text.header)
                        ),
                    );
                    ok = false;
                    continue;
                };
                if text.rows[row].len() <= c {
                    text.rows[row].resize(c + 1, String::new());
                }
                text.rows[row][c] = cell.value.n.to_string();
            }
            // A row the file lacks has to be whole.
            for (c, header) in text.header.iter().enumerate() {
                if found.is_none() && c != key_column && text.rows[row][c].is_empty() {
                    self.error(
                        key,
                        format!(
                            "table `{}`: the row for `{}` needs a value for `{}`",
                            table.value,
                            key.value,
                            column_name(header).0
                        ),
                    );
                    ok = false;
                }
            }
        }
        ok
    }

    /// The model's tables (`tables:`), read from their files or written in it. A table with an
    /// error is left out, so formulas naming it fail too.
    pub(super) fn tables(
        &mut self,
        raw: &RawModel,
        entities: &[&str],
        attributes: &[(&str, FormulaKind)],
        variables: &[&str],
    ) -> Vec<formula::Table> {
        raw.tables
            .0
            .iter()
            .filter_map(|(name, t)| self.table(name, t, entities, attributes, variables))
            .collect()
    }

    /// One table, or `None` with an error reported.
    fn table(
        &mut self,
        name: &Spanned<String>,
        t: &raw::RawTable,
        entities: &[&str],
        attributes: &[(&str, FormulaKind)],
        variables: &[&str],
    ) -> Option<formula::Table> {
        self.check_name(name);
        if let Some(message) = formula::reserved(&name.value) {
            self.error(name, message.replace("an attribute's", "a table's"));
            return None;
        }
        if attributes.iter().any(|(a, _)| *a == name.value)
            || variables.contains(&name.value.as_str())
        {
            self.error(
                name,
                format!(
                    "`{}` is already an attribute or a variable; a table needs a name of its own",
                    name.value
                ),
            );
            return None;
        }
        // Mistakes in the file are reported where it's named.
        let at = t.file.as_ref().unwrap_or(name);
        let mut text = match &t.file {
            Some(file) => match read_table(self.data, &file.value) {
                Ok(text) => text,
                Err(message) => {
                    self.error(file, message);
                    return None;
                }
            },
            None => match &t.rows {
                Some(rows) => written_table(rows),
                None => {
                    self.error(
                        name,
                        format!(
                            "table `{}` needs `file` and `key`, or its `rows` written here",
                            name.value
                        ),
                    );
                    return None;
                }
            },
        };
        let label = match &t.file {
            Some(file) => file.value.clone(),
            None => format!("table `{}`", name.value),
        };
        let file = &label;
        let key_column = self.table_key(name, t, file, &text.header)?;
        if let Some(rows) = &t.rows
            && !self.table_cells(name, rows, &mut text, key_column, t.by.is_none(), entities)
        {
            return None;
        }
        let (columns, mut ok) = self.table_columns(t, at, file, &text.header, key_column);
        // The rows' keys: part types, or numbers for an attribute.
        let key = match &t.by {
            None => None,
            Some(by) => match attributes.iter().position(|(a, _)| *a == by.value) {
                Some(i) if attributes[i].1 == FormulaKind::Number => Some(i),
                Some(_) => {
                    self.error(
                        by,
                        format!(
                            "`by` names a plain-number attribute, and `{}` holds a time",
                            by.value
                        ),
                    );
                    ok = false;
                    None
                }
                None => {
                    self.error(
                        by,
                        format!("`by` names an attribute, and there's no `{}`", by.value),
                    );
                    ok = false;
                    None
                }
            },
        };
        let (mut rows, rows_ok) =
            self.table_rows(at, file, &text, key_column, key.is_some(), entities);
        ok &= rows_ok;
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut values_of = Vec::new();
        for (i, column, scale) in &columns {
            let mut values = Vec::with_capacity(rows.len());
            for &(_, r) in &rows {
                let field = text.rows[r].get(*i).map_or("", |f| f.as_str());
                match text.number(field) {
                    Some(v) => values.push(v * scale.unwrap_or(1.0)),
                    None => {
                        self.error(
                            at,
                            format!(
                                "{file}, row {}: `{field}` in `{column}` isn't a number",
                                r + 2
                            ),
                        );
                        ok = false;
                        break;
                    }
                }
            }
            values_of.push(values);
        }
        if !ok {
            return None;
        }
        let (lookup, missing) = match key {
            None => (
                LookupKey::Type,
                entities
                    .iter()
                    .enumerate()
                    .filter(|(e, _)| !rows.iter().any(|(k, _)| *k == *e as f64))
                    .map(|(_, n)| n.to_string())
                    .collect(),
            ),
            Some(index) => (
                LookupKey::Attribute {
                    index,
                    keys: rows.iter().map(|(k, _)| *k).collect(),
                },
                Vec::new(),
            ),
        };
        let columns = columns
            .iter()
            .zip(values_of)
            .map(|((_, column, scale), values)| {
                let kind = if scale.is_some() {
                    FormulaKind::Time
                } else {
                    FormulaKind::Number
                };
                // By part type: one value per type, NaN for those without a row.
                let values: Vec<f64> = match key {
                    None => (0..entities.len())
                        .map(|e| {
                            rows.iter()
                                .position(|(k, _)| *k == e as f64)
                                .map_or(f64::NAN, |at| values[at])
                        })
                        .collect(),
                    Some(_) => values,
                };
                (column.clone(), kind, values.into())
            })
            .collect();
        Some(formula::Table {
            name: name.value.clone(),
            key: lookup,
            columns,
            missing,
        })
    }

    /// The column with the rows' keys. `file` is what messages call the table.
    fn table_key(
        &mut self,
        name: &Spanned<String>,
        t: &raw::RawTable,
        file: &str,
        header: &[String],
    ) -> Option<usize> {
        match (&t.file, &t.key) {
            // Written in the model: the keys are the rows' names.
            (None, None) => Some(0),
            (None, Some(key)) => {
                self.error(
                    key,
                    "`key` names the file's column with the keys: a table without a `file` has them as the names of its `rows`".to_string(),
                );
                None
            }
            (Some(at), None) => {
                self.error(
                    at,
                    format!(
                        "table `{}` needs `key`: the column that names each row's part type, or holds its key (columns: {})",
                        name.value,
                        shown(header)
                    ),
                );
                None
            }
            (Some(_), Some(key)) => {
                let found = header.iter().position(|h| column_name(h).0 == key.value);
                let Some(column) = found else {
                    self.error(
                        key,
                        format!(
                            "{file} has no column `{}` (columns: {})",
                            key.value,
                            shown(header)
                        ),
                    );
                    return None;
                };
                Some(column)
            }
        }
    }

    /// The value columns, and whether they were all right: where each is, its
    /// name, and how many seconds its unit has if it holds times.
    fn table_columns(
        &mut self,
        t: &raw::RawTable,
        at: &Spanned<String>,
        file: &str,
        header: &[String],
        key_column: usize,
    ) -> (Vec<(usize, String, Option<f64>)>, bool) {
        // Each value column's name and unit: `cut_time [min]`, or `units`.
        let units = t.units.as_ref().map(|u| &u.value.0);
        let mut columns = Vec::new();
        let mut ok = true;
        for (i, written) in header.iter().enumerate() {
            if i == key_column {
                continue;
            }
            let (column, unit) = column_name(written);
            let unit = units
                .and_then(|u| {
                    u.iter()
                        .find(|(c, _)| c.value == column)
                        .map(|(_, u)| u.as_str())
                })
                .or(unit);
            let scale = match unit {
                None => None,
                Some(u) => match parse_quantity(
                    &format!("1 {u}"),
                    Dimension::Time,
                    &DefaultUnits::default(),
                ) {
                    Ok(s) => Some(s),
                    Err(_) => {
                        self.error(
                            at,
                            format!("{file}: the unit of `{column}` is `{u}`, and a table's units are times: s, min, h or d"),
                        );
                        ok = false;
                        continue;
                    }
                },
            };
            columns.push((i, column.to_string(), scale));
        }
        if let Some(u) = units {
            for (c, _) in u {
                if !columns.iter().any(|(_, n, _)| *n == c.value) {
                    self.error(
                        c,
                        format!(
                            "`units` names `{}`, and {file} has no such value column",
                            c.value
                        ),
                    );
                    ok = false;
                }
            }
        }
        (columns, ok)
    }

    /// The key and place of each row the model uses, and whether they were
    /// all right. Keys are numbers, or by part type, the type's index.
    fn table_rows(
        &mut self,
        at: &Spanned<String>,
        file: &str,
        text: &TableText,
        key_column: usize,
        by_attribute: bool,
        entities: &[&str],
    ) -> (Vec<(f64, usize)>, bool) {
        let mut ok = true;
        let mut rows: Vec<(f64, usize)> = Vec::new(); // (key, row)
        for (r, row) in text.rows.iter().enumerate() {
            let field = row.get(key_column).map_or("", |f| f.as_str());
            let line = r + 2;
            if by_attribute {
                let Some(k) = text.number(field) else {
                    self.error(
                        at,
                        format!("{file}, row {line}: the key `{field}` isn't a number"),
                    );
                    ok = false;
                    continue;
                };
                if rows.iter().any(|(x, _)| *x == k) {
                    self.error(at, format!("{file}, row {line}: key {k} has a row already"));
                    ok = false;
                }
                rows.push((k, r));
            } else if let Some(e) = entities.iter().position(|e| *e == field) {
                if rows.iter().any(|(k, _)| *k == e as f64) {
                    self.error(
                        at,
                        format!("{file}, row {line}: part type `{field}` has a row already"),
                    );
                    ok = false;
                }
                rows.push((e as f64, r));
            }
            // Rows for part types the model doesn't have are skipped.
        }
        if by_attribute && rows.is_empty() {
            self.error(at, format!("{file} has no rows"));
            ok = false;
        }
        (rows, ok)
    }
}

/// A table's columns, for messages (the keys' of a written one has no name).
pub(super) fn shown(header: &[String]) -> String {
    let names: Vec<&str> = header
        .iter()
        .map(String::as_str)
        .filter(|h| !h.is_empty())
        .collect();
    names.join(", ")
}

/// A table with no file: the columns its rows name, in the order they first
/// come, still without the rows, which [`Builder::table_cells`] adds.
fn written_table(
    rows: &Spanned<raw::OrderedMap<raw::OrderedMap<Spanned<raw::Plain>>>>,
) -> TableText {
    // The keys' column has no name of its own.
    let mut header = vec![String::new()];
    for (_, cells) in &rows.value.0 {
        for (column, _) in &cells.0 {
            if !header.contains(&column.value) {
                header.push(column.value.clone());
            }
        }
    }
    TableText {
        header,
        rows: Vec::new(),
        comma: true,
    }
}

/// A table column's name and the unit in its header, if any: `cut_time [min]`.
pub(super) fn column_name(header: &str) -> (&str, Option<&str>) {
    match header.split_once('[') {
        Some((name, rest)) => (name.trim(), rest.strip_suffix(']').map(str::trim)),
        None => (header.trim(), None),
    }
}

/// A name as names are written: a letter or `_`, then letters, digits, `_` or `-`.
pub(super) fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

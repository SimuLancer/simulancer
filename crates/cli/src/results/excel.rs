//! Results as Excel workbooks (issue #218): a run's key results, every
//! measure and every replication, and a comparison's differences, in the
//! units the report shows them, as numbers (not text) so they chart at once.

use rust_xlsxwriter::{Format, Workbook};
use serde_json::Value;
use simulancer_engine::stats::Summary;

use crate::results::measures::{Measure, Unit};
use crate::results::report;

/// One sheet: its name, the column titles, and the rows.
pub struct Sheet {
    pub name: String,
    pub header: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

pub enum Cell {
    Text(String),
    Number(f64),
    Empty,
}

fn text(s: impl Into<String>) -> Cell {
    Cell::Text(s.into())
}

fn number(v: f64) -> Cell {
    if v.is_finite() {
        Cell::Number(v)
    } else {
        Cell::Empty
    }
}

/// A sheet name Excel takes (31 characters, none of `[]:*?/\\`) that isn't
/// one of `taken`.
pub fn sheet_name(wanted: &str, taken: &[String]) -> String {
    let base: String = wanted
        .chars()
        .map(|c| if "[]:*?/\\".contains(c) { '-' } else { c })
        .take(28)
        .collect();
    let base = if base.trim().is_empty() {
        "Sheet".to_string()
    } else {
        base
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
        name = format!("{base} {n}");
        n += 1;
    }
    name
}

/// The sheets as an `.xlsx` file's bytes.
pub fn write(sheets: &[Sheet]) -> Result<Vec<u8>, String> {
    let mut book = Workbook::new();
    let bold = Format::new().set_bold();
    for sheet in sheets {
        let ws = book.add_worksheet();
        ws.set_name(&sheet.name).map_err(|e| e.to_string())?;
        for (c, title) in sheet.header.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, title, &bold)
                .map_err(|e| e.to_string())?;
        }
        for (r, row) in sheet.rows.iter().enumerate() {
            let r = r as u32 + 1;
            for (c, cell) in row.iter().enumerate() {
                let c = c as u16;
                match cell {
                    Cell::Text(s) => ws.write_string(r, c, s).map(|_| ()),
                    Cell::Number(v) => ws.write_number(r, c, *v).map(|_| ()),
                    Cell::Empty => Ok(()),
                }
                .map_err(|e| e.to_string())?;
            }
        }
        ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
        ws.autofit();
    }
    book.save_to_buffer().map_err(|e| e.to_string())
}

/// How a measure's numbers are shown: its scale and unit, from its mean, as
/// the report shows them; `/h` reads "per h" in a column of its own.
fn shown(unit: Unit, mean: f64) -> (f64, String) {
    let f = report::Format::for_measure(unit, mean);
    let label = match f.unit() {
        "" if unit == Unit::Parts => "parts".to_string(),
        u => match u.strip_prefix('/') {
            Some(per) => format!("per {per}"),
            None => u.to_string(),
        },
    };
    (f.scale(), label)
}

/// A key result: its label, measure and summary.
pub struct Key<'a> {
    pub label: &'a str,
    pub measure: &'a Measure,
    pub summary: Summary,
}

/// A run's sheets: its key results (when the project names some), every
/// measure, and every replication.
pub fn run_sheets(measures: &[(Measure, Summary)], key: &[Key]) -> Vec<Sheet> {
    let mut sheets = Vec::new();
    if !key.is_empty() {
        sheets.push(Sheet {
            name: "Key results".into(),
            header: [
                "Result",
                "Unit",
                "Mean",
                "± (95% CI)",
                "Low",
                "High",
                "Replications",
            ]
            .map(String::from)
            .to_vec(),
            rows: key
                .iter()
                .map(|k| {
                    let (scale, unit) = shown(k.measure.unit, k.summary.mean);
                    let s = &k.summary;
                    vec![
                        text(k.label),
                        text(unit),
                        number(s.mean * scale),
                        number(s.half_width * scale),
                        number((s.mean - s.half_width) * scale),
                        number((s.mean + s.half_width) * scale),
                        number(s.n as f64),
                    ]
                })
                .collect(),
        });
    }
    sheets.push(Sheet {
        name: "Measures".into(),
        header: [
            "Kind",
            "Object",
            "Measure",
            "Unit",
            "Mean",
            "± (95% CI)",
            "SD",
            "Min",
            "Max",
            "Replications",
        ]
        .map(String::from)
        .to_vec(),
        rows: measures
            .iter()
            .map(|(m, s)| {
                let (scale, unit) = shown(m.unit, s.mean);
                vec![
                    text(m.object_type),
                    text(&m.object),
                    text(&m.name),
                    text(unit),
                    number(s.mean * scale),
                    number(s.half_width * scale),
                    number(s.sd * scale),
                    number(s.min * scale),
                    number(s.max * scale),
                    number(s.n as f64),
                ]
            })
            .collect(),
    });
    let reps = measures.first().map_or(0, |(m, _)| m.values.len());
    let formats: Vec<(f64, String)> = measures
        .iter()
        .map(|(m, s)| shown(m.unit, s.mean))
        .collect();
    sheets.push(Sheet {
        name: "Replications".into(),
        header: std::iter::once("Replication".to_string())
            .chain(measures.iter().zip(&formats).map(|((m, _), (_, unit))| {
                let unit = if unit.is_empty() {
                    String::new()
                } else {
                    format!(" ({unit})")
                };
                format!("{} · {}{unit}", m.object, m.name)
            }))
            .collect(),
        rows: (0..reps)
            .map(|r| {
                std::iter::once(number((r + 1) as f64))
                    .chain(measures.iter().zip(&formats).map(|((m, _), (scale, _))| {
                        number(m.values.get(r).copied().unwrap_or(f64::NAN) * scale)
                    }))
                    .collect()
            })
            .collect(),
    });
    sheets
}

/// A comparison's sheet, from the JSON the Simulation page reads
/// (`GET /comparisons/{id}`): each alternative's key results against the
/// current setup.
pub fn comparison_sheets(
    comparison: &Value,
    units: &dyn Fn(&str, &str) -> Option<Unit>,
) -> Vec<Sheet> {
    let mut rows = Vec::new();
    for alt in comparison["scenarios"].as_array().into_iter().flatten() {
        let name = alt["name"].as_str().unwrap_or("");
        for r in alt["results"].as_array().into_iter().flatten() {
            let current = r["current"]["mean"].as_f64().unwrap_or(f64::NAN);
            let unit = units(
                r["object"].as_str().unwrap_or(""),
                r["measure"].as_str().unwrap_or(""),
            );
            let (scale, label) = unit.map_or((1.0, String::new()), |u| shown(u, current));
            let label = if label == "%" {
                "% (change in points)".to_string()
            } else {
                label
            };
            let v =
                |path: [&str; 2]| number(r[path[0]][path[1]].as_f64().unwrap_or(f64::NAN) * scale);
            rows.push(vec![
                text(name),
                text(r["label"].as_str().unwrap_or("")),
                text(label),
                v(["current", "mean"]),
                v(["current", "half_width"]),
                v(["scenario", "mean"]),
                v(["scenario", "half_width"]),
                v(["change", "mean"]),
                v(["change", "low"]),
                v(["change", "high"]),
                text(r["verdict"].as_str().unwrap_or("").replace('_', " ")),
                text(r["sentence"].as_str().unwrap_or("")),
            ]);
        }
    }
    vec![Sheet {
        name: "Comparison".into(),
        header: [
            "Scenario",
            "Result",
            "Unit",
            "Now",
            "± now",
            "Scenario value",
            "± scenario",
            "Change",
            "Change low",
            "Change high",
            "Verdict",
            "In words",
        ]
        .map(String::from)
        .to_vec(),
        rows,
    }]
}

/// The command line's comparison of two models, every measure.
pub fn pair_sheets(
    comparisons: &[crate::compare::Comparison],
    base: &str,
    scenario: &str,
) -> Vec<Sheet> {
    vec![Sheet {
        name: "Comparison".into(),
        header: vec![
            "Kind".into(),
            "Object".into(),
            "Measure".into(),
            "Unit".into(),
            base.to_string(),
            scenario.to_string(),
            "Difference".into(),
            "± (95% CI)".into(),
            "Verdict".into(),
        ],
        rows: comparisons
            .iter()
            .map(|c| {
                let (scale, unit) = shown(c.base.unit, c.base_summary.mean);
                // A difference of percentages is in points.
                let unit = if unit == "%" {
                    "% (difference in points)".to_string()
                } else {
                    unit
                };
                vec![
                    text(c.base.object_type),
                    text(&c.base.object),
                    text(&c.base.name),
                    text(unit),
                    number(c.base_summary.mean * scale),
                    number(c.scenario_summary.mean * scale),
                    number(c.difference.mean * scale),
                    number(c.difference.half_width * scale),
                    text(c.verdict.describe()),
                ]
            })
            .collect(),
    }]
}

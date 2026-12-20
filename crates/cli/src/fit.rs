//! `simulancer fit`: suggests a distribution for a column of observed
//! durations, printed as the expression a model takes, ready to paste. The
//! fitting itself is [`simulancer_model::fitting`], which the model also
//! uses for a distribution fitted when it loads.

use std::fs;
use std::path::Path;

pub use simulancer_model::fitting::{Candidate, fit, short};

/// Above this many values, `empirical(...)` would make the model unreadable:
/// the page and `fit --json` offer only the fitted distributions.
pub const EMPIRICAL_MAX: usize = 1000;

/// The values of one column of a CSV file (or a plain list, one per line),
/// or of a workbook's sheet: `times.xlsx` (the first sheet) or
/// `times.xlsx#Stopwatch`, as a model names it. `column` is a header name or
/// a 1-based position; without it, the file must have a single column. A
/// first row that isn't numeric is a header.
pub fn read_column(path: &Path, column: Option<&str>) -> Result<Vec<f64>, String> {
    let name = path.display().to_string();
    let text = if crate::workbook::is_workbook(&name) {
        let (file, _) = crate::workbook::split(&name);
        let bytes = fs::read(file).map_err(|e| format!("can't read {file}: {e}"))?;
        crate::workbook::read_data(&name, bytes)?
    } else {
        fs::read_to_string(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::InvalidData => format!(
                "{name} isn't text: give a CSV file, a plain list or an Excel workbook (.xlsx)"
            ),
            _ => format!("can't read {name}: {e}"),
        })?
    };
    parse_column(&text, &name, column)
}

/// The columns of a CSV text: the header's names, or `1`, `2`... when the
/// first row is already data.
pub fn columns(text: &str) -> Vec<String> {
    simulancer_model::data_columns(text)
}

/// [`read_column`] on text already read; `name` is the file's name, for messages.
pub fn parse_column(text: &str, name: &str, column: Option<&str>) -> Result<Vec<f64>, String> {
    let values = simulancer_model::parse_column(text, name, column, "--column")?;
    if values.len() < 2 {
        return Err(format!(
            "{} needs at least two values to fit, has {}",
            name,
            values.len()
        ));
    }
    Ok(values)
}

/// The data's own summary: mean, sd, min, max.
pub fn describe(values: &[f64]) -> (f64, f64, f64, f64) {
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let sd = (values.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    (mean, sd, min, max)
}

/// `empirical(...)` of the values as they are, in `unit`.
pub fn empirical(values: &[f64], unit: &str) -> String {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let items: Vec<String> = sorted
        .iter()
        .map(|v| format!("{} {unit}", short(*v)))
        .collect();
    format!("empirical({})", items.join(", "))
}

/// What to tell about a fit: the best candidate far from the data, too few
/// values to tell distributions apart.
pub fn warnings(candidates: &[Candidate], count: usize) -> Vec<String> {
    let mut out = Vec::new();
    if candidates.first().is_some_and(|best| best.p < 0.05) {
        out.push(
            "even the best fit is far from the data (p < 0.05): consider `--empirical`, which uses the values as they are"
                .to_string(),
        );
    }
    if count < 30 {
        out.push(format!(
            "{count} values are few for telling distributions apart; collect more if you can"
        ));
    }
    out
}

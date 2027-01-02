//! Fitting distributions to observed data, for the Modeling page.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fit;

use super::errors::error;

/// The largest CSV the Modeling page may send to be fitted.
pub(super) const FIT_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Deserialize)]
pub(super) struct FitRequest {
    /// The file's name, for messages.
    #[serde(default)]
    name: Option<String>,
    /// The file's contents: CSV, or one value per line.
    #[serde(default)]
    text: String,
    /// An Excel workbook's bytes in base64, in place of `text`.
    #[serde(default)]
    base64: Option<String>,
    /// The workbook's sheet; needed with several sheets of data.
    #[serde(default)]
    sheet: Option<String>,
    /// A header name or a 1-based position; needed with several columns.
    #[serde(default)]
    column: Option<String>,
    /// The unit the values are in: s, min, h or d.
    #[serde(default = "default_fit_unit")]
    unit: String,
}

fn default_fit_unit() -> String {
    "min".into()
}

/// `simulancer fit` for the Modeling page: the file's columns, and once one
/// is chosen (or there's only one), the ranked candidates.
pub(super) async fn fit_data(Json(mut request): Json<FitRequest>) -> Response {
    if !["s", "min", "h", "d"].contains(&request.unit.as_str()) {
        return error(
            StatusCode::BAD_REQUEST,
            format!("the unit is s, min, h or d, got `{}`", request.unit),
        );
    }
    let name = request.name.as_deref().unwrap_or("the file");
    // A workbook: the sheet asked for, or the only one with data; with
    // several, the page asks which.
    let mut sheets: Option<(Vec<String>, String)> = None;
    if let Some(b64) = &request.base64 {
        let all =
            match crate::workbook::decode_base64(b64).and_then(|b| crate::workbook::sheets(&b)) {
                Ok(all) => all,
                Err(e) => return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name}: {e}")),
            };
        let with_data: Vec<(String, String)> = all
            .into_iter()
            .filter(|(_, t)| !t.trim().is_empty())
            .collect();
        let names: Vec<String> = with_data.iter().map(|(n, _)| n.clone()).collect();
        let picked = match &request.sheet {
            Some(s) => with_data.into_iter().find(|(n, _)| n == s),
            None if with_data.len() == 1 => with_data.into_iter().next(),
            None if with_data.is_empty() => {
                return error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    format!("{name} has no sheet with data"),
                );
            }
            None => {
                return Json(
                    json!({ "sheets": names, "sheet": null, "columns": [], "column": null }),
                )
                .into_response();
            }
        };
        let Some((sheet, text)) = picked else {
            return error(
                StatusCode::UNPROCESSABLE_ENTITY,
                format!(
                    "{name} has no sheet `{}` with data",
                    request.sheet.unwrap_or_default()
                ),
            );
        };
        request.text = text;
        sheets = Some((names, sheet));
    }
    let columns = fit::columns(&request.text);
    if columns.is_empty() {
        return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name} is empty"));
    }
    let column = match request.column {
        Some(c) => c,
        None if columns.len() == 1 => columns[0].clone(),
        // Let the page ask which column.
        None => {
            let mut answer = json!({ "columns": columns, "column": null });
            if let Some((names, sheet)) = &sheets {
                answer["sheets"] = json!(names);
                answer["sheet"] = json!(sheet);
            }
            return Json(answer).into_response();
        }
    };
    let values = match fit::parse_column(&request.text, name, Some(&column)) {
        Ok(values) => values,
        Err(message) => return error(StatusCode::UNPROCESSABLE_ENTITY, message),
    };
    let unit = &request.unit;
    let (mean, sd, min, max) = fit::describe(&values);
    let candidates: Vec<Value> = fit::fit(&values, unit)
        .iter()
        .map(|c| {
            json!({
                "expression": c.expression,
                "ks": c.ks,
                "p": c.p,
                "mean": format!("{} {unit}", fit::short(c.mean)),
                "sd": format!("{} {unit}", fit::short(c.sd)),
            })
        })
        .collect();
    let t = |v: f64| format!("{} {unit}", fit::short(v));
    let mut answer = json!({
        "columns": columns,
        "column": column,
        "count": values.len(),
        "mean": t(mean),
        "sd": t(sd),
        "min": t(min),
        "max": t(max),
        "candidates": candidates,
        "empirical": (values.len() <= fit::EMPIRICAL_MAX).then(|| fit::empirical(&values, unit)),
        "empirical_max": fit::EMPIRICAL_MAX,
    });
    if let Some((names, sheet)) = sheets {
        answer["sheets"] = json!(names);
        answer["sheet"] = json!(sheet);
    }
    Json(answer).into_response()
}

//! Results as Excel workbooks, made on request.

use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::results::measures::Measure;

use super::AppState;
use super::errors::error;
use super::load::exposed_in;

/// An Excel workbook to download, named for what it holds.
fn workbook_response(sheets: &[crate::results::excel::Sheet], file: &str) -> Response {
    match crate::results::excel::write(sheets) {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, XLSX.to_string()),
                (header::CONTENT_DISPOSITION, attachment(file)),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => error(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("can't write the workbook: {e}"),
        ),
    }
}

pub(super) const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";

/// The header that downloads a file under a name. Headers are ASCII: a name
/// with accents goes percent-encoded (RFC 6266), after a plain one for
/// whatever doesn't read that.
fn attachment(file: &str) -> String {
    let plain = file.replace(|c: char| !c.is_ascii(), "_");
    if plain == file {
        return format!("attachment; filename=\"{file}\"");
    }
    let mut encoded = String::new();
    for b in file.bytes() {
        if b.is_ascii_alphanumeric() || b"-._".contains(&b) {
            encoded.push(char::from(b));
        } else {
            encoded += &format!("%{b:02X}");
        }
    }
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{encoded}")
}

/// A file name from what people see: letters, digits and dashes.
fn file_slug(text: &str) -> String {
    let slug: String = text
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    slug.split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Every measure with its summary over the replications.
fn summarized(measures: &[Measure]) -> Vec<(Measure, simulancer_engine::stats::Summary)> {
    measures
        .iter()
        .map(|m| {
            (
                m.clone(),
                simulancer_engine::stats::Summary::of(
                    &m.values,
                    crate::results::output::CONFIDENCE,
                ),
            )
        })
        .collect()
}

/// A finished run as a workbook: the project's key results, every measure
/// and every replication (#218).
pub(super) fn run_workbook(state: &AppState, id: &str) -> Response {
    let job = state
        .jobs
        .lock()
        .expect("jobs lock")
        .iter()
        .find(|j| j.id == id)
        .cloned();
    let Some(job) = job else {
        return error(StatusCode::NOT_FOUND, format!("no run `{id}`"));
    };
    let Some(measures) = job.measures.clone() else {
        return error(
            StatusCode::NOT_FOUND,
            format!("run `{id}` has no results (yet)"),
        );
    };
    let summaries = summarized(&measures);
    let version = (job.version != "working").then_some(job.version.as_str());
    let specs = exposed_in(&state.projects, &job.project, version)
        .map(|(exposed, _)| exposed.results)
        .unwrap_or_default();
    let key: Vec<crate::results::excel::Key> = specs
        .iter()
        .filter_map(|spec| {
            let (m, s) = summaries
                .iter()
                .find(|(m, _)| m.object == spec.object && m.name == spec.measure)?;
            Some(crate::results::excel::Key {
                label: &spec.label,
                measure: m,
                summary: *s,
            })
        })
        .collect();
    workbook_response(
        &crate::results::excel::run_sheets(&summaries, &key),
        &format!("{}.xlsx", file_slug(&job.label)),
    )
}

/// A finished comparison as a workbook: each alternative's key results
/// against the current setup, and every measure of each.
pub(super) async fn comparison_workbook(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
) -> Response {
    let comparison = state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .iter()
        .find(|c| c.id == id)
        .cloned();
    let Some(c) = comparison else {
        return error(StatusCode::NOT_FOUND, format!("no comparison `{id}`"));
    };
    let jobs = state.jobs.lock().expect("jobs lock").clone();
    let value = c.to_json(&jobs);
    if value["status"] != "done" {
        return error(
            StatusCode::CONFLICT,
            format!("comparison `{id}` hasn't finished"),
        );
    }
    let units = |object: &str, measure: &str| {
        c.exposed
            .results
            .iter()
            .find(|r| r.object == object && r.measure == measure)
            .map(|r| r.unit)
    };
    let mut sheets = crate::results::excel::comparison_sheets(&value, &units);
    // Every measure of each alternative, a sheet each.
    let mut names: Vec<String> = sheets.iter().map(|s| s.name.clone()).collect();
    for item in &c.items {
        let Some(measures) = jobs
            .iter()
            .find(|j| j.id == item.run)
            .and_then(|j| j.measures.clone())
        else {
            continue;
        };
        let Some(mut sheet) = crate::results::excel::run_sheets(&summarized(&measures), &[])
            .into_iter()
            .find(|s| s.name == "Measures")
        else {
            continue;
        };
        sheet.name = crate::results::excel::sheet_name(&item.name, &names);
        names.push(sheet.name.clone());
        sheets.push(sheet);
    }
    workbook_response(
        &sheets,
        &format!("{}-comparison.xlsx", file_slug(&c.project)),
    )
}

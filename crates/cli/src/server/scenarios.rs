//! Managers' scenarios.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::projects::decisions::Exposed;

use super::AppState;
use super::errors::{error, not_found_or_bad};
use super::load::{LoadProblem, exposed, load};
use super::projects::VersionQuery;

/// A scenario as the API shows it: with what it changes, in words.
fn scenario_json(
    scenario: &crate::projects::scenarios::Scenario,
    exposed: Option<&Exposed>,
) -> Value {
    let mut value = json!(scenario);
    value["summary"] = json!(exposed.map(|e| e.describe(&scenario.decisions)));
    value
}

pub(super) async fn list_scenarios(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<VersionQuery>,
) -> Response {
    if let Err(e) = state.projects.dir(&id) {
        return not_found_or_bad(e);
    }
    let version = match query.version.as_deref() {
        None => None,
        Some(v) => match state.projects.version_tag(&id, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
    };
    let scenarios = match state.scenarios.list(&id) {
        Ok(s) => s,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    let mut described = std::collections::HashMap::new();
    let list: Vec<Value> = scenarios
        .iter()
        .filter(|s| version.as_ref().is_none_or(|v| &s.version == v))
        .map(|s| {
            let exposed = described
                .entry(s.version.clone())
                .or_insert_with(|| exposed(&state, &id, Some(&s.version)).ok().map(|(e, _)| e));
            scenario_json(s, exposed.as_ref())
        })
        .collect();
    Json(json!({ "scenarios": list })).into_response()
}

/// Checks a manager's picks against a published version: the changes they
/// make, or why they can't be used.
pub(super) fn check_picks(
    state: &AppState,
    id: &str,
    version: &str,
    picks: &Map<String, Value>,
) -> Result<(Exposed, Map<String, Value>), LoadProblem> {
    let (exposed, _) = exposed(state, id, Some(version)).map_err(LoadProblem::Request)?;
    let changes = exposed.changes_for(picks).map_err(|message| {
        LoadProblem::Invalid(vec![
            json!({ "change": null, "file": null, "line": null, "column": null, "message": message }),
        ])
    })?;
    load(state, id, Some(version), &changes)?;
    Ok((exposed, changes))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewScenario {
    name: Option<String>,
    /// `latest` (the default) or `vN`; stored as the version's name.
    version: Option<String>,
    #[serde(default)]
    decisions: Map<String, Value>,
}

pub(super) async fn create_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath(id): UrlPath<String>,
    Json(body): Json<NewScenario>,
) -> Response {
    let version = match state
        .projects
        .version_tag(&id, body.version.as_deref().unwrap_or("latest"))
    {
        Ok(tag) => tag,
        Err(e) => return not_found_or_bad(e),
    };
    let exposed = match check_picks(&state, &id, &version, &body.decisions) {
        Ok((exposed, _)) => exposed,
        Err(problem) => return problem.into_response(),
    };
    let name = match body.name.as_deref().map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ => match exposed.describe(&body.decisions) {
            summary if summary.is_empty() => format!("As published in {version}"),
            summary => summary,
        },
    };
    match state.scenarios.add(&id, &name, &version, body.decisions) {
        Ok(scenario) => (
            StatusCode::CREATED,
            Json(scenario_json(&scenario, Some(&exposed))),
        )
            .into_response(),
        Err(e) => error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ScenarioUpdate {
    name: Option<String>,
    decisions: Option<Map<String, Value>>,
}

pub(super) async fn update_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath((id, scenario)): UrlPath<(String, String)>,
    Json(body): Json<ScenarioUpdate>,
) -> Response {
    let existing = match state.scenarios.get(&id, &scenario) {
        Ok(s) => s,
        Err(e) => return error(StatusCode::NOT_FOUND, e),
    };
    if body.name.as_deref().is_some_and(|n| n.trim().is_empty()) {
        return error(StatusCode::BAD_REQUEST, "a scenario needs a name");
    }
    let picks = body.decisions.as_ref().unwrap_or(&existing.decisions);
    let exposed = match check_picks(&state, &id, &existing.version, picks) {
        Ok((exposed, _)) => exposed,
        Err(problem) => return problem.into_response(),
    };
    match state.scenarios.update(
        &id,
        &scenario,
        body.name.as_deref().map(str::trim),
        body.decisions,
    ) {
        Ok(updated) => Json(scenario_json(&updated, Some(&exposed))).into_response(),
        Err(e) => error(StatusCode::NOT_FOUND, e),
    }
}

pub(super) async fn delete_scenario(
    State(state): State<Arc<AppState>>,
    UrlPath((id, scenario)): UrlPath<(String, String)>,
) -> Response {
    match state.scenarios.remove(&id, &scenario) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => error(StatusCode::NOT_FOUND, e),
    }
}

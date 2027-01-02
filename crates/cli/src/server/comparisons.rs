//! Comparisons: the current setup and its scenarios, run with the same random
//! numbers.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::compare::{compare_pair, plain};
use crate::projects::decisions::Exposed;
use crate::results::measures::Measure;

use super::access::Viewer;
use super::errors::{error, not_found_or_bad};
use super::load::load;
use super::queue::{Job, Status, enqueue, same_run};
use super::scenarios::check_picks;
use super::{AppState, no_project};

/// Where comparisons are kept, inside the runs folder.
pub(super) const COMPARISONS_DIR: &str = "comparisons";

/// Scenarios compared with the current setup of one published version. Each
/// is an ordinary run; replication r of every run uses the same random
/// numbers, so the differences are measured replication by replication.
#[derive(Clone)]
pub(super) struct ComparisonJob {
    pub(super) id: String,
    pub(super) project: String,
    pub(super) version: String,
    pub(super) exposed: Exposed,
    /// The current setup first, then the scenarios.
    pub(super) items: Vec<Item>,
}

/// What a comparison's file keeps; what the version exposes is read again.
#[derive(Serialize, Deserialize)]
pub(super) struct StoredComparison {
    pub(super) id: String,
    pub(super) project: String,
    pub(super) version: String,
    pub(super) items: Vec<Item>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Item {
    pub(super) name: String,
    /// The saved scenario's id, if it is one.
    scenario: Option<String>,
    decisions: Map<String, Value>,
    pub(super) run: String,
}

impl ComparisonJob {
    pub(super) fn to_json(&self, jobs: &[Job]) -> Value {
        let runs: Vec<Option<&Job>> = self
            .items
            .iter()
            .map(|i| jobs.iter().find(|j| j.id == i.run))
            .collect();
        let mut seen = Vec::new();
        let (mut done, mut total) = (0, 0);
        for job in runs.iter().flatten() {
            if !seen.contains(&&job.id) {
                seen.push(&job.id);
                done += job.progress.load(Ordering::Relaxed);
                total += job.total;
            }
        }
        let failed = self
            .items
            .iter()
            .zip(&runs)
            .find(|(_, j)| j.is_none_or(|j| j.status == Status::Failed));
        let status = if failed.is_some() {
            Status::Failed
        } else if runs.iter().flatten().all(|j| j.status == Status::Done) {
            Status::Done
        } else if runs.iter().flatten().all(|j| j.status == Status::Queued) {
            Status::Queued
        } else {
            Status::Running
        };
        let error = failed.map(|(item, job)| {
            format!(
                "{}: {}",
                item.name,
                job.and_then(|j| j.error.clone())
                    .unwrap_or_else(|| "the run is gone".into())
            )
        });
        let base = runs[0].and_then(|j| j.measures.clone());
        let scenarios: Vec<Value> = self
            .items
            .iter()
            .zip(&runs)
            .skip(1)
            .map(|(item, job)| {
                let results = match (&base, job.and_then(|j| j.measures.clone())) {
                    (Some(base), Some(measures)) if status == Status::Done => {
                        json!(
                            self.exposed
                                .results
                                .iter()
                                .filter_map(|spec| {
                                    let find = |list: &[Measure]| {
                                        list.iter()
                                            .find(|m| {
                                                m.object == spec.object && m.name == spec.measure
                                            })
                                            .cloned()
                                    };
                                    let (b, s) = (find(base)?, find(&measures)?);
                                    Some(plain::describe(spec, &compare_pair(b, &s)))
                                })
                                .collect::<Vec<_>>()
                        )
                    }
                    _ => Value::Null,
                };
                json!({
                    "name": item.name,
                    "scenario": item.scenario,
                    "decisions": item.decisions,
                    "summary": self.exposed.describe(&item.decisions),
                    "run": item.run,
                    "results": results,
                })
            })
            .collect();
        // With two scenarios or more: which alternative does best on each result.
        let ranking: Vec<Value> = if status == Status::Done && self.items.len() >= 3 {
            let names: Vec<String> = self
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| {
                    if i == 0 {
                        "the current setup".into()
                    } else {
                        item.name.clone()
                    }
                })
                .collect();
            self.exposed
                .results
                .iter()
                .filter_map(|spec| {
                    let values: Vec<Vec<f64>> = runs
                        .iter()
                        .map(|job| {
                            job.and_then(|j| j.measures.as_ref())
                                .and_then(|ms| {
                                    ms.iter()
                                        .find(|m| m.object == spec.object && m.name == spec.measure)
                                })
                                .map(|m| m.values.clone())
                                .unwrap_or_default()
                        })
                        .collect();
                    crate::compare::rank::rank(spec, &names, &values)
                })
                .collect()
        } else {
            Vec::new()
        };
        json!({
            "id": self.id,
            "project": self.project,
            "version": self.version,
            "status": status,
            "ranking": ranking,
            "progress": { "done": done, "total": total },
            "error": error,
            "replications": runs[0].map(|j| j.total),
            "current": { "name": self.items[0].name, "run": self.items[0].run },
            "results": self.exposed.results,
            "scenarios": scenarios,
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ScenarioRef {
    /// A saved scenario's id.
    Saved(String),
    /// Picks given in the request.
    Inline {
        name: Option<String>,
        #[serde(default)]
        decisions: Map<String, Value>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompareRequest {
    project: String,
    /// `latest` or `vN`. Defaults to the saved scenarios' version, or `latest`.
    version: Option<String>,
    scenarios: Vec<ScenarioRef>,
    /// Overrides the model's number of replications.
    replications: Option<u32>,
}

const MAX_SCENARIOS: usize = 12;

pub(super) async fn start_comparison(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
    Json(request): Json<CompareRequest>,
) -> Response {
    let project = request.project.as_str();
    if !viewer.may(project).simulation {
        return error(
            StatusCode::FORBIDDEN,
            no_project(project, "its Simulation page"),
        );
    }
    if request.scenarios.is_empty() || request.scenarios.len() > MAX_SCENARIOS {
        return error(
            StatusCode::BAD_REQUEST,
            format!("compare 1 to {MAX_SCENARIOS} scenarios with the current setup"),
        );
    }
    if request.replications == Some(0) {
        return error(StatusCode::BAD_REQUEST, "`replications` must be at least 1");
    }
    // The saved scenarios, and the version they were all made on.
    let mut saved = Vec::new();
    for r in &request.scenarios {
        if let ScenarioRef::Saved(id) = r {
            match state.scenarios.get(project, id) {
                Ok(s) => saved.push(s),
                Err(e) => return error(StatusCode::NOT_FOUND, e),
            }
        }
    }
    let requested = match request.version.as_deref() {
        Some(v) => match state.projects.version_tag(project, v) {
            Ok(tag) => Some(tag),
            Err(e) => return not_found_or_bad(e),
        },
        None => None,
    };
    let mut versions: Vec<&str> = saved.iter().map(|s| s.version.as_str()).collect();
    versions.extend(requested.as_deref());
    versions.sort_unstable();
    versions.dedup();
    let version = match versions.as_slice() {
        [] => match state.projects.version_tag(project, "latest") {
            Ok(tag) => tag,
            Err(e) => return not_found_or_bad(e),
        },
        [one] => one.to_string(),
        several => {
            return error(
                StatusCode::BAD_REQUEST,
                format!(
                    "these scenarios were made on different versions ({}); compare scenarios of one version at a time",
                    several.join(", ")
                ),
            );
        }
    };

    let mut wanted = vec![("Current setup".to_string(), None, Map::new())];
    let mut saved = saved.into_iter();
    for r in request.scenarios {
        wanted.push(match r {
            ScenarioRef::Saved(_) => {
                let s = saved.next().expect("one per saved reference");
                (s.name, Some(s.id), s.decisions)
            }
            ScenarioRef::Inline { name, decisions } => (
                name.unwrap_or_else(|| format!("Scenario {}", wanted.len())),
                None,
                decisions,
            ),
        });
    }
    let mut exposed_found = None;
    let mut items = Vec::new();
    for (name, scenario, picks) in wanted {
        let (exposed, changes) = match check_picks(&state, project, &version, &picks) {
            Ok(found) => found,
            Err(problem) => return problem.into_response(),
        };
        let mut loaded = match load(&state, project, Some(&version), &changes) {
            Ok(l) => l,
            Err(problem) => return problem.into_response(),
        };
        // Comparisons compare scenarios; resampling the observed data is for a run of its own.
        loaded.model.spec.experiment.input_resamples = None;
        if let Err(e) = state.within_limits(&loaded.model, request.replications) {
            return error(StatusCode::UNPROCESSABLE_ENTITY, format!("{name}: {e}"));
        }
        let run = match same_run(&state, project, &version, &loaded, request.replications) {
            Some(id) => id,
            None => {
                let label = format!("{} {version} · {name}", loaded.project.name);
                match enqueue(
                    &state,
                    project,
                    version.clone(),
                    label,
                    loaded,
                    request.replications,
                ) {
                    Ok(id) => id,
                    Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e),
                }
            }
        };
        exposed_found = Some(exposed);
        items.push(Item {
            name,
            scenario,
            decisions: picks,
            run,
        });
    }
    let comparison = ComparisonJob {
        id: format!("c{}", state.next_id.fetch_add(1, Ordering::Relaxed)),
        project: project.to_string(),
        version,
        exposed: exposed_found.unwrap_or_default(),
        items,
    };
    let stored = StoredComparison {
        id: comparison.id.clone(),
        project: comparison.project.clone(),
        version: comparison.version.clone(),
        items: comparison.items.clone(),
    };
    let dir = state.runs.join(COMPARISONS_DIR);
    if let Err(e) = fs::create_dir_all(&dir).and_then(|()| {
        fs::write(
            dir.join(format!("{}.json", stored.id)),
            serde_json::to_string_pretty(&stored).expect("a comparison is plain data"),
        )
    }) {
        eprintln!(
            "comparison {} won't be kept after a restart: {e}",
            stored.id
        );
    }
    let body = comparison.to_json(&state.jobs.lock().expect("jobs lock"));
    state
        .comparisons
        .lock()
        .expect("comparisons lock")
        .push(comparison);
    (StatusCode::ACCEPTED, Json(body)).into_response()
}

pub(super) async fn list_comparisons(
    State(state): State<Arc<AppState>>,
    axum::Extension(viewer): axum::Extension<Viewer>,
) -> Response {
    let comparisons = state.comparisons.lock().expect("comparisons lock").clone();
    let jobs = state.jobs.lock().expect("jobs lock");
    let list: Vec<Value> = comparisons
        .iter()
        .rev()
        .filter(|c| viewer.may(&c.project).simulation)
        .map(|c| c.to_json(&jobs))
        .collect();
    Json(json!({ "comparisons": list })).into_response()
}

pub(super) async fn get_comparison(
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
    match comparison {
        Some(c) => Json(c.to_json(&state.jobs.lock().expect("jobs lock"))).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no comparison `{id}`")),
    }
}

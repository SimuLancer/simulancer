//! Loading a project's model, with changes applied, and what it exposes.

use std::collections::BTreeMap;

use axum::response::Response;
use serde_json::{Map, Value, json};
use simulancer_model::{DataFiles, Diagnostic, Layout, Model, ScenarioError};

use crate::projects::decisions::{self, Exposed, Target};
use crate::projects::{ProjectFile, Projects};
use crate::results::measures::{self, Measure};

use super::AppState;
use super::errors::{invalid, not_found_or_bad, problem};

/// A project's model at a version, with changes applied and checked.
pub(super) struct Loaded {
    pub(super) project: ProjectFile,
    pub(super) model: Model,
    /// The model as YAML: the file itself, or the file with the changes applied.
    pub(super) text: String,
    pub(super) layout: Option<Layout>,
    /// The data files the model read: path and contents.
    pub(super) data: Vec<(String, String)>,
}

/// Reads the data files a project's model names (`file:`), at a version or
/// from the working copy, and keeps what it read: a run stores them with
/// its results.
pub(crate) struct ProjectData<'a> {
    pub(super) projects: &'a Projects,
    pub(super) id: &'a str,
    pub(super) version: Option<&'a str>,
    pub(super) read: std::cell::RefCell<BTreeMap<String, String>>,
}

impl DataFiles for ProjectData<'_> {
    fn read(&self, path: &str) -> Result<String, String> {
        simulancer_model::check_data_path(path)?;
        if let Some(text) = self.read.borrow().get(path) {
            return Ok(text.clone());
        }
        let (file, _) = crate::workbook::split(path);
        let bytes = self
            .projects
            .read_optional_bytes(self.id, self.version, file)?
            .ok_or_else(|| format!("the project has no data file `{file}`"))?;
        let text = crate::workbook::read_data(path, bytes)?;
        self.read.borrow_mut().insert(path.into(), text.clone());
        Ok(text)
    }
}

/// Why a project's model couldn't be loaded.
pub(super) enum LoadProblem {
    /// The request can't be served (no such project or version): a message.
    Request(String),
    /// The model has errors.
    Invalid(Vec<Value>),
}

impl LoadProblem {
    pub(super) fn into_response(self) -> Response {
        match self {
            LoadProblem::Request(message) => not_found_or_bad(message),
            LoadProblem::Invalid(problems) => invalid(problems),
        }
    }
}

/// Loads `id` at `version` (`None`: the working copy) with `changes` applied.
pub(super) fn load(
    state: &AppState,
    id: &str,
    version: Option<&str>,
    changes: &Map<String, Value>,
) -> Result<Loaded, LoadProblem> {
    load_with(state, id, version, changes, None)
}

/// Like [`load`], with a whole new layout (as JSON) instead of the saved one.
pub(super) fn load_with(
    state: &AppState,
    id: &str,
    version: Option<&str>,
    changes: &Map<String, Value>,
    layout: Option<&Value>,
) -> Result<Loaded, LoadProblem> {
    let fail = |e: String| Err(LoadProblem::Request(e));
    let project = match state.projects.project_file(id, version) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    let base = match state.projects.read(id, version, &project.model) {
        Ok(text) => text,
        Err(e) => return fail(e),
    };
    let model_file = project.model.clone();
    let data = ProjectData::new(&state.projects, id, version);
    let (model, text) = if changes.is_empty() {
        match simulancer_model::load_with_data(&base, &data) {
            Ok(model) => (model, base),
            Err(e) => {
                return Err(LoadProblem::Invalid(
                    e.diagnostics()
                        .iter()
                        .map(|d| problem(None, Some(&model_file), d))
                        .collect(),
                ));
            }
        }
    } else {
        apply_changes(&base, &model_file, changes, &data).map_err(LoadProblem::Invalid)?
    };
    // Expected results and observed values that can't be read are model errors too.
    let unreadable = [
        crate::checks::expect::resolve(&model).err(),
        crate::checks::observed::resolve(&model).err(),
    ];
    if let Some(problems) = unreadable.into_iter().flatten().reduce(|mut a, b| {
        a.extend(b);
        a
    }) {
        return Err(LoadProblem::Invalid(
            problems
                .into_iter()
                .map(|message| {
                    json!({ "change": null, "file": model_file, "line": null, "column": null, "message": message })
                })
                .collect(),
        ));
    }
    let layout_source = match layout {
        Some(tree) => Ok(Some(layout_text(tree, &project.model))),
        None => state
            .projects
            .read_optional(id, version, &project.layout_file()),
    };
    let layout = match layout_source {
        Ok(None) => None,
        Ok(Some(source)) => match simulancer_model::load_layout(&source, &model) {
            Ok((layout, _warnings)) => Some(layout),
            Err(e) => {
                let file = project.layout_file();
                return Err(LoadProblem::Invalid(
                    e.diagnostics()
                        .iter()
                        .map(|d| problem(None, Some(&file), d))
                        .collect(),
                ));
            }
        },
        Err(e) => return fail(e),
    };
    Ok(Loaded {
        project,
        model,
        text,
        layout,
        data: data.files(),
    })
}

/// A layout given as JSON (as `layout.json` or the file's own shape) as
/// layout file text.
pub(super) fn layout_text(tree: &Value, model_file: &str) -> String {
    let mut tree = tree.clone();
    if let Some(map) = tree.as_object_mut() {
        // First in the file, as in every other.
        map.shift_remove("format");
        map.shift_insert(0, "format".into(), json!(simulancer_model::LAYOUT_FORMAT));
        map.insert("model".into(), json!(model_file));
        map.entry("units").or_insert(json!("m"));
        // Drop empty fields (`"model": null` on objects), and a fleet with
        // nothing to say.
        for section in ["objects", "conveyors", "vehicles", "entities", "resources"] {
            if let Some(items) = map.get_mut(section).and_then(Value::as_object_mut) {
                for item in items.values_mut().filter_map(Value::as_object_mut) {
                    item.retain(|_, v| !v.is_null());
                }
                items.retain(|_, v| v.as_object().is_none_or(|o| !o.is_empty()));
            }
        }
        for section in ["vehicles", "entities", "resources"] {
            if map
                .get(section)
                .and_then(Value::as_object)
                .is_some_and(|v| v.is_empty())
            {
                map.remove(section);
            }
        }
    }
    simulancer_model::to_yaml(&tree)
}

/// Applies changes (dotted path -> value) to a model's source. Errors name
/// the change they come from, so a UI can mark the right field.
pub(super) fn apply_changes(
    base: &str,
    model_file: &str,
    changes: &Map<String, Value>,
    data: &dyn DataFiles,
) -> Result<(Model, String), Vec<Value>> {
    let one = |message: String| vec![json!({ "change": null, "file": null, "message": message })];
    if let Some(key) = changes.keys().find(|k| {
        k.is_empty()
            || !k
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ':'))
    }) {
        return Err(one(format!(
            "`{key}` is not a change path (names separated by dots)"
        )));
    }
    // The model keeps its own name: a scenario named after it.
    let name = simulancer_model::to_tree(base)
        .ok()
        .and_then(|t| t.get("name").and_then(Value::as_str).map(String::from))
        .unwrap_or_else(|| "model".into());
    let mut text = format!(
        "format: {}\nname: {}\nbase: {}\nchanges:\n",
        simulancer_model::SCENARIO_FORMAT,
        json!(name),
        json!(model_file)
    );
    let first_change_line = text.lines().count() as u64 + 1;
    // Quoted, since a period of the day (`...capacity.11:00-14:00`) has
    // colons in it.
    for (path, value) in changes {
        text += &format!("  {}: {value}\n", json!(path));
    }
    let keys: Vec<&String> = changes.keys().collect();
    let located = |diagnostics: &[Diagnostic]| -> Vec<Value> {
        diagnostics
            .iter()
            .map(|d| {
                let change = d
                    .position
                    .and_then(|p| p.line.checked_sub(first_change_line))
                    .and_then(|i| keys.get(i as usize))
                    .map(|k| k.as_str());
                let mut problem = problem(change, None, &Diagnostic::new(None, d.message.clone()));
                problem["path"] = json!(d.path);
                problem["span"] =
                    json!(d.span.map(|s| json!({ "start": s.start, "length": s.len })));
                problem
            })
            .collect()
    };
    let scenario = simulancer_model::parse_scenario(&text).map_err(|e| located(e.diagnostics()))?;
    match simulancer_model::load_scenario_with_data(&scenario, base, data) {
        Ok(model) => {
            let merged =
                simulancer_model::merge(&scenario, base).map_err(|e| located(e.diagnostics()))?;
            Ok((model, merged.text))
        }
        Err(ScenarioError::Scenario(e)) => Err(located(e.diagnostics())),
        Err(ScenarioError::Base(e)) => Err(e
            .diagnostics()
            .iter()
            .map(|d| problem(None, Some(model_file), d))
            .collect()),
    }
}

/// What a project exposes to managers at a version, and the problems with it.
pub(super) fn exposed(
    state: &AppState,
    id: &str,
    version: Option<&str>,
) -> Result<(Exposed, Vec<String>), String> {
    exposed_in(&state.projects, id, version)
}

pub(super) fn exposed_in(
    projects: &Projects,
    id: &str,
    version: Option<&str>,
) -> Result<(Exposed, Vec<String>), String> {
    let project = projects.project_file(id, version)?;
    let source = projects.read(id, version, &project.model)?;
    let (exposed, problems, _) =
        read_exposed(&project, &source, &ProjectData::new(projects, id, version));
    Ok((exposed, problems))
}

/// What a project file exposes for a model's source, the problems with it,
/// and the measures the model reports (none if the model has errors).
pub(super) fn read_exposed(
    project: &ProjectFile,
    source: &str,
    data: &dyn DataFiles,
) -> (Exposed, Vec<String>, Vec<Measure>) {
    let model = simulancer_model::load_with_data(source, data).ok();
    let measures = model
        .as_ref()
        .map(|m| measures::collect(&m.spec, &m.outputs, &[]));
    let try_changes = |changes: &Map<String, Value>| -> Result<(), String> {
        apply_changes(source, &project.model, changes, data)
            .map(|_| ())
            .map_err(|errors| {
                errors
                    .iter()
                    .map(|e| match (e["change"].as_str(), e["message"].as_str()) {
                        (Some(change), Some(message)) => format!("`{change}`: {message}"),
                        (None, Some(message)) => message.to_string(),
                        _ => e.to_string(),
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            })
    };
    let words = model.as_ref().map(|m| m.words.clone()).unwrap_or_default();
    let target = measures.as_ref().map(|measures| Target {
        source,
        measures,
        try_changes: &try_changes,
        words: &words,
    });
    let (exposed, problems) =
        decisions::read(&project.decisions, &project.results, target.as_ref());
    (exposed, problems, measures.unwrap_or_default())
}

/// The measures a model reports, for picking results.
pub(super) fn measures_json(measures: &[Measure]) -> Value {
    json!(
        measures
            .iter()
            .map(|m| json!({ "object_type": m.object_type, "object": m.object, "measure": m.name, "unit": m.unit }))
            .collect::<Vec<_>>()
    )
}

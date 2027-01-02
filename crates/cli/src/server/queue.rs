//! Runs: the queue they wait in, one at a time, and what each keeps on disk.

use std::fs;
use std::panic::{self, AssertUnwindSafe};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use simulancer_model::{Layout, Model};

use crate::checks::precision::KeyResult;
use crate::projects::Projects;
use crate::results::measures::{self, Measure};
use crate::runner::{self, RunOptions};

use super::AppState;
use super::comparisons::{COMPARISONS_DIR, ComparisonJob, StoredComparison};
use super::load::{Loaded, exposed_in};

/// A run's folder name: `<seconds>-<n>`. Returns `n`.
pub(super) fn run_number(name: &str) -> Option<u64> {
    let (a, b) = name.split_once('-')?;
    (!a.is_empty() && a.chars().all(|c| c.is_ascii_digit()))
        .then(|| b.parse().ok())
        .flatten()
}

/// The finished runs and the comparisons an earlier start left in `runs`, and
/// the next free id number. A run folder without a `run.json` (it was queued or
/// running when the server stopped) is removed. One this version can't read
/// (written by another one, or damaged) is kept, out of the list: its results
/// are still good. Anything not named like a run is left alone.
pub(super) fn restore(runs: &Path, projects: &Projects) -> (Vec<Job>, Vec<ComparisonJob>, u64) {
    let mut jobs = Vec::new();
    let mut removed = 0;
    let mut unreadable = Vec::new();
    let mut next = 1;
    for entry in fs::read_dir(runs).into_iter().flatten().flatten() {
        let path = entry.path();
        let Some(n) = entry.file_name().to_str().and_then(run_number) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        // Only a missing record says it's unfinished: one that can't be looked
        // at now (a folder's permissions, say) may be there.
        if matches!(path.join(RUN_RECORD).try_exists(), Ok(false)) {
            if fs::remove_dir_all(&path).is_ok() {
                removed += 1;
            }
            continue;
        }
        next = next.max(n + 1);
        match read_run(&path) {
            Ok(job) => jobs.push((job.queued_at, n, job)),
            Err(e) => unreadable.push(format!("{}: {e}", path.display())),
        }
    }
    if removed > 0 {
        let runs = if removed == 1 { "run" } else { "runs" };
        println!("removed {removed} unfinished {runs} from an earlier start");
    }
    if !unreadable.is_empty() {
        unreadable.sort();
        eprintln!("finished runs this version can't read, kept on disk but out of the list:");
        for run in &unreadable {
            eprintln!("  {run}");
        }
    }
    jobs.sort_by_key(|(at, n, _)| (*at, *n));
    let jobs: Vec<Job> = jobs.into_iter().map(|(_, _, job)| job).collect();

    let mut comparisons = Vec::new();
    for entry in fs::read_dir(runs.join(COMPARISONS_DIR))
        .into_iter()
        .flatten()
        .flatten()
    {
        let Some(stored) = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| serde_json::from_str::<StoredComparison>(&text).ok())
        else {
            continue;
        };
        let Some(n) = stored
            .id
            .strip_prefix('c')
            .and_then(|n| n.parse::<u64>().ok())
        else {
            continue;
        };
        // What the version exposes is read again; a deleted project's comparisons stay out.
        let Ok((exposed, _)) = exposed_in(projects, &stored.project, Some(&stored.version)) else {
            continue;
        };
        next = next.max(n + 1);
        comparisons.push((
            n,
            ComparisonJob {
                id: stored.id,
                project: stored.project,
                version: stored.version,
                exposed,
                items: stored.items,
            },
        ));
    }
    comparisons.sort_by_key(|(n, _)| *n);
    let comparisons = comparisons.into_iter().map(|(_, c)| c).collect();
    (jobs, comparisons, next)
}

/// Keeps the model a run ran, and the data files it read (under
/// `inputs/`, at their paths), next to its results.
fn write_model(dir: &Path, job: &Job) -> std::io::Result<()> {
    fs::write(dir.join("model.yaml"), &job.model_text)?;
    for (path, text) in &job.data {
        let file = dir.join(RUN_INPUTS).join(path);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(file, text)?;
    }
    Ok(())
}

/// A finished run as its `run.json`, model and results describe it, or why it
/// can't be read.
fn read_run(dir: &Path) -> Result<Job, String> {
    let read = |file: &str| {
        fs::read_to_string(dir.join(file)).map_err(|e| format!("can't read {file}: {e}"))
    };
    let stored: StoredRun =
        serde_json::from_str(&read(RUN_RECORD)?).map_err(|e| format!("{RUN_RECORD}: {e}"))?;
    let model_text = read("model.yaml")?;
    let inputs = crate::files::KeptData(dir.join(RUN_INPUTS));
    let model = simulancer_model::load_with_data(&model_text, &inputs).map_err(|errors| {
        let first = errors.diagnostics().first();
        let why = first.map_or_else(|| "it has errors".to_string(), |d| d.message.clone());
        format!("model.yaml: {why}")
    })?;
    let (measures, done) = match stored.status {
        Status::Done => (
            Some(Arc::new(
                read_measures(&model, &dir.join("replications.csv"))
                    .ok_or("replications.csv doesn't have the model's measures")?,
            )),
            stored.total,
        ),
        Status::Failed => (None, 0),
        Status::Queued | Status::Running => {
            return Err(format!("{RUN_RECORD}: the run isn't finished"));
        }
    };
    Ok(Job {
        id: stored.id,
        label: stored.label,
        project: stored.project,
        version: stored.version,
        model,
        layout: None,
        model_text,
        data: Vec::new(),
        replications: stored.replications,
        total: stored.total,
        progress: Arc::new(AtomicU32::new(done)),
        cancel: Arc::new(AtomicBool::new(false)),
        status: stored.status,
        error: stored.error,
        files: stored.files,
        queued_at: stored.queued_at,
        measures,
        simulancer_version: stored.simulancer_version,
    })
}

/// A run's measures, one value per replication, from its `replications.csv`
/// (values there are written exactly, so comparisons come out the same).
fn read_measures(model: &Model, csv: &Path) -> Option<Vec<Measure>> {
    let mut measures = measures::collect(&model.spec, &model.outputs, &[]);
    let text = fs::read_to_string(csv).ok()?;
    for line in text.lines().skip(1) {
        let [replication, object_type, object, name, _, value] =
            <[&str; 6]>::try_from(line.split(',').collect::<Vec<_>>()).ok()?;
        let measure = measures
            .iter_mut()
            .find(|m| m.object_type == object_type && m.object == object && m.name == name)?;
        if replication.parse::<usize>().ok()? != measure.values.len() + 1 {
            return None;
        }
        measure.values.push(if value.is_empty() {
            f64::NAN
        } else {
            value.parse().ok()?
        });
    }
    Some(measures)
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Status {
    Queued,
    Running,
    Done,
    Failed,
}

#[derive(Clone)]
pub(super) struct Job {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) project: String,
    /// `working` (the engineer's current model) or a published version.
    pub(super) version: String,
    model: Model,
    layout: Option<Layout>,
    /// The exact model text that ran, kept with the results.
    model_text: String,
    /// The data files it read (path, contents), kept with the results too.
    data: Vec<(String, String)>,
    replications: Option<u32>,
    pub(super) total: u32,
    pub(super) progress: Arc<AtomicU32>,
    /// Set by `DELETE /runs/{id}` to stop a running run.
    pub(super) cancel: Arc<AtomicBool>,
    pub(super) status: Status,
    pub(super) error: Option<String>,
    files: Vec<String>,
    /// When it was asked for, in seconds since 1970 (shown as a date).
    queued_at: u64,
    /// Once done: every measure, one value per replication (for comparisons).
    pub(super) measures: Option<Arc<Vec<Measure>>>,
    /// The SimuLancer version that ran it (None: before runs kept it).
    simulancer_version: Option<String>,
}

/// This SimuLancer's version, which each run keeps.
pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// A finished run's file that brings it back after a restart.
pub(super) const RUN_RECORD: &str = "run.json";

/// What `run.json` keeps of a run; the model and the measures are read back
/// from `model.yaml` and `replications.csv` next to it.
#[derive(Serialize, Deserialize)]
struct StoredRun {
    id: String,
    label: String,
    project: String,
    version: String,
    replications: Option<u32>,
    total: u32,
    status: Status,
    error: Option<String>,
    files: Vec<String>,
    queued_at: u64,
    #[serde(default)]
    simulancer_version: Option<String>,
}

impl Job {
    /// Whether it ran a published version, not someone's work in progress.
    pub(super) fn published(&self) -> bool {
        self.version != "working"
    }

    fn stored(&self) -> StoredRun {
        StoredRun {
            id: self.id.clone(),
            label: self.label.clone(),
            project: self.project.clone(),
            version: self.version.clone(),
            replications: self.replications,
            total: self.total,
            status: self.status,
            error: self.error.clone(),
            files: self.files.clone(),
            queued_at: self.queued_at,
            simulancer_version: self.simulancer_version.clone(),
        }
    }

    pub(super) fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "label": self.label,
            "project": self.project,
            "version": self.version,
            "status": self.status,
            "progress": { "done": self.progress.load(Ordering::Relaxed), "total": self.total },
            "error": self.error,
            "files": self.files,
            "queued_at": self.queued_at,
        })
    }
}

/// Removes what a cancelled run wrote.
fn remove_cancelled(id: &str, out_dir: &Path) {
    if let Err(e) = fs::remove_dir_all(out_dir)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("can't remove cancelled run {id}'s folder: {e}");
    }
}

/// Runs `f`, turning a panic (a bug in SimuLancer) into an error that says so.
pub(super) fn caught<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    panic::catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| Err(internal_error(p.as_ref())))
}

/// The message of a run that stopped on a bug in SimuLancer, from the panic's payload.
fn internal_error(payload: &(dyn std::any::Any + Send)) -> String {
    let detail = payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    format!(
        "the run stopped on an error in SimuLancer itself ({detail}); please report it with the model at https://github.com/castle-suite/SimuLancer/issues"
    )
}

/// Where a run keeps the data files its model read, at their paths.
const RUN_INPUTS: &str = "inputs";

/// Queues a run and returns its id.
pub(super) fn enqueue(
    state: &AppState,
    project: &str,
    version: String,
    label: String,
    loaded: Loaded,
    replications: Option<u32>,
) -> Result<String, String> {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let id = format!("{secs}-{}", state.next_id.fetch_add(1, Ordering::Relaxed));
    let job = Job {
        id: id.clone(),
        label,
        project: project.to_string(),
        version,
        // Resampling the observed data runs the replications again for each resample.
        total: replications.unwrap_or(loaded.model.spec.experiment.replications)
            * (1 + loaded.model.spec.experiment.input_resamples.unwrap_or(0)),
        model: loaded.model,
        layout: loaded.layout,
        model_text: loaded.text,
        data: loaded.data,
        replications,
        progress: Arc::new(AtomicU32::new(0)),
        cancel: Arc::new(AtomicBool::new(false)),
        status: Status::Queued,
        error: None,
        files: Vec::new(),
        queued_at: secs,
        measures: None,
        simulancer_version: Some(VERSION.into()),
    };
    state.jobs.lock().expect("jobs lock").push(job);
    state
        .queue
        .send(id.clone())
        .map_err(|_| "the run queue has stopped".to_string())?;
    Ok(id)
}

/// A queued, running or finished run of exactly this model, to reuse. Not
/// one with its data resampled, whose total counts every resample's
/// replications, nor one of another SimuLancer version, whose results may
/// differ for reasons that aren't the scenario's.
pub(super) fn same_run(
    state: &AppState,
    project: &str,
    version: &str,
    loaded: &Loaded,
    replications: Option<u32>,
) -> Option<String> {
    let wanted = replications.unwrap_or(loaded.model.spec.experiment.replications);
    state
        .jobs
        .lock()
        .expect("jobs lock")
        .iter()
        .rev()
        .find(|j| {
            j.project == project
                && j.version == version
                && j.total == wanted
                && j.replications
                    .unwrap_or(j.model.spec.experiment.replications)
                    == wanted
                && j.simulancer_version.as_deref() == Some(VERSION)
                && j.status != Status::Failed
                && j.model_text == loaded.text
        })
        .map(|j| j.id.clone())
}

impl AppState {
    /// Whether a run of the project is queued or running.
    pub(super) fn has_unfinished_runs(&self, project: &str) -> bool {
        self.jobs
            .lock()
            .expect("jobs lock")
            .iter()
            .any(|j| j.project == project && matches!(j.status, Status::Queued | Status::Running))
    }

    /// Removes the finished runs and the comparisons of a project that no
    /// longer exists, from the lists and from disk, so a new project with the
    /// same id starts with none. Comparison files are read from disk, since a
    /// restart leaves an archived project's comparisons out of the list.
    pub(super) fn forget_project(&self, project: &str) -> Result<(), String> {
        self.comparisons
            .lock()
            .expect("comparisons lock")
            .retain(|c| c.project != project);
        let runs: Vec<String> = {
            let mut jobs = self.jobs.lock().expect("jobs lock");
            let (gone, kept) = std::mem::take(&mut *jobs).into_iter().partition(|j| {
                j.project == project && matches!(j.status, Status::Done | Status::Failed)
            });
            *jobs = kept;
            gone.into_iter().map(|j: Job| j.id).collect()
        };
        let mut problems = Vec::new();
        for id in runs {
            match fs::remove_dir_all(self.runs.join(&id)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    problems.push(format!("run `{id}`: {e}"));
                }
                _ => {}
            }
        }
        for entry in fs::read_dir(self.runs.join(COMPARISONS_DIR))
            .into_iter()
            .flatten()
            .flatten()
        {
            let theirs = fs::read_to_string(entry.path())
                .ok()
                .and_then(|text| serde_json::from_str::<StoredComparison>(&text).ok())
                .is_some_and(|c| c.project == project);
            if theirs && let Err(e) = fs::remove_file(entry.path()) {
                problems.push(format!("{}: {e}", entry.path().display()));
            }
        }
        if problems.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "can't remove all of project `{project}`'s results: {}",
                problems.join("; ")
            ))
        }
    }

    /// Whether a run fits the server's limits; if not, why, in the model's terms.
    pub(super) fn within_limits(
        &self,
        model: &Model,
        replications: Option<u32>,
    ) -> Result<(), String> {
        let limits = *self.limits.lock().expect("limits lock");
        let e = &model.spec.experiment;
        let asked = replications.unwrap_or(e.replications);
        let total = u64::from(asked) * (1 + u64::from(e.input_resamples.unwrap_or(0)));
        if total > u64::from(limits.replications) {
            let resampling = if total > u64::from(asked) {
                format!(" ({asked} for each of the data's resamples and the run itself)")
            } else {
                String::new()
            };
            return Err(format!(
                "this run asks for {total} replications{resampling}; this server runs at most {} (`--max-replications`)",
                limits.replications
            ));
        }
        let days = (e.warmup.as_secs_f64() + e.run_length.as_secs_f64()) / 86_400.0;
        if days > limits.simulated_days {
            return Err(format!(
                "each replication would simulate {} days, warm-up included; this server simulates at most {} (`--max-simulated-days`)",
                days.round(),
                limits.simulated_days
            ));
        }
        Ok(())
    }

    fn update(&self, id: &str, f: impl FnOnce(&mut Job)) {
        let mut jobs = self.jobs.lock().expect("jobs lock");
        if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
            f(job);
        }
    }

    pub(super) fn run_job(&self, id: &str) {
        let Some(job) = self
            .jobs
            .lock()
            .expect("jobs lock")
            .iter()
            .find(|j| j.id == id)
            .cloned()
        else {
            return;
        };
        self.update(id, |j| j.status = Status::Running);
        let out_dir = self.runs.join(id);
        // The results the project shows on the Simulation page are key results too.
        let version = (job.version != "working").then_some(job.version.as_str());
        let key_results: Vec<KeyResult> = exposed_in(&self.projects, &job.project, version)
            .map(|(exposed, _)| exposed.results)
            .unwrap_or_default()
            .into_iter()
            .map(|r| KeyResult {
                label: r.label,
                object: r.object,
                measure: r.measure,
            })
            .collect();
        let data = crate::files::MemData(&job.data);
        let resample = |b: u32| crate::files::resampled(&job.model_text, &data, b);
        // A bug the run hits fails that run, not the queue: the worker goes on to the next.
        let result = caught(|| {
            runner::execute(
                &job.model,
                &RunOptions {
                    replications: job.replications,
                    threads: self.threads,
                    log_replication: 1,
                    layout: job.layout.as_ref(),
                    progress: Some(&job.progress),
                    limits: simulancer_engine::Limits {
                        parts: self.limits.lock().expect("limits lock").parts,
                        cancel: Some(&job.cancel),
                    },
                    key_results: &key_results,
                    resampled: Some(&resample),
                },
                &out_dir,
            )
        })
        .and_then(|outcome| {
            write_model(&out_dir, &job).map_err(|e| format!("can't write the model: {e}"))?;
            Ok(outcome)
        });
        if job.cancel.load(Ordering::Relaxed) {
            // Cancelled: `DELETE /runs/{id}` took it off the list; its folder goes too.
            remove_cancelled(id, &out_dir);
            return;
        }
        if result.is_err() {
            // A failed run keeps its model too, so it can be listed after a restart.
            let _ = fs::create_dir_all(&out_dir).and_then(|()| write_model(&out_dir, &job));
        }
        let mut finished = job;
        match result {
            Ok(outcome) => {
                finished.status = Status::Done;
                finished.files = outcome
                    .files
                    .iter()
                    .filter_map(|f| f.file_name()?.to_str().map(String::from))
                    .chain(["model.yaml".to_string()])
                    .collect();
                finished.measures = Some(Arc::new(
                    outcome.measures.into_iter().map(|(m, _)| m).collect(),
                ));
            }
            Err(error) => {
                finished.status = Status::Failed;
                finished.error = Some(error);
            }
        }
        self.finish(finished, &out_dir);
    }

    /// Lists a run as finished once everything it keeps is on disk, `run.json`
    /// last: whoever sees it finished can delete it, or stop the server.
    pub(super) fn finish(&self, finished: Job, out_dir: &Path) {
        let id = finished.id.clone();
        let text =
            serde_json::to_string_pretty(&finished.stored()).expect("a run record is plain data");
        if let Err(e) = fs::write(out_dir.join(RUN_RECORD), text) {
            eprintln!("run {id} won't be kept after a restart: can't write {RUN_RECORD}: {e}");
        }
        let mut deleted = true;
        self.update(&id, |j| {
            *j = finished;
            deleted = false;
        });
        if deleted {
            // Deleted while its results were being written.
            remove_cancelled(&id, out_dir);
        }
    }
}

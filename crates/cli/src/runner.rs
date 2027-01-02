//! Running a model's experiment into a results folder. Shared by `run` and
//! the server.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use simulancer_engine::spec::Spec;
use simulancer_engine::stats::Summary;
use simulancer_engine::{
    Limits, NoTrace, Observer, ReplicationResult, SimTime, Stopped, TraceEvent,
    parallel_replications, simulate_within,
};
use simulancer_model::{Layout, Model};

use crate::checks::expect::{self, Outcome};
use crate::checks::observed;
use crate::checks::precision::{self, KeyResult, PrecisionCheck};
use crate::checks::uncertainty::InputUncertainty;
use crate::checks::warmup::{self, Both, PartsInSystem, WarmupCheck};
use crate::results::columnar;
use crate::results::measures::{self, Measure};
use crate::results::output;

pub struct RunOptions<'a> {
    pub replications: Option<u32>,
    pub threads: usize,
    pub log_replication: u32,
    pub layout: Option<&'a Layout>,
    /// Incremented as each replication finishes.
    pub progress: Option<&'a AtomicU32>,
    /// The most parts in the model at once, and the flag that cancels the
    /// run: `execute` then returns [`CANCELLED`].
    pub limits: Limits<'a>,
    /// The results to check for precision (a project's); none means the sinks'.
    pub key_results: &'a [KeyResult],
    /// The model's spec with its observed data resampled for resample b
    /// (1-based), for `experiment.input_uncertainty`; without it, none is run.
    pub resampled: Option<&'a dyn Fn(u32) -> Result<Spec, String>>,
}

/// The error of a run stopped through [`Limits::cancel`].
pub const CANCELLED: &str = "the run was cancelled";

/// Why a replication stopped before its end, in the model's terms.
fn why_stopped(spec: &Spec, replication: u32, stopped: &Stopped) -> String {
    let when = |at: SimTime| {
        format!(
            "{} into replication {replication}",
            crate::duration(at.as_secs_f64())
        )
    };
    match *stopped {
        Stopped::Cancelled => CANCELLED.into(),
        Stopped::TooManyParts { at, limit, fullest } => {
            let fullest = fullest.map_or(String::new(), |(c, n)| {
                format!(", {n} of them in `{}`", spec.conveyors[c].name)
            });
            format!(
                "the run stopped {}: more than {limit} parts in the model at once{fullest}. They arrive faster than they leave: check the arrivals and their units, or give the queue a `capacity`. A model that does need more takes a higher `--max-parts`",
                when(at)
            )
        }
        Stopped::Stuck { at } => format!(
            "the run stopped {}: millions of events happened with no time going by. Check for a time of zero, as between the arrivals of a source that drops parts",
            when(at)
        ),
    }
}

/// Runs `run` for replications 1 to `count` in parallel, within `limits`.
/// The first that stops early keeps the rest from starting, and its reason
/// is the error.
fn all_replications<T: Send>(
    spec: &Spec,
    count: u32,
    threads: usize,
    limits: &Limits,
    run: impl Fn(u32) -> Result<Result<T, Stopped>, String> + Sync,
) -> Result<Vec<T>, String> {
    let failed = AtomicBool::new(false);
    let results = parallel_replications(count, threads, |r| {
        let cancelled = limits.cancel.is_some_and(|c| c.load(Ordering::Relaxed));
        if cancelled || failed.load(Ordering::Relaxed) {
            return Err(None);
        }
        let result = run(r).and_then(|x| x.map_err(|stopped| why_stopped(spec, r, &stopped)));
        result.map_err(|e| {
            failed.store(true, Ordering::Relaxed);
            Some(e)
        })
    });
    let mut done = Vec::with_capacity(results.len());
    let mut skipped = false;
    for result in results {
        match result {
            Ok(x) => done.push(x),
            Err(Some(e)) => return Err(e),
            Err(None) => skipped = true,
        }
    }
    if skipped {
        return Err(CANCELLED.into());
    }
    Ok(done)
}

/// The results of `count` replications with nothing recorded, numbered from
/// `after + 1`; `progress` counts them as they finish.
pub fn replicate(
    spec: &Spec,
    count: u32,
    after: u32,
    threads: usize,
    limits: &Limits,
    progress: Option<&AtomicU32>,
) -> Result<Vec<ReplicationResult>, String> {
    all_replications(spec, count, threads, limits, |r| {
        let result = simulate_within(spec, after + r, &mut NoTrace, limits);
        if let Some(progress) = progress {
            progress.fetch_add(1, Ordering::Relaxed);
        }
        Ok(result)
    })
}

pub struct RunOutcome {
    pub spec: Spec,
    pub measures: Vec<(Measure, Summary)>,
    /// Parts in the system over time and where MSER would cut, to check the warm-up.
    pub warmup: Option<WarmupCheck>,
    /// Whether the key results' intervals are narrow enough.
    pub precision: Option<PrecisionCheck>,
    /// The model's expected results, and whether each was met.
    pub expectations: Vec<Outcome>,
    /// The real system's observed values against the model's.
    pub observations: Vec<observed::Outcome>,
    pub elapsed: Duration,
    pub threads: usize,
    /// Files written, in the order they were written.
    pub files: Vec<PathBuf>,
    /// The replication the event log is for, if one was written.
    pub logged_replication: Option<u32>,
    /// How much the observed data adds to the uncertainty, when asked for.
    pub uncertainty: Option<InputUncertainty>,
    /// Mistakes in the model the results show ([`crate::checks::after_run`]).
    pub warnings: Vec<String>,
}

pub fn execute(model: &Model, options: &RunOptions, out_dir: &Path) -> Result<RunOutcome, String> {
    let mut spec = model.spec.clone();
    if let Some(n) = options.replications {
        if n == 0 {
            return Err("replications must be at least 1".into());
        }
        spec.experiment.replications = n;
    }
    let replications = spec.experiment.replications;
    // Expected results that can't be read stop the run before it starts.
    let expected = expect::resolve(model).map_err(|problems| problems.join("\n"))?;
    let observed = observed::resolve(model).map_err(|problems| problems.join("\n"))?;
    let event_log = model.outputs.event_log;
    let log_events = event_log.any();
    if log_events && !(1..=replications).contains(&options.log_replication) {
        return Err(format!(
            "the event log replication {} is outside 1..={replications}",
            options.log_replication
        ));
    }
    fs::create_dir_all(out_dir).map_err(|e| format!("can't create {}: {e}", out_dir.display()))?;
    let events_path = out_dir.join("events.jsonl");
    let events_parquet = out_dir.join("events.parquet");

    let started = Instant::now();
    // What the replications use, apart from the options (whose resampling isn't shared across threads).
    let (log_replication, progress, limits) =
        (options.log_replication, options.progress, options.limits);
    let run = |r: u32| -> std::io::Result<Result<_, Stopped>> {
        let mut parts = PartsInSystem::new(&spec);
        let result = if log_events && r == log_replication {
            let header = output::event_log_header(&model.name, &spec, r);
            let mut logs = EventLogs {
                jsonl: if event_log.jsonl {
                    let file = File::create(&events_path)?;
                    Some(output::EventLog::new(BufWriter::new(file), &header, &spec)?)
                } else {
                    None
                },
                parquet: if event_log.parquet {
                    let file = File::create(&events_parquet)?;
                    Some(columnar::ParquetEventLog::new(
                        BufWriter::new(file),
                        &header,
                        &spec,
                    )?)
                } else {
                    None
                },
            };
            let result = simulate_within(&spec, r, &mut Both(&mut logs, &mut parts), &limits);
            logs.finish()?;
            result
        } else {
            simulate_within(&spec, r, &mut parts, &limits)
        };
        if let Some(progress) = progress {
            progress.fetch_add(1, Ordering::Relaxed);
        }
        Ok(result.map(|x| (x, parts.finish())))
    };
    let results = all_replications(&spec, replications, options.threads, &limits, |r| {
        run(r).map_err(|e| format!("can't write the event log in {}: {e}", out_dir.display()))
    })?;
    if limits.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
        return Err(CANCELLED.into());
    }
    let (results, series): (Vec<_>, Vec<_>) = results.into_iter().unzip();
    let warmup = warmup::check(&spec, &series);
    let warnings = crate::checks::after_run::warnings(&spec, &results, crate::duration);
    let over_time = crate::results::over_time::collect(&spec, &results);
    let elapsed = started.elapsed();

    let measures: Vec<_> = measures::collect(&spec, &model.outputs, &results)
        .into_iter()
        .map(|m| {
            let summary = Summary::of(&m.values, output::CONFIDENCE);
            (m, summary)
        })
        .collect();
    let precision = precision::check(&spec, &measures, options.key_results);
    let expectations = expect::check(&expected, &measures);
    let observations = observed::compare(&observed, &measures);
    let line = crate::results::line::check(&spec, &measures);
    let uncertainty = match (spec.experiment.input_resamples, options.resampled) {
        (Some(b), Some(resampled)) => Some(crate::checks::uncertainty::assess(
            model,
            &spec,
            &measures,
            b,
            resampled,
            &|spec, after| {
                replicate(
                    spec,
                    replications,
                    after,
                    options.threads,
                    &limits,
                    options.progress,
                )
            },
        )?),
        _ => None,
    };

    let write = |name: &str, f: &dyn Fn(&Path) -> std::io::Result<()>| -> Result<PathBuf, String> {
        let path = out_dir.join(name);
        f(&path).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        Ok(path)
    };
    let checks = output::Checks {
        warmup: warmup.as_ref(),
        precision: precision.as_ref(),
        expectations: &expectations,
        observations: &observations,
        line: line.as_ref(),
        uncertainty: uncertainty.as_ref(),
        warnings: &warnings,
        over_time: over_time.as_ref(),
    };
    let mut files = vec![
        write("report.html", &|p| {
            output::write_report(p, model, &spec, &measures, &checks)
        })?,
        write("summary.json", &|p| {
            output::write_summary(p, &model.name, &spec, &measures, &checks)
        })?,
        write("replications.csv", &|p| {
            output::write_replications_csv(p, &measures)
        })?,
        write("replications.parquet", &|p| {
            columnar::write_replications(BufWriter::new(File::create(p)?), &model.name, &measures)
        })?,
    ];
    if let Some(over_time) = &over_time {
        files.push(write("over_time.json", &|p| {
            output::write_over_time(p, over_time)
        })?);
    }
    if log_events && event_log.jsonl {
        files.push(events_path);
    }
    if log_events && event_log.parquet {
        files.push(events_parquet);
    }
    if let Some(layout) = options.layout {
        files.push(write("layout.json", &|p| output::write_layout(p, layout))?);
    }
    Ok(RunOutcome {
        threads: options.threads.min(replications as usize),
        spec,
        measures,
        warmup,
        precision,
        expectations,
        observations,
        elapsed,
        files,
        logged_replication: log_events.then_some(options.log_replication),
        uncertainty,
        warnings,
    })
}

/// The event logs a model asks for, fed the same events.
struct EventLogs<'a, J: Write, P: Write + Send> {
    jsonl: Option<output::EventLog<'a, J>>,
    parquet: Option<columnar::ParquetEventLog<P>>,
}

impl<J: Write, P: Write + Send> EventLogs<'_, J, P> {
    fn finish(self) -> std::io::Result<()> {
        if let Some(log) = self.jsonl {
            log.finish()?;
        }
        if let Some(log) = self.parquet {
            log.finish()?;
        }
        Ok(())
    }
}

impl<J: Write, P: Write + Send> Observer for EventLogs<'_, J, P> {
    #[inline]
    fn record(&mut self, time: SimTime, event: TraceEvent) {
        if let Some(log) = &mut self.jsonl {
            log.record(time, event);
        }
        if let Some(log) = &mut self.parquet {
            log.record(time, event);
        }
    }
}

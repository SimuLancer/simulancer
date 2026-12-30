mod access;
mod accounts;
mod after_run;
mod calibrate;
mod columnar;
mod compare;
mod decisions;
mod docs_site;
mod excel;
mod expect;
mod files;
mod fit;
mod guard;
mod kn;
mod line;
mod login;
mod markdown;
mod measures;
mod observed;
mod output;
mod over_time;
mod overload;
mod plain;
mod precision;
mod projects;
mod rank;
mod report;
mod roles;
mod runner;
mod scenarios;
mod server;
mod uncertainty;
mod warmup;
mod workbook;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Instant;

use clap::{Args, Parser, Subcommand};
use simulancer_engine::spec::{
    Arrivals, BinaryOp, CalendarField, CapacityProfile, Changeover, Count, Distribution, Expr,
    Hold, InputRule, Node, OrderQuantity, PerType, Place, QueueOrder, Reading, Routing, ServerKind,
    SetTarget, Spec, Timing, Uptime,
};
use simulancer_engine::{Limits, MOST_PARTS, SimTime};
use simulancer_model::Model;

// The static Linux build links musl, whose allocator serializes threads, so
// replications ran no faster in parallel (#150). mimalloc gives each thread
// its own heap. It doesn't change results: the engine never depends on
// addresses.
#[cfg(target_env = "musl")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Open-source discrete event simulation. Models are YAML files.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check a model or scenario file for errors without running it.
    Validate {
        /// Path to the model or scenario YAML file.
        model: PathBuf,
        /// Layout file to check [default: <model>.layout.yaml next to the model, if present].
        #[arg(long)]
        layout: Option<PathBuf>,
        /// Folder the model's data files (`file:`) are read from [default: the
        /// model's folder, or a scenario's base's].
        #[arg(long)]
        data_dir: Option<PathBuf>,
    },
    /// Run a model's experiment, print a summary and write result files.
    Run(RunArgs),
    /// Compare a scenario against a base model: paired replications with
    /// common random numbers, and a confidence interval on each difference.
    Compare(CompareArgs),
    /// Serve the web application and its HTTP API.
    Serve(server::ServeArgs),
    /// Give an account of the server a new password, printed once: for an
    /// administrator who lost theirs. Works while the server runs.
    ResetPassword(accounts::ResetPasswordArgs),
    /// Run models and check their expected results (`expect:`); fails when
    /// one isn't met, for CI.
    Test(TestArgs),
    /// Suggest a distribution for observed durations: a column of a CSV
    /// file or an Excel sheet, or a plain list with one value per line.
    Fit(FitArgs),
    /// Find the values of some numbers in a model, within limits, that make
    /// its results closest to what the real system did (`observed:`).
    Calibrate(CalibrateArgs),
}

/// How far a run may go: shared by the commands that run models.
#[derive(Args)]
struct LimitArgs {
    /// The most parts in the model at once: a run that passes it stops with
    /// an error, before parts piling up without end take all the memory.
    #[arg(long, default_value_t = MOST_PARTS, value_name = "N")]
    max_parts: u64,
}

impl LimitArgs {
    fn engine(&self) -> Limits<'static> {
        Limits {
            parts: self.max_parts,
            cancel: None,
        }
    }
}

#[derive(Args)]
struct CalibrateArgs {
    /// The model, with `observed:` values.
    model: PathBuf,
    /// A number to calibrate and its limits: `path=low..high`, like
    /// `servers.mill.failures.0.downtime=4 min..20 min`. Repeat for several.
    #[arg(long = "vary", required = true)]
    vary: Vec<String>,
    /// Number of replications for each candidate, overriding the model's.
    #[arg(short, long)]
    replications: Option<u32>,
    /// Threads to run replications on [default: all CPU cores].
    #[arg(short, long)]
    threads: Option<usize>,
    /// Write a scenario file with the calibrated values.
    #[arg(long)]
    write: Option<PathBuf>,
    /// Write calibration.json (the values, the distances and the observed
    /// results before and after) in this folder.
    #[arg(short, long)]
    output_dir: Option<PathBuf>,
    /// Folder the model's data files (`file:`) are read from [default: the
    /// model's folder, or a scenario's base's].
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[command(flatten)]
    limits: LimitArgs,
}

#[derive(Args)]
struct TestArgs {
    /// Model or scenario files to test.
    #[arg(required = true)]
    models: Vec<PathBuf>,
    /// Number of replications, overriding each model's setting.
    #[arg(short, long)]
    replications: Option<u32>,
    /// Threads to run replications on [default: all CPU cores].
    #[arg(short, long)]
    threads: Option<usize>,
    /// Where to write each model's result files [default: results/<model name>].
    #[arg(short, long)]
    output_dir: Option<PathBuf>,
    /// Folder the model's data files (`file:`) are read from [default: the
    /// model's folder, or a scenario's base's].
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[command(flatten)]
    limits: LimitArgs,
}

#[derive(Args)]
struct FitArgs {
    /// The CSV file (or plain list) with the observed durations, or an Excel
    /// workbook: `times.xlsx` reads its first sheet, `times.xlsx#Sheet` the
    /// sheet named Sheet.
    file: PathBuf,
    /// The column to fit, by header name or position (1 is the first).
    /// Needed when the file has more than one column.
    #[arg(short, long)]
    column: Option<String>,
    /// The unit the values are in: s, min, h or d.
    #[arg(short, long, default_value = "min")]
    unit: String,
    /// Print the values as `empirical(...)`, to use the data as they are.
    #[arg(long, conflicts_with = "json")]
    empirical: bool,
    /// Print the fit as JSON, for scripts: the data's summary, every
    /// candidate with its numbers, the best fit and the warnings.
    #[arg(long)]
    json: bool,
}

#[derive(Args)]
struct CompareArgs {
    /// The base model.
    base: PathBuf,
    /// The scenario to compare against the base. Its experiment settings
    /// (seed, replications, warm-up, run length) must match the base's.
    scenario: PathBuf,
    /// Number of replications for both, overriding the models' setting.
    #[arg(short, long)]
    replications: Option<u32>,
    /// Threads to run replications on [default: all CPU cores].
    #[arg(short, long)]
    threads: Option<usize>,
    /// Where to write comparison.json [default: results/<base>-vs-<scenario>].
    #[arg(short, long)]
    output_dir: Option<PathBuf>,
    /// Also write comparison.xlsx: every measure of both, their difference
    /// and its interval, as an Excel workbook.
    #[arg(long)]
    excel: bool,
    /// Folder both models' data files (`file:`) are read from [default: each
    /// model's folder, or a scenario's base's].
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[command(flatten)]
    limits: LimitArgs,
}

#[derive(Args)]
struct RunArgs {
    /// Path to the model or scenario YAML file.
    model: PathBuf,
    /// Number of replications, overriding the model's `experiment.replications`.
    #[arg(short, long)]
    replications: Option<u32>,
    /// Threads to run replications on [default: all CPU cores].
    #[arg(short, long)]
    threads: Option<usize>,
    /// Where to write result files [default: results/<model name>].
    #[arg(short, long)]
    output_dir: Option<PathBuf>,
    /// Which replication to write the event log for (when the model asks for one).
    #[arg(long, default_value_t = 1)]
    log_replication: u32,
    /// Also write results.xlsx: every measure and every replication, as an
    /// Excel workbook.
    #[arg(long)]
    excel: bool,
    /// Layout file for the animation [default: <model>.layout.yaml next to the model, if present].
    #[arg(long)]
    layout: Option<PathBuf>,
    /// Folder the model's data files (`file:`) are read from [default: the
    /// model's folder, or a scenario's base's].
    #[arg(long)]
    data_dir: Option<PathBuf>,
    #[command(flatten)]
    limits: LimitArgs,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    // Rust ignores SIGPIPE, so a write to a closed pipe (`simulancer validate
    // m.yaml | head`) fails, and `print!` panics on it. Command-line tools stop
    // quietly instead. `serve` keeps Rust's default: it writes to sockets and to
    // git, where a closed pipe is an error to handle, not a reason to exit.
    #[cfg(unix)]
    if !matches!(cli.command, Command::Serve { .. }) {
        // SAFETY: called once at startup, before any other thread exists.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        }
    }
    match &cli.command {
        Command::Validate {
            model,
            layout,
            data_dir,
        } => {
            let Some(loaded) = load(model, data_dir.as_deref()) else {
                return ExitCode::FAILURE;
            };
            print!("{}", describe(model, &loaded));
            for o in overload::check(&loaded.spec) {
                println!("\nwarning: {}", o.text(duration));
            }
            match expect::resolve(&loaded) {
                Ok(expected) if !expected.is_empty() => {
                    println!("\nexpected results: {}", expected.len());
                }
                Ok(_) => {}
                Err(problems) => {
                    for p in problems {
                        eprintln!("error: {p}");
                    }
                    return ExitCode::FAILURE;
                }
            }
            match observed::resolve(&loaded) {
                Ok(observed) if !observed.is_empty() => {
                    println!("observed values to compare with: {}", observed.len());
                }
                Ok(_) => {}
                Err(problems) => {
                    for p in problems {
                        eprintln!("error: {p}");
                    }
                    return ExitCode::FAILURE;
                }
            }
            match files::load_layout(model, layout.as_deref(), &loaded) {
                Ok(None) => ExitCode::SUCCESS,
                Ok(Some(l)) => {
                    l.warnings.iter().for_each(|w| eprint!("{w}"));
                    let owner = files::layout_owner(model);
                    let path = files::find_layout(&owner, layout.as_deref()).expect("just loaded");
                    println!("\nlayout ok: {}", path.display());
                    ExitCode::SUCCESS
                }
                Err(failure) => {
                    eprint!("{}", failure.render());
                    ExitCode::FAILURE
                }
            }
        }
        Command::Run(args) => report_errors(run(args)),
        Command::Compare(args) => report_errors(compare_scenarios(args)),
        Command::Test(args) => match test_models(args) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => report_errors(Err(e)),
        },
        Command::Fit(args) => report_errors(fit_command(args)),
        Command::Calibrate(args) => report_errors(calibrate_command(args)),
        Command::Serve(args) => report_errors(server::serve(args)),
        Command::ResetPassword(args) => report_errors(accounts::reset_password(args)),
    }
}

fn report_errors(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

fn thread_count(requested: Option<usize>) -> usize {
    requested
        .unwrap_or_else(|| thread::available_parallelism().map_or(1, |n| n.get()))
        .max(1)
}

/// Loads a model or a scenario, printing any errors to stderr.
fn load(path: &Path, data_dir: Option<&Path>) -> Option<Model> {
    match files::load_model(path, data_dir) {
        Ok(model) => Some(model),
        Err(failure) => {
            eprint!("{}", failure.render());
            None
        }
    }
}

fn compare_scenarios(args: &CompareArgs) -> Result<(), String> {
    let data_dir = args.data_dir.as_deref();
    let base = load(&args.base, data_dir).ok_or("the base model has errors (see above)")?;
    let scenario = load(&args.scenario, data_dir).ok_or("the scenario has errors (see above)")?;
    let (mut base_spec, mut scenario_spec) = (base.spec.clone(), scenario.spec.clone());
    if let Some(n) = args.replications {
        if n == 0 {
            return Err("--replications must be at least 1".into());
        }
        base_spec.experiment.replications = n;
        scenario_spec.experiment.replications = n;
    }
    let e = &base_spec.experiment;
    // The precision only says when to warn; it can differ.
    let settings = |x: &simulancer_engine::spec::Experiment| simulancer_engine::spec::Experiment {
        precision: None,
        input_resamples: None,
        ..x.clone()
    };
    if settings(e) != settings(&scenario_spec.experiment) {
        let describe = |x: &simulancer_engine::spec::Experiment| {
            format!(
                "seed {}, {} replications, warm-up {}, run length {}",
                x.seed,
                x.replications,
                duration(x.warmup.as_secs_f64()),
                duration(x.run_length.as_secs_f64())
            )
        };
        return Err(format!(
            "a paired comparison needs the same experiment settings in both models\n  base:     {}\n  scenario: {}",
            describe(e),
            describe(&scenario_spec.experiment)
        ));
    }
    let threads = thread_count(args.threads);
    let out_dir = args.output_dir.clone().unwrap_or_else(|| {
        Path::new("results").join(format!("{}-vs-{}", base.name, scenario.name))
    });
    fs::create_dir_all(&out_dir).map_err(|e| format!("can't create {}: {e}", out_dir.display()))?;

    let started = Instant::now();
    let n = e.replications;
    let limits = args.limits.engine();
    let run = |spec: &Spec, name: &str| {
        runner::replicate(spec, n, 0, threads, &limits, None).map_err(|e| format!("{name}: {e}"))
    };
    let base_results = run(&base_spec, &base.name)?;
    let scenario_results = run(&scenario_spec, &scenario.name)?;
    let elapsed = started.elapsed();

    let comparisons = compare::compare(
        measures::collect(&base_spec, &base.outputs, &base_results),
        measures::collect(&scenario_spec, &scenario.outputs, &scenario_results),
    );
    println!(
        "{} (base) vs {} (scenario): {} paired replication{} × {} after {} warm-up, seed {} ({:.2} s)\n",
        base.name,
        scenario.name,
        n,
        if n == 1 { "" } else { "s" },
        duration(e.run_length.as_secs_f64()),
        duration(e.warmup.as_secs_f64()),
        e.seed,
        elapsed.as_secs_f64(),
    );
    print!("{}", report::comparison_table(&comparisons));
    if let Some(gain) = compare::median_precision_gain(&comparisons) {
        println!(
            "\nCommon random numbers made the confidence intervals {gain:.1}× narrower (median) than independent runs would."
        );
    }
    if n < 2 {
        println!("\nwarning: confidence intervals need at least 2 replications");
    }

    let path = out_dir.join("comparison.json");
    output::write_comparison(&path, &base.name, &scenario.name, &base_spec, &comparisons)
        .map_err(|e| format!("can't write {}: {e}", path.display()))?;
    println!("\nwrote {}", path.display());
    if args.excel {
        let path = out_dir.join("comparison.xlsx");
        let bytes = excel::write(&excel::pair_sheets(
            &comparisons,
            &base.name,
            &scenario.name,
        ))?;
        fs::write(&path, bytes).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// "expected results: 2 of 3 met", then each one.
fn expectations_text(outcomes: &[expect::Outcome]) -> String {
    let met = outcomes.iter().filter(|o| o.met).count();
    let mut out = format!("expected results: {met} of {} met\n", outcomes.len());
    for o in outcomes {
        out += &format!("  {}\n", o.text);
    }
    out
}

/// Runs each model and checks its expectations. Ok(true) when all are met.
fn test_models(args: &TestArgs) -> Result<bool, String> {
    let (mut met, mut total, mut failed_models) = (0, 0, Vec::new());
    for path in &args.models {
        let model = load(path, args.data_dir.as_deref())
            .ok_or_else(|| format!("{} has errors (see above)", path.display()))?;
        let out_dir = match &args.output_dir {
            Some(dir) if args.models.len() > 1 => dir.join(&model.name),
            Some(dir) => dir.clone(),
            None => Path::new("results").join(&model.name),
        };
        let layout = files::load_layout(path, None, &model).ok().flatten();
        let outcome = runner::execute(
            &model,
            &runner::RunOptions {
                replications: args.replications,
                threads: thread_count(args.threads),
                log_replication: 1,
                layout: layout.as_ref().map(|l| &l.layout),
                progress: None,
                limits: args.limits.engine(),
                key_results: &[],
                // Tests check expected results; they don't resample the data.
                resampled: None,
            },
            &out_dir,
        )?;
        if outcome.expectations.is_empty() {
            println!(
                "{}: no expected results (add `expect:` to the model)\n",
                path.display()
            );
            continue;
        }
        let ok = outcome.expectations.iter().filter(|o| o.met).count();
        met += ok;
        total += outcome.expectations.len();
        if ok < outcome.expectations.len() {
            failed_models.push(path.display().to_string());
        }
        println!(
            "{} ({} replications): {}",
            path.display(),
            outcome.spec.experiment.replications,
            expectations_text(&outcome.expectations)
        );
    }
    println!("{met} of {total} expected results met");
    if !failed_models.is_empty() {
        println!("not met in: {}", failed_models.join(", "));
    }
    Ok(failed_models.is_empty())
}

fn fit_command(args: &FitArgs) -> Result<(), String> {
    if !["s", "min", "h", "d"].contains(&args.unit.as_str()) {
        return Err(format!("--unit is s, min, h or d, got `{}`", args.unit));
    }
    let values = fit::read_column(&args.file, args.column.as_deref())?;
    if args.empirical {
        println!("{}", fit::empirical(&values, &args.unit));
        return Ok(());
    }
    let unit = &args.unit;
    let (mean, sd, min, max) = fit::describe(&values);
    let candidates = fit::fit(&values, unit);
    let warnings = fit::warnings(&candidates, values.len());
    if args.json {
        let rows: Vec<serde_json::Value> = candidates
            .iter()
            .map(|c| {
                serde_json::json!({
                    "expression": c.expression,
                    "ks": c.ks,
                    "p": c.p,
                    "mean": c.mean,
                    "sd": c.sd,
                })
            })
            .collect();
        let out = serde_json::json!({
            "format": "simulancer-fit/1",
            "file": args.file.display().to_string(),
            "column": args.column,
            "unit": unit,
            "count": values.len(),
            "mean": mean,
            "sd": sd,
            "min": min,
            "max": max,
            "candidates": rows,
            "best": candidates.first().map(|c| c.expression.clone()),
            "empirical": (values.len() <= fit::EMPIRICAL_MAX).then(|| fit::empirical(&values, unit)),
            "warnings": warnings,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!(
        "{}: {} values, mean {} {unit}, sd {} {unit}, from {} to {} {unit}\n",
        args.file.display(),
        values.len(),
        fit::short(mean),
        fit::short(sd),
        fit::short(min),
        fit::short(max),
    );
    let width = candidates
        .iter()
        .map(|c| c.expression.chars().count())
        .max()
        .unwrap_or(0)
        .max(12);
    println!(
        "  {:<width$}  {:>6}  {:>6}  {:>10}  {:>10}",
        "distribution", "KS D", "p", "mean", "sd"
    );
    for c in &candidates {
        println!(
            "  {:<width$}  {:>6.3}  {:>6.3}  {:>10}  {:>10}",
            c.expression,
            c.ks,
            c.p,
            format!("{} {unit}", fit::short(c.mean)),
            format!("{} {unit}", fit::short(c.sd)),
        );
    }
    if let Some(best) = candidates.first() {
        println!("\nbest fit: {}", best.expression);
        if let Some(w) = warnings.iter().find(|w| w.starts_with("even the best fit")) {
            println!("warning: {w}");
        }
    }
    println!(
        "\nKS D is the largest gap between the fitted and the observed distribution (smaller is better). \
         The p-values are optimistic, since each distribution's parameters come from the same data. \
         To use the values as they are: simulancer fit {} --empirical{}",
        args.file.display(),
        args.column
            .as_ref()
            .map(|c| format!(" --column {c}"))
            .unwrap_or_default()
    );
    if let Some(w) = warnings.iter().find(|w| w.contains("are few")) {
        println!("\nwarning: {w}");
    }
    Ok(())
}

fn calibrate_command(args: &CalibrateArgs) -> Result<(), String> {
    if args.write.is_some()
        && simulancer_model::is_scenario(&fs::read_to_string(&args.model).unwrap_or_default())
    {
        return Err(
            "--write writes a scenario of a model file: give the model, not a scenario".into(),
        );
    }
    let source = files::full_source(&args.model)?;
    let params = args
        .vary
        .iter()
        .map(|v| calibrate::Parameter::parse(v))
        .collect::<Result<Vec<_>, _>>()?;
    let data = files::data_for(&args.model, args.data_dir.as_deref());
    let c = calibrate::calibrate(
        &source,
        &data,
        &params,
        args.replications,
        thread_count(args.threads),
        &args.limits.engine(),
    )?;
    println!(
        "calibrated {} in {} runs: distance to the observed values {:.4} -> {:.4} (sum of squared relative errors)\n",
        args.model.display(),
        c.runs,
        c.distance_before,
        c.distance
    );
    for ((p, start), value) in params.iter().zip(&c.start).zip(&c.values) {
        println!("  {:<40} {} -> {}", p.path, p.text(*start), p.text(*value));
    }
    println!("\ncompared with the real system, before and after:");
    for o in c.observed.iter().filter(|o| !o.before.holdout) {
        println!("  {}\n    -> {}", o.before.text, o.after.text);
    }
    let held: Vec<_> = c.observed.iter().filter(|o| o.before.holdout).collect();
    if held.is_empty() {
        println!(
            "\nA calibrated model matches the periods it was tuned to: check it against periods it wasn't calibrated on before trusting it (mark some `observed:` values `holdout: true`)."
        );
    } else {
        println!("\nheld out (not calibrated on), before and after:");
        for o in &held {
            println!("  {}\n    -> {}", o.before.text, o.after.text);
        }
        let off = held.iter().filter(|o| o.after.verdict == "off").count();
        println!(
            "\nThe held-out values check the calibrated model on periods it wasn't tuned to: {}.",
            if off == 0 {
                "none is off".to_string()
            } else {
                format!(
                    "{off} of {} {} off",
                    held.len(),
                    if off == 1 { "is" } else { "are" }
                )
            }
        );
    }
    if let Some(dir) = &args.output_dir {
        fs::create_dir_all(dir).map_err(|e| format!("can't create {}: {e}", dir.display()))?;
        let parameters: Vec<_> = params
            .iter()
            .zip(&c.start)
            .zip(&c.values)
            .map(|((p, start), value)| {
                serde_json::json!({
                    "path": p.path, "low": p.low, "high": p.high, "unit": p.unit,
                    "start": start, "value": value,
                    "start_text": p.text(*start), "value_text": p.text(*value),
                })
            })
            .collect();
        let observed: Vec<_> = c
            .observed
            .iter()
            .map(|o| serde_json::json!({ "before": o.before, "after": o.after }))
            .collect();
        let json = serde_json::json!({
            "format": "simulancer-calibration/1",
            "simulancer_version": env!("CARGO_PKG_VERSION"),
            "runs": c.runs,
            "distance_before": c.distance_before,
            "distance": c.distance,
            "parameters": parameters,
            "changes": c.changes,
            "observed": observed,
        });
        let path = dir.join("calibration.json");
        let text = serde_json::to_string_pretty(&json).expect("plain JSON values");
        fs::write(&path, text).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    if let Some(path) = &args.write {
        let name = simulancer_model::to_tree(&source)
            .ok()
            .and_then(|t| t["name"].as_str().map(String::from))
            .unwrap_or_else(|| "model".into());
        let mut text = format!(
            "format: simulancer-scenario/1\nname: {name}-calibrated\ndescription: Calibrated to the observed values by simulancer calibrate.\nbase: {}\nchanges:\n",
            relative_to(&args.model, path)
        );
        for (k, v) in &c.changes {
            text += &format!("  {k}: {v}\n");
        }
        std::fs::write(path, text).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

/// The model's path as a scenario file at `scenario` names it.
fn relative_to(model: &Path, scenario: &Path) -> String {
    let full = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let dir = match scenario.parent() {
        Some(d) if !d.as_os_str().is_empty() => full(d),
        _ => full(Path::new(".")),
    };
    let model = full(model);
    model
        .strip_prefix(&dir)
        .map_or_else(|_| model.display().to_string(), |r| r.display().to_string())
}

fn run(args: &RunArgs) -> Result<(), String> {
    let model =
        load(&args.model, args.data_dir.as_deref()).ok_or("the model has errors (see above)")?;
    let layout = match files::load_layout(&args.model, args.layout.as_deref(), &model) {
        Ok(layout) => layout,
        Err(failure) => {
            eprint!("{}", failure.render());
            return Err("the layout has errors (see above)".into());
        }
    };
    if let Some(l) = &layout {
        l.warnings.iter().for_each(|w| eprint!("{w}"));
    }
    let out_dir = args
        .output_dir
        .clone()
        .unwrap_or_else(|| Path::new("results").join(&model.name));
    // The whole model (a scenario's base with its changes), so a scenario's
    // data are resampled as the model it describes.
    let source = files::full_source(&args.model)?;
    let data = files::data_for(&args.model, args.data_dir.as_deref());
    let resample = |b: u32| files::resampled(&source, &data, b);
    let outcome = runner::execute(
        &model,
        &runner::RunOptions {
            replications: args.replications,
            threads: thread_count(args.threads),
            log_replication: args.log_replication,
            layout: layout.as_ref().map(|l| &l.layout),
            progress: None,
            limits: args.limits.engine(),
            key_results: &[],
            resampled: Some(&resample),
        },
        &out_dir,
    )?;

    let e = &outcome.spec.experiment;
    let n = e.replications;
    println!(
        "{}: {} replication{} × {} after {} warm-up, seed {} ({:.2} s on {} thread{})\n",
        model.name,
        n,
        if n == 1 { "" } else { "s" },
        duration(e.run_length.as_secs_f64()),
        duration(e.warmup.as_secs_f64()),
        e.seed,
        outcome.elapsed.as_secs_f64(),
        outcome.threads,
        if outcome.threads == 1 { "" } else { "s" },
    );
    print!("{}", report::table(&outcome.measures));
    if let Some(w) = &outcome.warmup {
        let warmup = e.warmup.as_secs_f64();
        match (w.settles, w.suggested) {
            (Some(false), _) => println!(
                "\nwarning: the parts in the system don't settle within the run: it may be too short, or the system keeps filling up (see the report's warm-up check)"
            ),
            (Some(true), Some(suggested)) if suggested > warmup => println!(
                "\nwarning: the warm-up ({}) may be too short: the parts in the system settle after about {} (see the report's warm-up check)",
                duration(warmup),
                duration(suggested),
            ),
            _ => {}
        }
    }
    for o in overload::check(&model.spec) {
        println!("\nwarning: {}", o.text(duration));
    }
    for w in &outcome.warnings {
        println!("\nwarning: {w}");
    }
    if !outcome.expectations.is_empty() {
        print!("\n{}", expectations_text(&outcome.expectations));
    }
    if !outcome.observations.is_empty() {
        println!("\ncompared with the real system:");
        for o in &outcome.observations {
            println!("  {}", o.text);
        }
    }
    if let Some(warning) = outcome.precision.as_ref().and_then(precision_warning) {
        println!("\n{warning}");
    }
    if let Some(u) = &outcome.uncertainty {
        // The sinks' rows: the rest are in summary.json and the report.
        println!(
            "\nwith the observed data's uncertainty ({} resamples of {} replications each):",
            u.resamples, u.replications
        );
        for row in u.rows.iter().filter(|r| r.object_type == "sink") {
            let format = outcome
                .measures
                .iter()
                .find(|(m, _)| m.object == row.object && m.name == row.measure)
                .map(|(m, summary)| report::Format::for_measure(m.unit, summary.mean));
            let show = |v: f64| format.as_ref().map_or(format!("{v:.3}"), |f| f.value(v));
            println!(
                "  {:<28} ± {} without it, ± {} with it ({:.0}% of the variance from the data)",
                format!("{} {}", row.object, row.measure),
                show(row.simulation_half_width),
                show(row.half_width),
                row.input_share * 100.0
            );
        }
    }
    if n < 2 {
        println!("\nwarning: confidence intervals need at least 2 replications");
    }
    println!();
    for file in &outcome.files {
        match (
            file.file_name().and_then(|f| f.to_str()),
            outcome.logged_replication,
        ) {
            (Some("events.jsonl"), Some(r)) => {
                println!("wrote {} (replication {r})", file.display())
            }
            _ => println!("wrote {}", file.display()),
        }
    }
    if args.excel {
        let path = out_dir.join("results.xlsx");
        let bytes = excel::write(&excel::run_sheets(&outcome.measures, &[]))?;
        fs::write(&path, bytes).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        println!("wrote {}", path.display());
    }
    Ok(())
}

fn describe(path: &Path, model: &Model) -> String {
    let spec = &model.spec;
    let mut out = format!("ok: {} ({})\n", path.display(), model.name);

    if !spec.variables.is_empty() {
        out += "\nvariables\n";
        for v in &spec.variables {
            out += &format!("  {:<12} starts at {}\n", v.name, v.initial);
        }
    }
    if !spec.attributes.is_empty() {
        out += "\nattributes\n";
        for a in &spec.attributes {
            let default = if a.time {
                duration(a.default)
            } else {
                a.default.to_string()
            };
            out += &format!("  {:<12} starts at {default}\n", a.name);
        }
    }

    out += "\nsources\n";
    for s in &spec.sources {
        let creates = match s.creates.as_slice() {
            [(e, _)] => spec.entities[*e].clone(),
            mix => mix
                .iter()
                .map(|(e, share)| format!("{} {:.1}%", spec.entities[*e], share * 100.0))
                .collect::<Vec<_>>()
                .join(", "),
        };
        let when = match &s.arrivals {
            Arrivals::Interarrival(d) => format!("every {}", dist(d)),
            Arrivals::Restock(r) => format!(
                "to keep {} stocked: when stock is at or below {}, orders {}, arriving after {}{}",
                spec.conveyors[r.queue].name,
                r.reorder_point,
                match r.quantity {
                    OrderQuantity::Fixed(q) => format!("{q}"),
                    OrderQuantity::UpTo(level) => format!("up to {level}"),
                },
                dist(&r.lead_time),
                r.review_every.map_or(String::new(), |t| format!(
                    ", checked every {}",
                    duration(t.as_secs_f64())
                ))
            ),
            Arrivals::Trace(times) => format!(
                "{} arrival times replayed from data, from {} to {} (the same in every replication)",
                times.len(),
                duration(times[0]),
                duration(times[times.len() - 1])
            ),
            Arrivals::Profile {
                periods,
                weekly,
                day_factor,
            } => {
                let clock = |t: f64| {
                    format!(
                        "{:02}:{:02}",
                        (t / 3600.0) as u32,
                        (t % 3600.0 / 60.0) as u32
                    )
                };
                let day = 24.0 * 3600.0;
                let rates = if *weekly {
                    const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                    let per_day: Vec<f64> = (0..7)
                        .map(|d| {
                            let (from, to) = (d as f64 * day, (d + 1) as f64 * day);
                            periods
                                .iter()
                                .filter(|p| p.0 >= from && p.1 <= to)
                                .map(|(a, b, r)| (b - a) * r)
                                .sum::<f64>()
                                + 0.0 // an empty sum is -0
                        })
                        .collect();
                    format!(
                        "a rate by time of day and weekday: {}",
                        DAYS.iter()
                            .zip(&per_day)
                            .map(|(d, n)| format!("{d} {}", (n * 10.0).round() / 10.0))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                } else {
                    let per_day: f64 = periods.iter().map(|(a, b, r)| (b - a) * r).sum();
                    format!(
                        "{} a day: {}",
                        (per_day * 10.0).round() / 10.0,
                        periods
                            .iter()
                            .map(|(a, b, r)| format!(
                                "{}-{} {}/h",
                                clock(*a),
                                clock(*b),
                                (r * 3600.0 * 10.0).round() / 10.0
                            ))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                match day_factor {
                    Some(f) => format!("{rates}, times {} each day", formula(spec, f)),
                    None => rates,
                }
            }
        };
        let group = s
            .group
            .as_ref()
            .map_or(String::new(), |g| format!(", {} at a time", count_text(g)));
        out += &format!("  {:<12} creates {creates}, {when}{group}\n", s.name);
        if let Some(text) = routing(spec, &s.outputs, &s.routing) {
            out += &format!("  {:<12}   {text}\n", "");
        }
        if let Some(i) = s.schedule {
            out += &format!(
                "  {:<12}   arrives on schedule {}\n",
                "", spec.schedules[i].name
            );
        }
        out += &sets_text(spec, &s.sets, "on each new part");
        out += &signals_text(spec, &s.signals, "on each new part");
    }
    out += "\nservers\n";
    for s in &spec.servers {
        out += &format!(
            "  {:<12} capacity {}, process {}\n",
            s.name,
            capacity_text(s.capacity, s.capacity_by_time.as_ref()),
            per_type(spec, &s.process_time)
        );
        if !s.needs.is_empty() {
            let needs: Vec<String> = s
                .needs
                .iter()
                .map(|&(r, units)| format!("{units} {}", spec.resources[r].name))
                .collect();
            out += &format!(
                "  {:<12}   needs {} while processing\n",
                "",
                needs.join(", ")
            );
        }
        if !s.takes.is_empty() {
            let takes: Vec<String> = s
                .takes
                .iter()
                .map(|&(r, units)| format!("{units} {}", spec.resources[r].name))
                .collect();
            out += &format!(
                "  {:<12}   each part takes {} and keeps it\n",
                "",
                takes.join(", ")
            );
        }
        if !s.gives_back.is_empty() {
            let names: Vec<&str> = s
                .gives_back
                .iter()
                .map(|&r| spec.resources[r].name.as_str())
                .collect();
            out += &format!(
                "  {:<12}   parts give back {} when done here\n",
                "",
                names.join(", ")
            );
        }
        if let Some(i) = s.schedule {
            out += &format!(
                "  {:<12}   works on schedule {}\n",
                "", spec.schedules[i].name
            );
        }
        match &s.changeover {
            None => {}
            Some(Changeover::Any(d)) => {
                out += &format!(
                    "  {:<12}   changes over between part types in {}\n",
                    "",
                    dist(d)
                );
            }
            Some(Changeover::Pairs(pairs)) => {
                for (from, row) in pairs.iter().enumerate() {
                    for (to, d) in row.iter().enumerate() {
                        if let Some(d) = d {
                            out += &format!(
                                "  {:<12}   changes over from {} to {} in {}\n",
                                "",
                                spec.entities[from],
                                spec.entities[to],
                                dist(d)
                            );
                        }
                    }
                }
            }
        }
        if let Some(pick) = s.picks_up {
            let limit = if pick.up_to == u32::MAX {
                String::new()
            } else {
                format!(", up to {}", pick.up_to)
            };
            out += &format!(
                "  {:<12}   each part picks up what waits in {}{limit}\n",
                "", spec.conveyors[pick.from].name
            );
        }
        if let Some(d) = s.drops_off {
            out += &format!(
                "  {:<12}   drops off what each part carries on {}\n",
                "", spec.conveyors[d].name
            );
        }
        if !s.splits_into.is_empty() {
            let into: Vec<String> = s
                .splits_into
                .iter()
                .map(|(e, count)| format!("{} {}", count_text(count), spec.entities[*e]))
                .collect();
            out += &format!(
                "  {:<12}   splits each part into {}\n",
                "",
                into.join(" + ")
            );
        }
        match &s.kind {
            ServerKind::Single => {}
            ServerKind::Batch(n) => {
                out += &format!("  {:<12}   processes batches of {n}\n", "");
                if let Some(w) = s.batch_wait {
                    out += &format!(
                        "  {:<12}   or of at least {} once the first has waited {}\n",
                        "",
                        w.min,
                        duration(w.max_wait.as_secs_f64())
                    );
                }
            }
            ServerKind::Assembly {
                recipe,
                makes,
                clock_of,
                by_group,
            } => {
                let mut kit: Vec<String> = recipe
                    .iter()
                    .map(|(e, n)| match n.fixed() {
                        Some(n) => format!("{n} {}", spec.entities[*e]),
                        None => format!("some {} (by a formula)", spec.entities[*e]),
                    })
                    .collect();
                if *by_group {
                    kit.push("the parts one split made".into());
                }
                let clock = clock_of.map_or(String::new(), |e| {
                    format!(", timed from its {}", spec.entities[e])
                });
                out += &format!(
                    "  {:<12}   assembles {} into 1 {}{clock}\n",
                    "",
                    kit.join(" + "),
                    spec.entities[*makes]
                );
            }
        }
        out += &sets_text(spec, &s.sets, "when a part is done");
        out += &signals_text(spec, &s.signals, "when a part is done");
        for f in &s.failures {
            out += &format!(
                "  {:<12}   fails ({}) after {}, down for {}\n",
                "",
                f.name,
                match &f.uptime {
                    Uptime::Time(d) => dist(d),
                    Uptime::Parts(c) => format!("{} parts", count_text(c)),
                },
                dist(&f.downtime)
            );
        }
        if s.inputs.len() > 1 {
            let names = conveyor_list(spec, &s.inputs);
            let rule = match s.input_rule {
                InputRule::Single => "single".to_string(),
                InputRule::FirstCome => "first come".to_string(),
                InputRule::Priority => "priority, in this order".to_string(),
                InputRule::RoundRobin => "round robin".to_string(),
                InputRule::Lowest(a) => format!("lowest {} first", spec.attributes[a].name),
                InputRule::Highest(a) => format!("highest {} first", spec.attributes[a].name),
            };
            out += &format!("  {:<12}   takes from {names} ({rule})\n", "");
        }
        if let Some(text) = routing(spec, &s.outputs, &s.routing) {
            out += &format!("  {:<12}   {text}\n", "");
        }
    }
    if !spec.resources.is_empty() {
        out += "\nresources\n";
        for r in &spec.resources {
            let schedule = r
                .schedule
                .map(|i| format!(", on schedule {}", spec.schedules[i].name))
                .unwrap_or_default();
            out += &format!(
                "  {:<12} capacity {}{schedule}\n",
                r.name,
                capacity_text(r.capacity, r.capacity_by_time.as_ref())
            );
            if !r.order.is_empty() {
                let servers: Vec<&str> = r
                    .order
                    .iter()
                    .map(|&s| spec.servers[s].name.as_str())
                    .collect();
                out += &format!("  {:<12}   serves {} first\n", "", servers.join(", then "));
            }
        }
    }
    if !spec.schedules.is_empty() {
        out += "\nschedules (weekly, from Monday 00:00)\n";
        for s in &spec.schedules {
            let hours: f64 = s
                .periods
                .iter()
                .map(|(a, b)| (*b - *a).as_secs_f64() / 3600.0)
                .sum();
            out += &format!(
                "  {:<12} {hours} h a week in {} periods\n",
                s.name,
                s.periods.len()
            );
        }
    }
    let queues: Vec<_> = spec.conveyors.iter().filter(|c| c.is_queue()).collect();
    if !queues.is_empty() {
        out += "\nqueues\n";
        for c in queues {
            let route = format!("{} -> {}", node_name(spec, c.from), node_name(spec, c.to));
            let holds = if c.capacity == u32::MAX {
                "no limit".to_string()
            } else {
                format!("holds {} {}", c.capacity, model.words.many)
            };
            let target = c
                .target_wait
                .map_or(String::new(), |t| format!(", target wait {}", duration(t)));
            let order = match &c.order {
                QueueOrder::FirstIn => String::new(),
                QueueOrder::LastIn => ", last in first out".to_string(),
                QueueOrder::Lowest(a) => format!(", lowest {} first", spec.attributes[*a].name),
                QueueOrder::Highest(a) => format!(", highest {} first", spec.attributes[*a].name),
                QueueOrder::LowestOf(_) => ", lowest value of its formula first".to_string(),
                QueueOrder::HighestOf(_) => ", highest value of its formula first".to_string(),
                QueueOrder::ByType(rank) => {
                    let mut types: Vec<usize> = (0..spec.entities.len()).collect();
                    types.sort_by_key(|&e| rank[e]);
                    let names: Vec<&str> =
                        types.iter().map(|&e| spec.entities[e].as_str()).collect();
                    format!(", by type: {}", names.join(", then "))
                }
            };
            out += &format!("  {:<12} {:<20} {holds}{target}{order}\n", c.name, route);
            if let Some(patience) = &c.patience {
                out += &format!(
                    "  {:<12}   gives up after waiting {}\n",
                    "",
                    per_type(spec, patience)
                );
            }
            match &c.hold {
                None => {}
                Some(Hold::Signal { signal, releases }) => {
                    out += &format!(
                        "  {:<12}   holds parts until {} (each lets {} go)\n",
                        "",
                        spec.signals[*signal],
                        releases.map_or("all waiting".to_string(), |n| format!("up to {n}"))
                    );
                }
                Some(Hold::Condition(condition)) => {
                    out += &format!(
                        "  {:<12}   holds parts until {}\n",
                        "",
                        formula(spec, condition)
                    );
                }
                Some(Hold::Match(m)) => {
                    let group = &spec.matches[*m];
                    let others: Vec<&str> = group
                        .queues
                        .iter()
                        .filter(|&&q| spec.conveyors[q].name != c.name)
                        .map(|&q| spec.conveyors[q].name.as_str())
                        .collect();
                    let by = group.by.map_or(String::new(), |a| {
                        format!(" with the same {}", spec.attributes[a].name)
                    });
                    out += &format!(
                        "  {:<12}   holds parts until matched{by} with {}\n",
                        "",
                        others.join(" and ")
                    );
                }
            }
        }
    }
    let transports: Vec<_> = spec
        .conveyors
        .iter()
        .filter(|c| c.transport_by().is_some())
        .collect();
    if !transports.is_empty() {
        out += "\ntransports\n";
        for c in transports {
            let route = format!("{} -> {}", node_name(spec, c.from), node_name(spec, c.to));
            let (fleets, distance) = c.transport_by().expect("a transport");
            let fleets: Vec<&str> = fleets
                .iter()
                .map(|&f| spec.vehicles[f].name.as_str())
                .collect();
            out += &format!(
                "  {:<12} {:<20} by {}, {distance} m\n",
                c.name,
                route,
                fleets.join(" or ")
            );
        }
    }
    if !spec.lines.is_empty() {
        out += "\npaced lines\n";
        for l in &spec.lines {
            let stations: Vec<&str> = l
                .stations
                .iter()
                .map(|&s| spec.servers[s].name.as_str())
                .collect();
            out += &format!(
                "  {:<12} {} move on together every {}\n",
                l.name,
                stations.join(", "),
                duration(l.takt.as_secs_f64())
            );
        }
    }
    if !spec.vehicles.is_empty() {
        out += "\nvehicles\n";
        for f in &spec.vehicles {
            out += &format!(
                "  {:<12} {} at {} m/s, load {}, unload {}, start at {}\n",
                f.name,
                f.count,
                f.speed,
                dist(&f.load_time),
                dist(&f.unload_time),
                node_name(spec, f.home)
            );
            if f.carries > 1 {
                out += &format!(
                    "  {:<12} carry up to {} parts a trip, waiting at most {} for more\n",
                    "",
                    f.carries,
                    duration(f.waits.as_secs_f64())
                );
            }
            if let Some(schedule) = f.schedule {
                out += &format!("  {:<12} work {}\n", "", spec.schedules[schedule].name);
            }
            for failure in &f.failures {
                if let Uptime::Time(uptime) = &failure.uptime {
                    out += &format!(
                        "  {:<12}   fail ({}) after {}, down for {}\n",
                        "",
                        failure.name,
                        dist(uptime),
                        dist(&failure.downtime)
                    );
                }
            }
        }
    }
    if spec.conveyors.iter().any(|c| c.is_belt()) {
        out += "\nconveyors\n";
    }
    for c in spec.conveyors.iter().filter(|c| c.is_belt()) {
        let route = format!("{} -> {}", node_name(spec, c.from), node_name(spec, c.to));
        if c.spacing == 0.0 {
            out += &format!(
                "  {:<12} {:<20} travel time {}, no limit\n",
                c.name,
                route,
                duration(c.transit_time())
            );
            continue;
        }
        out += &format!(
            "  {:<12} {:<20} {} m at {} m/s, holds {} {}, transit {}\n",
            c.name,
            route,
            c.length,
            c.speed,
            c.capacity,
            model.words.many,
            duration(c.transit_time())
        );
    }
    if spec
        .sinks
        .iter()
        .any(|s| !s.sets.is_empty() || !s.signals.is_empty())
    {
        out += "\nsinks\n";
        for s in &spec.sinks {
            out += &format!("  {}\n", s.name);
            out += &sets_text(spec, &s.sets, "as each part arrives");
            out += &signals_text(spec, &s.signals, "as each part arrives");
        }
    }
    let e = &spec.experiment;
    out += &format!(
        "\nexperiment: {} replications, warm-up {}, run length {}, seed {}{}\n",
        e.replications,
        duration(e.warmup.as_secs_f64()),
        duration(e.run_length.as_secs_f64()),
        e.seed,
        e.precision
            .map(|p| format!(", precision ± {}", precision::percent(p)))
            .unwrap_or_default()
    );
    out
}

/// The warning when key results are wider than the model's precision: which
/// ones, and about how many replications would make them all narrow enough.
fn precision_warning(check: &precision::PrecisionCheck) -> Option<String> {
    let wide: Vec<String> = check
        .results
        .iter()
        .filter(|r| !r.enough)
        .map(|r| format!("{} is {}", r.label, r.half_width_text()))
        .collect();
    let needed = check.replications_needed()?;
    Some(format!(
        "warning: {} replications aren't enough for ± {}: {}; about {needed} replications would do (see the report's replications check)",
        check.replications,
        precision::percent(check.target),
        wide.join(", "),
    ))
}

/// `12`, or `10 to 14`.
fn count_text(count: &Count) -> String {
    match count {
        Count::Fixed(n) => n.to_string(),
        Count::Uniform { min, max } => format!("{min} to {max}"),
        Count::Discrete { values, cumulative } => {
            let values: Vec<f64> = values.iter().map(|v| f64::from(*v)).collect();
            discrete_text(&values, cumulative, |v| v.to_string())
        }
    }
}

/// `discrete(2 min: 30%, 5 min: 70%)`, or a summary when there are many values.
fn discrete_text(values: &[f64], cumulative: &[f64], value: impl Fn(f64) -> String) -> String {
    if values.len() > 6 {
        return format!(
            "discrete({} values from {} to {})",
            values.len(),
            value(values.iter().copied().fold(f64::INFINITY, f64::min)),
            value(values.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        );
    }
    let mut before = 0.0;
    let items: Vec<String> = values
        .iter()
        .zip(cumulative)
        .map(|(v, c)| {
            let p = (c - before) * 100.0;
            before = *c;
            format!("{}: {}%", value(*v), (p * 10.0).round() / 10.0)
        })
        .collect();
    format!("discrete({})", items.join(", "))
}

fn conveyor_list(spec: &Spec, conveyors: &[usize]) -> String {
    conveyors
        .iter()
        .map(|&c| spec.conveyors[c].name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// How parts leave, for objects with several outgoing conveyors.
fn routing(spec: &Spec, outputs: &[usize], routing: &Routing) -> Option<String> {
    let names = conveyor_list(spec, outputs);
    match routing {
        Routing::Single => None,
        Routing::Probability(weights) => Some(format!(
            "sends to {}",
            outputs
                .iter()
                .zip(weights)
                .map(|(&c, w)| format!("{} {:.1}%", spec.conveyors[c].name, w * 100.0))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Routing::RoundRobin => Some(format!("sends to {names} (round robin)")),
        Routing::FirstAvailable => {
            Some(format!("sends to {names} (first available, in this order)"))
        }
        Routing::ShortestQueue => Some(format!("sends to {names} (shortest queue)")),
        Routing::ByType(routes) => Some(format!(
            "sends by part type: {}",
            routes
                .iter()
                .enumerate()
                .filter_map(|(e, c)| Some(format!(
                    "{} -> {}",
                    spec.entities[e],
                    spec.conveyors[(*c)?].name
                )))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Routing::ByCondition(routes) => Some(format!(
            "sends {}",
            routes
                .iter()
                .map(|(when, c)| match when {
                    Some(w) => format!("to {} when {}", spec.conveyors[*c].name, formula(spec, w)),
                    None => format!("otherwise to {}", spec.conveyors[*c].name),
                })
                .collect::<Vec<_>>()
                .join("; ")
        )),
        Routing::Among {
            routes,
            shortest,
            line,
        } => Some(format!(
            "sends to the {} of {}{}",
            if *shortest {
                "shortest queue"
            } else {
                "first available, in this order,"
            },
            routes
                .iter()
                .map(|(when, c)| match when {
                    Some(w) => format!("{} (when {})", spec.conveyors[*c].name, formula(spec, w)),
                    None => spec.conveyors[*c].name.clone(),
                })
                .collect::<Vec<_>>()
                .join(", "),
            if *line {
                ", counting the server each leads to"
            } else {
                ""
            }
        )),
    }
}

/// A capacity, or its periods of the day: `3`, `by time of day: 09:00-12:00 3, 12:00-14:00 5`.
fn capacity_text(capacity: u32, by_time: Option<&CapacityProfile>) -> String {
    let Some(profile) = by_time else {
        return capacity.to_string();
    };
    let clock = |t: SimTime| {
        let minutes = t.as_micros() / 60_000_000;
        format!("{:02}:{:02}", minutes / 60, minutes % 60)
    };
    let periods: Vec<String> = profile
        .periods
        .iter()
        .map(|&(s, e, n)| format!("{}-{} {n}", clock(s), clock(e)))
        .collect();
    let covered: i64 = profile
        .periods
        .iter()
        .map(|&(s, e, _)| (e - s).as_micros())
        .sum();
    let otherwise = if covered < CapacityProfile::DAY.as_micros() {
        " (0 otherwise)"
    } else {
        ""
    };
    format!("by time of day: {}{otherwise}", periods.join(", "))
}

/// A process time, or one per part type.
fn per_type(spec: &Spec, value: &PerType<Timing>) -> String {
    let timing = |t: &Timing| match t {
        Timing::Draw(d) => dist(d),
        Timing::Formula(f) => formula(spec, f),
    };
    match value {
        PerType::Same(d) => timing(d),
        PerType::ByType(times) => times
            .iter()
            .enumerate()
            .filter_map(|(e, d)| Some(format!("{} {}", spec.entities[e], timing(d.as_ref()?))))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn node_name(spec: &Spec, node: Node) -> &str {
    match node {
        Node::Source(i) => &spec.sources[i].name,
        Node::Server(i) => &spec.servers[i].name,
        Node::Sink(i) => &spec.sinks[i].name,
    }
}

/// One line per attribute a source or server sets.
fn sets_text(spec: &Spec, sets: &[(SetTarget, Expr)], when: &str) -> String {
    sets.iter()
        .map(|(target, f)| {
            let name = match *target {
                SetTarget::Attribute(a) => &spec.attributes[a].name,
                SetTarget::Variable(v) => &spec.variables[v].name,
            };
            format!("  {:<12}   sets {name} = {} {when}\n", "", formula(spec, f))
        })
        .collect()
}

fn signals_text(spec: &Spec, signals: &[usize], when: &str) -> String {
    signals
        .iter()
        .map(|&s| format!("  {:<12}   signals {} {when}\n", "", spec.signals[s]))
        .collect()
}

/// What a formula reads of an object's state, as the model writes it.
fn reading(spec: &Spec, r: Reading) -> String {
    let server = |s: usize| &spec.servers[s].name;
    let resource = |r: usize| &spec.resources[r].name;
    match r {
        Reading::Parts(Place::Server(s)) => format!("{}.parts", server(s)),
        Reading::Parts(Place::Conveyor(c)) => format!("{}.parts", spec.conveyors[c].name),
        Reading::Parts(Place::Source(_) | Place::Sink(_)) => "parts".into(),
        Reading::Busy(s) => format!("{}.busy", server(s)),
        Reading::Free(s) => format!("{}.free", server(s)),
        Reading::Capacity(s) => format!("{}.capacity", server(s)),
        Reading::Down(s) => format!("{}.down", server(s)),
        Reading::ResourceBusy(r) => format!("{}.busy", resource(r)),
        Reading::ResourceFree(r) => format!("{}.free", resource(r)),
        Reading::ResourceCapacity(r) => format!("{}.capacity", resource(r)),
    }
}

/// A formula as the engine understood it, fully parenthesized.
fn formula(spec: &Spec, f: &Expr) -> String {
    match f {
        Expr::Value(v) => v.to_string(),
        Expr::Seconds(s) => duration(*s),
        Expr::Attribute(a) => spec.attributes[*a].name.clone(),
        Expr::Variable(v) => spec.variables[*v].name.clone(),
        Expr::Reading(i) => reading(spec, spec.readings[*i - spec.variables.len()]),
        Expr::Now => "now".into(),
        Expr::Calendar { field, .. } => match field {
            CalendarField::DayOfMonth => "day_of_month",
            CalendarField::Month => "month",
            CalendarField::DaysInMonth => "days_in_month",
        }
        .into(),
        Expr::Draw { distribution, time } => {
            let value = |v: f64| if *time { duration(v) } else { v.to_string() };
            dist_body(distribution, &value)
        }
        Expr::IsType(e) => format!("type == {}", spec.entities[*e]),
        Expr::Lookup { name, .. } => name.to_string(),
        Expr::Neg(x) => format!("-{}", formula(spec, x)),
        Expr::Not(x) => format!("not {}", formula(spec, x)),
        Expr::Floor(x) => format!("floor({})", formula(spec, x)),
        Expr::If(c, a, b) => format!(
            "if({}, {}, {})",
            formula(spec, c),
            formula(spec, a),
            formula(spec, b)
        ),
        Expr::Binary(op @ (BinaryOp::Mod | BinaryOp::Min | BinaryOp::Max), a, b) => {
            let name = match op {
                BinaryOp::Mod => "mod",
                BinaryOp::Min => "min",
                _ => "max",
            };
            format!("{name}({}, {})", formula(spec, a), formula(spec, b))
        }
        Expr::Binary(op, a, b) => {
            let symbol = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Mod | BinaryOp::Min | BinaryOp::Max => {
                    unreachable!("written as functions above")
                }
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::And => "and",
                BinaryOp::Or => "or",
            };
            let side = |x: &Expr| match x {
                Expr::Binary(..) => format!("({})", formula(spec, x)),
                _ => formula(spec, x),
            };
            format!("{} {symbol} {}", side(a), side(b))
        }
    }
}

fn dist(d: &Distribution) -> String {
    if let Distribution::Constant(v) = *d {
        return duration(v);
    }
    format!("{}, mean {}", dist_body(d, &duration), duration(d.mean()))
}

/// A distribution with its parameters written by `value` (shapes are plain numbers).
fn dist_body(d: &Distribution, duration: &dyn Fn(f64) -> String) -> String {
    match *d {
        Distribution::Constant(v) => duration(v),
        Distribution::Exponential { mean } => format!("exponential({})", duration(mean)),
        Distribution::Uniform { min, max } => {
            format!("uniform({}, {})", duration(min), duration(max))
        }
        Distribution::Triangular { min, mode, max } => format!(
            "triangular({}, {}, {})",
            duration(min),
            duration(mode),
            duration(max)
        ),
        Distribution::Pert { min, mode, max } => format!(
            "pert({}, {}, {})",
            duration(min),
            duration(mode),
            duration(max)
        ),
        Distribution::Beta {
            alpha,
            beta,
            min,
            max,
        } => format!(
            "beta(alpha {alpha}, beta {beta}, from {} to {})",
            duration(min),
            duration(max)
        ),
        Distribution::Normal { mean, sd } => {
            // Where the cut at zero moves the mean, say so: the mean printed
            // after it is the actual one.
            let cut = if mean < 3.0 * sd { ", cut at 0" } else { "" };
            format!("normal(mean {}, sd {}{cut})", duration(mean), duration(sd))
        }
        Distribution::Lognormal { mean, sd } => {
            format!("lognormal(mean {}, sd {})", duration(mean), duration(sd))
        }
        Distribution::Weibull { shape, scale } => {
            format!("weibull(shape {shape}, scale {})", duration(scale))
        }
        Distribution::Gamma { shape, scale } => {
            format!("gamma(shape {shape}, scale {})", duration(scale))
        }
        Distribution::Empirical { ref points } => format!(
            "empirical({} values from {} to {})",
            points.len(),
            duration(points[0]),
            duration(points[points.len() - 1])
        ),
        Distribution::Discrete {
            ref values,
            ref cumulative,
        } => discrete_text(values, cumulative, duration),
        Distribution::Shifted { fixed, ref drawn } => {
            format!("{} + {}", duration(fixed), dist_body(drawn, duration))
        }
    }
}

/// Seconds in the largest unit that keeps the number readable.
fn duration(seconds: f64) -> String {
    let (value, unit) = if seconds >= 86400.0 * 2.0 {
        (seconds / 86400.0, "d")
    } else if seconds >= 3600.0 {
        (seconds / 3600.0, "h")
    } else if seconds >= 60.0 {
        (seconds / 60.0, "min")
    } else {
        (seconds, "s")
    };
    let rounded = (value * 100.0).round() / 100.0;
    format!("{rounded} {unit}")
}

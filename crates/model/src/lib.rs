//! Model file loading: YAML parsing, validation and unit conversion.
//!
//! This is the only layer that knows about units. Everything it hands to the
//! engine is already in standard units (seconds as `SimTime`, meters).

mod build;
mod data;
mod diagnostic;
mod expr;
pub mod fitting;
mod formula;
mod layout;
mod messages;
mod raw;
mod scenario;
mod units;
mod yaml_out;

use serde::de::DeserializeOwned;
use serde_saphyr::{MessageFormatter, UserMessageFormatter};
use simulancer_engine::Spec;

pub use data::{
    DataFiles, NoDataFiles, check_path as check_data_path, columns as data_columns, parse_column,
    row_count as data_rows,
};
pub use diagnostic::{Diagnostic, LoadError, Position, Span};
pub use layout::{
    DrawnAs, LAYOUT_FORMAT, LOOKS, Layout, PlacedConveyor, PlacedObject, load_layout,
};
pub use raw::{EventLog, SummaryItem};
pub use scenario::{
    Merged, SCENARIO_FORMAT, Scenario, ScenarioError, is_scenario, load_scenario,
    load_scenario_with_data, merge, parse_scenario,
};
pub use yaml_out::to_yaml;

/// The `format:` value this version reads.
pub const FORMAT: &str = "simulancer/0.1";

/// A loaded and validated model.
#[derive(Debug, Clone)]
pub struct Model {
    pub name: String,
    pub description: Option<String>,
    /// What flows through the model, for people: "part"/"parts" by default.
    pub words: Words,
    pub spec: Spec,
    pub outputs: Outputs,
    /// What the results should be (`expect:`), checked after a run.
    pub expectations: Vec<Expectation>,
    /// What the real system did (`observed:`), compared after a run.
    pub observations: Vec<Observation>,
}

/// Values of a measure observed in the real system, one per period (a week,
/// a month...), to compare with the model's.
#[derive(Debug, Clone, PartialEq)]
pub struct Observation {
    pub label: Option<String>,
    pub object: String,
    pub measure: String,
    pub values: Vec<Bound>,
    /// Where the values come from, for people.
    pub source: Option<String>,
    /// How far from the model (a share of its mean) still counts as close.
    pub close_within: Option<f64>,
    /// Kept out of calibration (`holdout: true`): a period to check the
    /// calibrated model on.
    pub holdout: bool,
    pub line: Option<u64>,
}

/// One expected result: a measure of an object, and the range its mean (or
/// its whole confidence interval) should stay in.
#[derive(Debug, Clone, PartialEq)]
pub struct Expectation {
    pub label: Option<String>,
    pub object: String,
    pub measure: String,
    pub at_least: Option<Bound>,
    pub at_most: Option<Bound>,
    /// The whole 95% interval must be in range, not only the mean.
    pub whole_interval: bool,
    /// Where it is in the file.
    pub line: Option<u64>,
}

/// A limit as written, with the readings it allows; which one applies
/// depends on the measure's unit.
#[derive(Debug, Clone, PartialEq)]
pub struct Bound {
    pub text: String,
    /// A plain number (counts, parts, throughput).
    pub number: Option<f64>,
    /// A time, in seconds (a plain number is in the model's time unit).
    pub seconds: Option<f64>,
    /// A percentage, as a share: `85%` is 0.85.
    pub share: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Words {
    pub one: String,
    pub many: String,
}

impl Default for Words {
    fn default() -> Self {
        Words {
            one: "part".into(),
            many: "parts".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Outputs {
    pub event_log: EventLog,
    pub summary: Vec<SummaryItem>,
    pub throughput_per: ThroughputPer,
    /// Cost rates set on objects (`cost:`): the run reports costs when any is.
    pub costs: Costs,
    /// Power per state set on servers and vehicles (`energy:`).
    pub energy: Energy,
}

/// Power drawn by servers (per unit of capacity) and vehicles (per vehicle)
/// in each state, in kW, and what a kWh costs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Energy {
    pub servers: Vec<Option<Power>>,
    pub vehicles: Vec<Option<Power>>,
    pub price: Option<f64>,
}

impl Energy {
    pub fn any(&self) -> bool {
        self.servers
            .iter()
            .chain(&self.vehicles)
            .any(Option::is_some)
    }
}

/// kW while working (busy), idle (or blocked, or waiting), failed and off shift.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Power {
    pub working: f64,
    pub idle: f64,
    pub failed: f64,
    pub off: f64,
}

/// Cost rates (`cost:` on objects), plain numbers in the model's one
/// currency, indexed like the spec's objects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Costs {
    pub sources: Vec<Option<PartCost>>,
    pub servers: Vec<Option<TimeCost>>,
    pub resources: Vec<Option<TimeCost>>,
    pub vehicles: Vec<Option<TimeCost>>,
    /// Indexed like `Spec::conveyors`: conveyors and queues (not transports).
    pub conveyors: Vec<Option<ConnectionCost>>,
}

/// A conveyor's or a queue's cost rates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConnectionCost {
    /// Running it, per hour (conveyors).
    pub per_hour: f64,
    /// Each part on it or waiting in it, per hour.
    pub per_part_hour: f64,
}

impl Costs {
    /// Whether the model sets any cost.
    pub fn any(&self) -> bool {
        self.sources.iter().any(Option::is_some)
            || self.servers.iter().any(Option::is_some)
            || self.resources.iter().any(Option::is_some)
            || self.vehicles.iter().any(Option::is_some)
            || self.conveyors.iter().any(Option::is_some)
    }
}

/// What a unit of capacity (a server slot, a resource unit, a vehicle)
/// costs per hour.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimeCost {
    /// Per hour it's available (on shift), busy or not.
    pub per_hour: f64,
    /// On top, per hour it's busy.
    pub busy_per_hour: f64,
    /// Per hour of overtime (`finish_work`).
    pub overtime_per_hour: f64,
}

/// What a source's parts cost.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PartCost {
    /// Each part created (or delivered, when restocking).
    pub per_part: f64,
    /// Each order placed (restocking).
    pub per_order: f64,
}

/// What throughput is counted per.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ThroughputPer {
    #[default]
    Hour,
    Day,
    Week,
    /// Per hour the schedule (an index into `Spec::schedules`) is on.
    WorkingHour(usize),
}

/// Parses and validates a model from YAML source text.
/// A limit as written outside a model (a target on the Simulation page),
/// with every reading it allows, like an expected result's.
pub fn read_limit(text: &str) -> Bound {
    build::read_limit(text)
}

pub fn load_str(source: &str) -> Result<Model, LoadError> {
    load_with_data(source, &NoDataFiles)
}

/// [`load_str`] for a model that may read data files (`file:`), through
/// `data`.
pub fn load_with_data(source: &str, data: &dyn DataFiles) -> Result<Model, LoadError> {
    let raw: raw::RawModel = parse_yaml(source)?;
    build::build(raw, data).map_err(LoadError::Invalid)
}

/// The model with its observed data resampled (with replacement) for
/// resample `b`, to see how much the data's sample size adds to the
/// results' uncertainty: every data file but tables, arrival times and rates,
/// which are lookups, traces and plans, not samples. A data file's header stays; its rows
/// are drawn from its own rows, as many as it has, from a stream named after
/// the file. Distributions written out in the model aren't resampled.
pub fn load_resampled(source: &str, data: &dyn DataFiles, b: u32) -> Result<Model, LoadError> {
    let raw: raw::RawModel = parse_yaml(source)?;
    let mut keep: Vec<String> = raw
        .tables
        .0
        .iter()
        .filter_map(|(_, t)| Some(t.file.as_ref()?.value.clone()))
        .collect();
    for (_, s) in &raw.sources.0 {
        if let Some(a) = &s.arrival_times {
            keep.push(a.value.file.clone());
        }
        // Rates are a plan, not a sample.
        if let Some(r) = &s.arrivals_per_hour {
            for (key, value) in &r.value.0 {
                if let (true, raw::RawRate::Text(file)) = (key.value == "file", &value.value) {
                    keep.push(file.clone());
                }
            }
        }
    }
    let resampled = data::Resampled {
        inner: data,
        seed: raw.experiment.seed,
        resample: b,
        keep,
    };
    build::build(raw, &resampled).map_err(LoadError::Invalid)
}

/// A model file as a generic tree (maps in file order): what scenario change
/// paths address. Not validated; use [`load_str`] for that.
pub fn to_tree(source: &str) -> Result<serde_json::Value, LoadError> {
    parse_yaml(source)
}

/// Parses YAML with the project's strict settings.
fn parse_yaml<T: DeserializeOwned>(source: &str) -> Result<T, LoadError> {
    let options = serde_saphyr::options! {
        // Only `true`/`false` are booleans; `yes`, `no`, `on` and `off` are not.
        strict_booleans: true,
    };
    serde_saphyr::from_str_with_options(source, options).map_err(|err| {
        let position = err.location().as_ref().and_then(Position::from_location);
        let message = UserMessageFormatter.format_message(&err);
        LoadError::Syntax(Diagnostic::new(
            position,
            messages::friendlier(source, position.map(|p| (p.line, p.column)), &message),
        ))
    })
}

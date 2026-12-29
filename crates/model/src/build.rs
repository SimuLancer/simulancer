//! Validation: turns a [`RawModel`] into an engine [`Spec`], collecting every
//! problem instead of stopping at the first one.

mod attributes;
mod calendar;
mod checks;
mod connections;
mod costs;
mod expected;
mod lines;
mod measures;
mod queues;
mod resources;
mod routing;
mod servers;
mod sources;
mod tables;
mod times;
mod variables;
mod vehicles;

use std::cell::RefCell;
use std::collections::HashMap;

use serde_saphyr::Spanned;
use simulancer_engine::SimTime;
use simulancer_engine::spec::{Distribution, Experiment, Node, Sink, Spec};

use crate::ThroughputPer;
use crate::data::DataFiles;
use crate::diagnostic::{Diagnostic, Position};
use crate::formula::{self, Names};
use crate::raw::{self, RawModel, Scalar};
use crate::units::{DefaultUnits, Dimension, convert_number, parse_quantity};
use crate::{FORMAT, Model, Outputs, Words};
use attributes::signals;
use checks::{check_carried, check_part_types, check_rates, check_reachability, check_stock};
use costs::{costs, energy, part_costs};
pub(crate) use expected::read_limit;
use expected::{expectations, observations};

/// Checks a model as written and turns it into one the engine can run, or
/// into every problem found, in the file's order.
pub(crate) fn build(mut raw: RawModel, data: &dyn DataFiles) -> Result<Model, Vec<Diagnostic>> {
    let mut b = Builder {
        defaults: DefaultUnits::default(),
        diagnostics: Vec::new(),
        data,
        named: HashMap::new(),
        tables: Vec::new(),
        constants: HashMap::new(),
    };
    b.header(&raw);
    b.numbers(&mut raw);
    let raw = raw;

    // Names, in the order they're needed: formulas read the first date,
    // attributes, variables and tables, and everything else reads formulas.
    let first_day = raw
        .experiment
        .starts_on
        .as_ref()
        .and_then(|d| b.first_day(d));
    let units = b.units(&raw);
    b.named_distributions(&raw);
    for (name, _) in &raw.entities.0 {
        b.check_name(name);
    }
    let entities = keys(&raw.entities);
    let entity_index = entities.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let (attributes, attribute_kinds) = b.attributes(&raw);
    let (variables, variable_names) = b.variables(&raw, &attribute_kinds);
    let tables = b.tables(&raw, &entities, &attribute_kinds, &variable_names);
    b.tables = tables.clone();
    let signals = signals(&raw);
    let schedules = b.schedules(&raw);
    let objects = b.objects(&raw);
    let readable = readable(&raw, &objects);
    let readings = RefCell::new(Vec::new());
    let scope = Scope {
        raw: &raw,
        objects,
        types: Types {
            index: &entity_index,
            names: &entities,
        },
        names: Names {
            attributes: &attribute_kinds,
            entities: &entities,
            variables: &variable_names,
            tables: &tables,
            objects: &readable,
            readings: &readings,
            first_day,
        },
        connections: [
            keys(&raw.conveyors),
            keys(&raw.queues),
            keys(&raw.transports),
        ]
        .concat(),
        schedules: keys(&raw.schedules),
        signals: signals.iter().map(|(s, _)| s.to_string()).collect(),
    };

    // Connections before the objects at their ends, which look theirs up.
    let mut links = Links::new(&scope);
    let mut conveyors = b.conveyors(&scope, &mut links);
    let (queues, matches) = b.queues(&scope, &mut links);
    let vehicles = b.vehicles(&scope);
    let transports = b.transports(&scope, &mut links);
    conveyors.extend(queues);
    conveyors.extend(transports);
    let sources = b.sources(&scope, &links);
    let resources = b.resources(&scope);
    let servers = b.servers(&scope, &links);
    let sinks = b.sinks(&scope, &links);
    b.check_signals(&signals, &links);
    let measures = b.measures(&scope);
    if raw.sources.0.is_empty() {
        b.diagnostics.push(Diagnostic::new(
            None,
            "the model has no sources".to_string(),
        ));
    }

    let experiment = b.experiment(&raw.experiment);
    let (expectations, problems) = expectations(&raw, &b.defaults);
    b.diagnostics.extend(problems);
    let (observations, problems) = observations(&raw, &b.defaults);
    b.diagnostics.extend(problems);
    let lines = b.lines(&raw);
    let words = b.words(&raw);
    let throughput_per = b.throughput_per(&scope);
    let costs = costs(&mut b, &raw);
    let energy = energy(&mut b, &raw);
    b.movers(&raw, &vehicles, &resources);

    if !b.diagnostics.is_empty() {
        // File order; errors without a position last.
        b.diagnostics.sort_by_key(|d| {
            d.position
                .map_or((true, 0, 0), |p| (false, p.line, p.column))
        });
        return Err(b.diagnostics);
    }

    let mut spec = Spec {
        entities: entities.iter().map(|n| n.to_string()).collect(),
        units,
        attributes,
        sources,
        servers,
        conveyors,
        sinks,
        resources,
        schedules,
        vehicles,
        lines,
        measures,
        variables,
        signals: scope.signals,
        matches,
        readings: readings.borrow().clone(),
        experiment: experiment.expect("no diagnostics means the experiment is valid"),
        part_costs: None,
    };
    spec.part_costs = part_costs(&spec, &costs);
    check_reachability(&spec, &raw)?;
    check_part_types(&spec, &raw)?;
    check_stock(&mut spec, &raw)?;
    check_carried(&spec, &raw)?;
    check_rates(&spec, &raw)?;

    Ok(Model {
        expectations,
        observations,
        name: raw.name.value,
        description: raw.description,
        words,
        spec,
        outputs: Outputs {
            event_log: raw.outputs.event_log,
            summary: raw.outputs.summary,
            throughput_per,
            costs,
            energy,
        },
    })
}

/// A map's names, in the file's order.
fn keys<T>(map: &raw::OrderedMap<T>) -> Vec<&str> {
    map.0.iter().map(|(n, _)| n.value.as_str()).collect()
}

/// The objects whose state formulas read (`queue.parts`, `server.busy`).
fn readable<'r>(
    raw: &RawModel,
    objects: &HashMap<&'r str, Object>,
) -> Vec<(&'r str, formula::Object)> {
    let mut readable: Vec<_> = objects
        .iter()
        .filter_map(|(n, o)| {
            let object = match o.kind {
                Kind::Server => formula::Object::Server(o.index),
                Kind::Conveyor => formula::Object::Connection(o.index),
                Kind::Queue => formula::Object::Connection(raw.conveyors.0.len() + o.index),
                Kind::Transport => formula::Object::Connection(
                    raw.conveyors.0.len() + raw.queues.0.len() + o.index,
                ),
                Kind::Resource => formula::Object::Resource(o.index),
                _ => return None,
            };
            Some((*n, object))
        })
        .collect();
    readable.sort_by(|a, b| a.0.cmp(b.0));
    readable
}

/// The model as written, and what its objects can refer to by name.
struct Scope<'a> {
    raw: &'a RawModel,
    objects: HashMap<&'a str, Object>,
    types: Types<'a>,
    /// What formulas can name.
    names: Names<'a>,
    /// Conveyors, queues and transports, in `Spec::conveyors` order.
    connections: Vec<&'a str>,
    schedules: Vec<&'a str>,
    signals: Vec<String>,
}

impl Scope<'_> {
    /// The source, server or sink with a name: somewhere vehicles can be.
    fn place(&self, name: &str) -> Option<Node> {
        let object = self.objects.get(name)?;
        match object.kind {
            Kind::Source => Some(Node::Source(object.index)),
            Kind::Server => Some(Node::Server(object.index)),
            Kind::Sink => Some(Node::Sink(object.index)),
            _ => None,
        }
    }
}

/// What the connections say about the objects at their ends: the indices in
/// `Spec::conveyors` of those into and out of each.
struct Links {
    source_outputs: Vec<Vec<usize>>,
    server_inputs: Vec<Vec<usize>>,
    server_outputs: Vec<Vec<usize>>,
    sink_inputs: Vec<Vec<usize>>,
    /// Which signals some queue holds for.
    awaited: Vec<bool>,
    /// Whether every connection has its two ends. One pointing at a misspelled
    /// name would also leave its intended target "unconnected"; those
    /// follow-on errors are skipped, to report only the cause.
    ok: bool,
}

impl Links {
    fn new(scope: &Scope) -> Self {
        let raw = scope.raw;
        Links {
            source_outputs: vec![Vec::new(); raw.sources.0.len()],
            server_inputs: vec![Vec::new(); raw.servers.0.len()],
            server_outputs: vec![Vec::new(); raw.servers.0.len()],
            sink_inputs: vec![Vec::new(); raw.sinks.0.len()],
            awaited: vec![false; scope.signals.len()],
            ok: true,
        }
    }
}

struct Types<'a> {
    index: &'a HashMap<&'a str, usize>,
    names: &'a [&'a str],
}

impl Types<'_> {
    fn list(&self) -> String {
        if self.names.is_empty() {
            return "none".into();
        }
        self.names
            .iter()
            .map(|n| format!("`{n}`"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Source,
    Server,
    Conveyor,
    Queue,
    Transport,
    Fleet,
    Sink,
    Resource,
}

impl Kind {
    fn describe(self) -> &'static str {
        match self {
            Kind::Source => "source",
            Kind::Server => "server",
            Kind::Conveyor => "conveyor",
            Kind::Queue => "queue",
            Kind::Transport => "transport",
            Kind::Fleet => "fleet of vehicles",
            Kind::Sink => "sink",
            Kind::Resource => "resource",
        }
    }
}

#[derive(Clone, Copy)]
struct Object {
    kind: Kind,
    index: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum End {
    From,
    To,
}

struct Builder<'a> {
    defaults: DefaultUnits,
    diagnostics: Vec<Diagnostic>,
    /// Reads the data files the model names (`file:`).
    data: &'a dyn DataFiles,
    /// The model's named distributions (`distributions:`); `None` for one
    /// with an error, reported at its definition.
    named: HashMap<String, Option<Distribution>>,
    /// The model's tables (`tables:`), for times read from a column.
    tables: Vec<formula::Table>,
    /// Variables, for distributions (#314): the starting value of each, or
    /// the object whose `sets` changes it.
    constants: HashMap<String, Result<f64, String>>,
}

impl Builder<'_> {
    fn error<T>(&mut self, at: &Spanned<T>, message: String) {
        self.diagnostics.push(Diagnostic::new(
            Position::from_location(&at.referenced),
            message,
        ));
    }

    /// What's wrong with the formula at `at`.
    fn wrong_formula<T>(&mut self, at: &Spanned<T>, wrong: formula::Wrong) {
        self.diagnostics.push(Diagnostic {
            span: wrong.span,
            ..Diagnostic::new(Position::from_location(&at.referenced), wrong.message)
        });
    }

    /// Names end up in event logs, CSV columns and command lines, so keep them simple.
    fn check_name(&mut self, name: &Spanned<String>) {
        let mut chars = name.value.chars();
        let valid = chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid {
            self.error(
                name,
                format!(
                    "`{}` is not a valid name: use letters, digits, `_` and `-`, starting with a letter or `_`",
                    name.value
                ),
            );
        }
    }

    /// Objects and measures can't have a hyphen: formulas read objects by
    /// name (`lane_1.parts`), where `-` means minus.
    fn check_no_hyphen(&mut self, name: &Spanned<String>) {
        if name.value.contains('-') {
            self.error(
                name,
                format!(
                    "`{}` can't be the name of an object or a measure: `-` means minus in formulas (use `_`: `{}`)",
                    name.value,
                    name.value.replace('-', "_")
                ),
            );
        }
    }

    fn default_unit(
        &mut self,
        unit: &Option<Spanned<String>>,
        dimension: Dimension,
    ) -> Option<String> {
        let unit = unit.as_ref()?;
        match DefaultUnits::check(&unit.value, dimension) {
            Ok(()) => Some(unit.value.clone()),
            Err(message) => {
                self.error(unit, message);
                None
            }
        }
    }

    fn quantity(&mut self, value: &Spanned<Scalar>, dimension: Dimension) -> Option<f64> {
        let result = match &value.value {
            Scalar::Number(n) => convert_number(*n, dimension, &self.defaults),
            Scalar::Text(t) => parse_quantity(t, dimension, &self.defaults),
        };
        result.map_err(|message| self.error(value, message)).ok()
    }

    fn positive_quantity(
        &mut self,
        value: &Spanned<Scalar>,
        dimension: Dimension,
        what: &str,
    ) -> Option<f64> {
        let quantity = self.quantity(value, dimension)?;
        if quantity <= 0.0 {
            self.error(value, format!("{what} must be greater than zero"));
            return None;
        }
        Some(quantity)
    }

    fn zero_or_more_quantity(
        &mut self,
        value: &Spanned<Scalar>,
        dimension: Dimension,
        what: &str,
    ) -> Option<f64> {
        let quantity = self.quantity(value, dimension)?;
        if quantity.is_nan() || quantity < 0.0 {
            self.error(value, format!("{what} must be zero or more"));
            return None;
        }
        Some(quantity)
    }

    /// A part type by name, or an error (at `at`) naming the known ones.
    fn part_type<T>(
        &mut self,
        at: &Spanned<T>,
        name: &str,
        types: &Types,
        what: &str,
    ) -> Option<usize> {
        match types.index.get(name) {
            Some(&e) => Some(e),
            None => {
                self.error(
                    at,
                    format!(
                        "{what} `{name}`, which isn't listed under `entities` (part types: {})",
                        types.list()
                    ),
                );
                None
            }
        }
    }

    fn experiment(&mut self, e: &raw::RawExperiment) -> Option<Experiment> {
        let replications = if e.replications.value == 0 {
            self.error(
                &e.replications,
                "`replications` must be at least 1".to_string(),
            );
            None
        } else {
            Some(e.replications.value)
        };
        let warmup = match &e.warmup {
            Some(w) => self.duration(w, true, "`warmup`"),
            None => Some(SimTime::ZERO),
        };
        let run_length = self.duration(&e.run_length, false, "`run_length`");
        let precision = match &e.precision {
            None => Some(None),
            Some(p) => {
                let share = match &p.value {
                    Scalar::Text(t) => t
                        .trim()
                        .strip_suffix('%')
                        .and_then(|n| n.trim().parse::<f64>().ok())
                        .map(|n| n / 100.0),
                    Scalar::Number(_) => None,
                };
                match share {
                    Some(s) if s > 0.0 && s < 1.0 => Some(Some(s)),
                    Some(_) => {
                        self.error(p, "`precision` must be between 0% and 100%".to_string());
                        None
                    }
                    None => {
                        self.error(
                            p,
                            "`precision` is a percentage, like `5%` (the confidence intervals of the key results, as a share of their mean)".to_string(),
                        );
                        None
                    }
                }
            }
        };
        let input_resamples = match &e.input_uncertainty {
            None => Some(None),
            Some(u) if (2..=200).contains(&u.value.resamples.value) => {
                Some(Some(u.value.resamples.value))
            }
            Some(u) => {
                self.error(
                    &u.value.resamples,
                    "`resamples` is from 2 to 200: how many times the observed data is resampled and the model run again".to_string(),
                );
                None
            }
        };
        Some(Experiment {
            replications: replications?,
            warmup: warmup?,
            run_length: run_length?,
            seed: e.seed,
            precision: precision?,
            input_resamples: input_resamples?,
        })
    }

    /// The model's format, name and default units.
    fn header(&mut self, raw: &RawModel) {
        if raw.format.value != FORMAT {
            self.error(
                &raw.format,
                format!(
                    "unsupported format `{}` (this version reads `{FORMAT}`)",
                    raw.format.value
                ),
            );
        }
        self.check_name(&raw.name);
        if let Some(units) = &raw.units {
            self.defaults.time = self.default_unit(&units.time, Dimension::Time);
            self.defaults.length = self.default_unit(&units.length, Dimension::Length);
        }
    }

    /// What one part of each type holds, for results per unit (#318).
    fn units(&mut self, raw: &RawModel) -> Vec<u32> {
        raw.entities
            .0
            .iter()
            .map(|(name, e)| match &e.units {
                None => 1,
                Some(u) if u.value.n >= 1 => u.value.n,
                Some(u) => {
                    self.error(
                        u,
                        format!(
                            "part type `{}`: `units` is how many units one part holds, 1 or more",
                            name.value
                        ),
                    );
                    1
                }
            })
            .collect()
    }

    /// The objects connections refer to by name. Sources, servers, conveyors,
    /// queues, transports, vehicles, sinks and resources share one namespace.
    fn objects<'r>(&mut self, raw: &'r RawModel) -> HashMap<&'r str, Object> {
        fn names<T>(map: &raw::OrderedMap<T>) -> Vec<&Spanned<String>> {
            map.0.iter().map(|(n, _)| n).collect()
        }
        let mut objects: HashMap<&str, Object> = HashMap::new();
        let all_names = [
            (names(&raw.sources), Kind::Source),
            (names(&raw.servers), Kind::Server),
            (names(&raw.conveyors), Kind::Conveyor),
            (names(&raw.queues), Kind::Queue),
            (names(&raw.transports), Kind::Transport),
            (names(&raw.vehicles), Kind::Fleet),
            (names(&raw.sinks), Kind::Sink),
            (names(&raw.resources), Kind::Resource),
        ];
        for (names, kind) in &all_names {
            for (i, name) in names.iter().enumerate() {
                self.check_name(name);
                self.check_no_hyphen(name);
                match objects.get(name.value.as_str()) {
                    Some(existing) => self.error(
                        name,
                        format!(
                            "`{}` is already used by a {}; names must be unique across sources, servers, conveyors, queues, transports, vehicles, sinks and resources",
                            name.value,
                            existing.kind.describe()
                        ),
                    ),
                    None => {
                        objects.insert(&name.value, Object { kind: *kind, index: i });
                    }
                }
            }
        }
        objects
    }

    /// The model's sinks.
    fn sinks(&mut self, scope: &Scope, links: &Links) -> Vec<Sink> {
        let raw = scope.raw;
        let mut sinks = Vec::new();
        for (i, (name, sink)) in raw.sinks.0.iter().enumerate() {
            if links.ok && links.sink_inputs[i].is_empty() {
                self.error(
                    name,
                    format!("sink `{}` has no incoming conveyor or queue", name.value),
                );
            }
            let sets = self.sets_only_variables(name, &sink.sets, &scope.names);
            sinks.push(Sink {
                name: name.value.clone(),
                sets: sets.unwrap_or_default(),
                signals: self.signals_sent(&sink.signals, &scope.signals),
            });
        }
        sinks
    }

    /// What the model calls its parts (`parts:`).
    fn words(&mut self, raw: &RawModel) -> Words {
        match &raw.parts {
            None => Words::default(),
            Some(w) => {
                for word in [&w.one, &w.many] {
                    let text = word.value.trim();
                    if text.is_empty() || text.len() > 40 || text.contains(['\n', '{', '}']) {
                        self.error(
                            word,
                            "`parts` words are short names, like `one: customer, many: customers`"
                                .to_string(),
                        );
                    }
                }
                Words {
                    one: w.one.value.trim().to_string(),
                    many: w.many.value.trim().to_string(),
                }
            }
        }
    }

    /// The time throughput is given per.
    fn throughput_per(&mut self, scope: &Scope) -> ThroughputPer {
        match &scope.raw.outputs.throughput_per {
            None => ThroughputPer::Hour,
            Some(per) => match per.value.as_str() {
                "hour" => ThroughputPer::Hour,
                "day" => ThroughputPer::Day,
                "week" => ThroughputPer::Week,
                name => match scope.schedules.iter().position(|s| *s == name) {
                    Some(i) => ThroughputPer::WorkingHour(i),
                    None => {
                        self.error(
                            per,
                            format!(
                                "`throughput_per` is `hour`, `day`, `week` or a schedule's name (for per working hour), not `{name}`"
                            ),
                        );
                        ThroughputPer::Hour
                    }
                },
            },
        }
    }
}

//! Validation: turns a [`RawModel`] into an engine [`Spec`], collecting every
//! problem instead of stopping at the first one.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_saphyr::{Location, Spanned};
use simulancer_engine::SimTime;
use simulancer_engine::spec::{
    Arrivals, Attribute, BatchWait, CapacityProfile, Changeover, ConnectionKind, Conveyor, Count,
    Distribution, Experiment, Expr, Failure, FailureClock, Fleet, Hold, InputRule, KitCount,
    LookupKey, MAX_ATTRIBUTES, MAX_CARRIED, MAX_TIMED, Match, Measure, MeasureKind, Node,
    OnFailure, OrderQuantity, PacedLine, PartCosts, PartFilter, PerType, PickUp, Place, QueueOrder,
    ReplayRows, Resource, Restock, Routing, Schedule, Server, ServerKind, SetTarget, Sink, Source,
    Spec, Timing, Uptime, Variable, Walks, WhenBlocked,
};

use crate::ThroughputPer;
use crate::data::{DataFiles, FileArgs, TableText, frequencies, read_column, read_table};
use crate::diagnostic::{Diagnostic, Position};
use crate::expr::{constant, parse_time_distribution_with};
use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel, Scalar};
use crate::units::{DefaultUnits, Dimension, convert_number, parse_quantity};
use crate::{Costs, FORMAT, Model, Outputs, PartCost, TimeCost, Words};

/// Numbers written as formulas over the model's variables (#314), worked out
/// when it loads from the variables' starting values.
struct VariableFormulas<'a, 'b> {
    b: &'a mut Builder<'b>,
    variables: &'a [String],
}

impl VariableFormulas<'_, '_> {
    fn value(&self, text: &str, what: &str) -> Result<f64, String> {
        let variables: Vec<&str> = self.variables.iter().map(String::as_str).collect();
        let readings = RefCell::new(Vec::new());
        let names = Names {
            attributes: &[],
            entities: &[],
            variables: &variables,
            tables: &[],
            objects: &[],
            readings: &readings,
            first_day: None,
        };
        let here = format!(
            "this is {what}, written out or worked out from the model's variables when it loads, like `\"lanes * 2\"`"
        );
        let (expr, kind) = formula::parse(text, &names).map_err(|message| {
            // A name that means nothing here: no part's attributes, no objects.
            let unknown = text
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .find(|w| message.starts_with(&format!("`{w}` in ")));
            match unknown {
                Some(w) if variables.is_empty() => {
                    format!("`{w}` isn't a variable of the model, which has none: {here}")
                }
                Some(w) => format!(
                    "`{w}` isn't a variable of the model (it has: {}): {here}",
                    variables.join(", ")
                ),
                // `mill.capacity`, `woods.saw`: what formulas elsewhere read.
                None if text.contains(|c: char| c.is_alphabetic() || c == '_')
                    && message.contains(" is called `") =>
                {
                    format!("`{text}` reads an object or a table, which change as the model runs or by part: {here}")
                }
                None => format!("{message}: {here}"),
            }
        })?;
        if kind != FormulaKind::Number {
            return Err(format!(
                "`{text}` is {}, and this is {what}",
                kind.describe()
            ));
        }
        let mut values = Vec::new();
        for (i, name) in variables.iter().enumerate() {
            values.push(match self.b.constants.get(*name) {
                Some(Ok(v)) => *v,
                Some(Err(object)) if expr.any(&mut |x| *x == Expr::Variable(i)) => {
                    return Err(format!(
                        "`{name}` is changed by the `sets` of `{object}`, so a number of the model can't read it: these are fixed when the model loads, from the variables' starting values"
                    ));
                }
                _ => f64::NAN,
            });
        }
        let value = expr
            .constant(&values)
            .ok_or_else(|| format!("`{text}` changes as the model runs, and {here}"))?;
        if !value.is_finite() {
            return Err(format!(
                "`{text}` isn't a number with the variables' starting values"
            ));
        }
        Ok(value)
    }

    fn report<T>(&mut self, at: Location, result: Result<T, String>) -> Option<T> {
        result
            .map_err(|message| {
                self.b.diagnostics.push(Diagnostic {
                    position: Position::from_location(&at),
                    message,
                })
            })
            .ok()
    }
}

impl raw::Formulas for VariableFormulas<'_, '_> {
    fn whole(&mut self, at: Location, text: &str, what: &str) -> Option<u32> {
        let result = self.value(text, what).and_then(|v| {
            let n = v.round();
            if (v - n).abs() > 1e-9 || !(0.0..=f64::from(u32::MAX)).contains(&n) {
                return Err(format!(
                    "`{text}` is {} with the variables' starting values, and this takes a whole number, zero or more",
                    (v * 1e6).round() / 1e6
                ));
            }
            Ok(n as u32)
        });
        self.report(at, result)
    }

    fn plain(&mut self, at: Location, text: &str, what: &str) -> Option<f64> {
        let result = self.value(text, what);
        self.report(at, result)
    }
}

/// A table's columns, for messages (the keys' of a written one has no name).
fn shown(header: &[String]) -> String {
    let names: Vec<&str> = header
        .iter()
        .map(String::as_str)
        .filter(|h| !h.is_empty())
        .collect();
    names.join(", ")
}

/// A table with no file: the columns its rows name, in the order they first
/// come, still without the rows, which [`Builder::table_cells`] adds.
fn written_table(
    rows: &Spanned<raw::OrderedMap<raw::OrderedMap<Spanned<raw::Plain>>>>,
) -> TableText {
    // The keys' column has no name of its own.
    let mut header = vec![String::new()];
    for (_, cells) in &rows.value.0 {
        for (column, _) in &cells.0 {
            if !header.contains(&column.value) {
                header.push(column.value.clone());
            }
        }
    }
    TableText {
        header,
        rows: Vec::new(),
        comma: true,
    }
}

/// Periods of the day as (start, end, value, where it's written), in
/// seconds from midnight.
type DayPeriods<'a> = Vec<(f64, f64, f64, &'a Spanned<String>)>;
/// Arrival rates by period (start, end, parts per second), and whether they repeat weekly.
type RateProfile = (Vec<(f64, f64, f64)>, bool);

pub(crate) fn build(mut raw: RawModel, data: &dyn DataFiles) -> Result<Model, Vec<Diagnostic>> {
    let mut b = Builder {
        defaults: DefaultUnits::default(),
        diagnostics: Vec::new(),
        data,
        named: HashMap::new(),
        tables: Vec::new(),
        constants: HashMap::new(),
    };

    if raw.format.value != FORMAT {
        b.error(
            &raw.format,
            format!(
                "unsupported format `{}` (this version reads `{FORMAT}`)",
                raw.format.value
            ),
        );
    }
    b.check_name(&raw.name);
    if let Some(units) = &raw.units {
        b.defaults.time = b.default_unit(&units.time, Dimension::Time);
        b.defaults.length = b.default_unit(&units.length, Dimension::Length);
    }

    // Variables a distribution may read (#314): their starting values, or
    // where `sets` changes them (a distribution's numbers are fixed when the
    // model loads, so it can't follow a variable that changes).
    for (name, value) in &raw.variables.0 {
        if let Scalar::Number(n) = value.value {
            b.constants.insert(name.value.clone(), Ok(n));
        }
    }
    let setters = raw
        .sources
        .0
        .iter()
        .map(|(n, s)| (n, &s.sets))
        .chain(raw.servers.0.iter().map(|(n, s)| (n, &s.sets)))
        .chain(raw.sinks.0.iter().map(|(n, s)| (n, &s.sets)));
    for (object, sets) in setters {
        for (key, _) in &sets.0 {
            if let Some(v) = b.constants.get_mut(&key.value)
                && v.is_ok()
            {
                *v = Err(object.value.clone());
            }
        }
    }

    // Then the numbers written as formulas over them.
    let variables: Vec<String> = (raw.variables.0.iter().map(|(n, _)| n.value.clone())).collect();
    raw.numbers(&mut VariableFormulas {
        b: &mut b,
        variables: &variables,
    });

    // The run's first date (#316), before any formula reads it.
    let first_day = raw
        .experiment
        .starts_on
        .as_ref()
        .and_then(|d| b.first_day(d));

    // What one part of each type holds, for results per unit (#318).
    let units: Vec<u32> = raw
        .entities
        .0
        .iter()
        .map(|(name, e)| match &e.units {
            None => 1,
            Some(u) if u.value.n >= 1 => u.value.n,
            Some(u) => {
                b.error(
                    u,
                    format!(
                        "part type `{}`: `units` is how many units one part holds, 1 or more",
                        name.value
                    ),
                );
                1
            }
        })
        .collect();

    // Named distributions, before anything uses them. Each is read where it's
    // defined, so a mistake in one is reported once, at its own line.
    for (name, value) in &raw.distributions.0 {
        b.check_name(name);
        let d = b.distribution_at(
            value,
            &value.value,
            &format!("distribution `{}`: ", name.value),
        );
        b.named.insert(name.value.clone(), d);
    }

    // Names. Entity types have their own namespace; sources, servers,
    // conveyors, queues and sinks share one, since connections refer to them
    // by name.
    let mut entity_index = HashMap::new();
    for (i, (name, _)) in raw.entities.0.iter().enumerate() {
        b.check_name(name);
        entity_index.insert(name.value.as_str(), i);
    }
    let entity_names: Vec<&str> = raw
        .entities
        .0
        .iter()
        .map(|(n, _)| n.value.as_str())
        .collect();
    let types = Types {
        index: &entity_index,
        names: &entity_names,
    };

    // Attributes have their own namespace: only formulas and `sets` name them.
    let mut attributes = Vec::new();
    let mut attribute_kinds: Vec<(&str, FormulaKind)> = Vec::new();
    for (i, (name, a)) in raw.attributes.0.iter().enumerate() {
        b.check_name(name);
        if let Some(message) = formula::reserved(&name.value) {
            b.error(name, message);
        }
        if i == MAX_ATTRIBUTES {
            b.error(
                name,
                format!("a model can have at most {MAX_ATTRIBUTES} attributes"),
            );
        }
        let default = match &a.default.value {
            Scalar::Number(n) if n.is_finite() => Some((*n, FormulaKind::Number)),
            Scalar::Text(t) => parse_quantity(t, Dimension::Time, &DefaultUnits::default())
                .map(|v| (v, FormulaKind::Time))
                .ok()
                .or_else(|| {
                    t.trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .map(|v| (v, FormulaKind::Number))
                }),
            Scalar::Number(_) => None,
        };
        match default {
            Some((value, kind)) => {
                attributes.push(Attribute {
                    name: name.value.clone(),
                    time: kind == FormulaKind::Time,
                    default: value,
                });
                attribute_kinds.push((&name.value, kind));
            }
            None => b.error(
                &a.default,
                format!(
                    "the default of `{}` is a plain number (`0`) or a time (`0 s`)",
                    name.value
                ),
            ),
        }
    }
    // Variables share the formulas' namespace with attributes.
    let mut variables = Vec::new();
    let mut variable_names: Vec<&str> = Vec::new();
    for (name, v) in &raw.variables.0 {
        b.check_name(name);
        if let Some(message) = formula::reserved(&name.value) {
            b.error(name, message.replace("an attribute's", "a variable's"));
        }
        if attribute_kinds.iter().any(|(n, _)| *n == name.value) {
            b.error(
                name,
                format!(
                    "`{}` is already an attribute; a variable needs a name of its own",
                    name.value
                ),
            );
        }
        let initial = match &v.value {
            Scalar::Number(n) => Some(*n),
            Scalar::Text(t) => t.trim().parse::<f64>().ok(),
        };
        match initial {
            Some(n) if n.is_finite() => {
                variables.push(Variable {
                    name: name.value.clone(),
                    initial: n,
                });
                variable_names.push(&name.value);
            }
            _ => b.error(
                v,
                format!(
                    "the starting value of `{}` is a plain number, like `0`",
                    name.value
                ),
            ),
        }
    }
    let tables = b.tables(&raw, &entity_names, &attribute_kinds, &variable_names);
    b.tables = tables.clone();
    // Signals: named by the objects that send them, in the order first sent.
    let mut signal_names: Vec<String> = Vec::new();
    let mut signal_sent_at: Vec<&Spanned<raw::RawNames>> = Vec::new();
    for sent in raw
        .sources
        .0
        .iter()
        .filter_map(|(_, s)| s.signals.as_ref())
        .chain(raw.servers.0.iter().filter_map(|(_, s)| s.signals.as_ref()))
        .chain(raw.sinks.0.iter().filter_map(|(_, s)| s.signals.as_ref()))
    {
        for signal in &sent.value.0 {
            if !signal_names.contains(signal) {
                signal_names.push(signal.clone());
                signal_sent_at.push(sent);
            }
        }
    }
    let mut awaited = vec![false; signal_names.len()];

    // Schedules have their own namespace: only `schedule:` fields name them.
    let mut schedules = Vec::new();
    for (name, s) in &raw.schedules.0 {
        b.check_name(name);
        if let Some(periods) = b.schedule(name, s) {
            schedules.push(Schedule {
                name: name.value.clone(),
                periods,
                finish_work: s.finish_work,
            });
        }
    }
    let schedule_names: Vec<&str> = raw
        .schedules
        .0
        .iter()
        .map(|(n, _)| n.value.as_str())
        .collect();
    let mut objects: HashMap<&str, Object> = HashMap::new();
    let all_names = [
        (
            raw.sources.0.iter().map(|(n, _)| n).collect::<Vec<_>>(),
            Kind::Source,
        ),
        (raw.servers.0.iter().map(|(n, _)| n).collect(), Kind::Server),
        (
            raw.conveyors.0.iter().map(|(n, _)| n).collect(),
            Kind::Conveyor,
        ),
        (raw.queues.0.iter().map(|(n, _)| n).collect(), Kind::Queue),
        (
            raw.transports.0.iter().map(|(n, _)| n).collect(),
            Kind::Transport,
        ),
        (raw.vehicles.0.iter().map(|(n, _)| n).collect(), Kind::Fleet),
        (raw.sinks.0.iter().map(|(n, _)| n).collect(), Kind::Sink),
        (
            raw.resources.0.iter().map(|(n, _)| n).collect(),
            Kind::Resource,
        ),
    ];
    for (names, kind) in &all_names {
        for (i, name) in names.iter().enumerate() {
            b.check_name(name);
            match objects.get(name.value.as_str()) {
                Some(existing) => b.error(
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

    // The objects whose state formulas read (`queue.parts`, `server.busy`).
    let mut readable: Vec<(&str, formula::Object)> = objects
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
    let readings = std::cell::RefCell::new(Vec::new());
    let names = Names {
        attributes: &attribute_kinds,
        entities: &entity_names,
        variables: &variable_names,
        tables: &tables,
        objects: &readable,
        readings: &readings,
        first_day,
    };

    // Conveyors first, so sources and servers can find their connections.
    let mut source_outputs: Vec<Vec<usize>> = vec![Vec::new(); raw.sources.0.len()];
    let mut server_inputs: Vec<Vec<usize>> = vec![Vec::new(); raw.servers.0.len()];
    let mut server_outputs: Vec<Vec<usize>> = vec![Vec::new(); raw.servers.0.len()];
    let mut sink_inputs: Vec<Vec<usize>> = vec![Vec::new(); raw.sinks.0.len()];
    let conveyor_names: Vec<&str> = raw
        .conveyors
        .0
        .iter()
        .map(|(n, _)| n.value.as_str())
        .chain(raw.queues.0.iter().map(|(n, _)| n.value.as_str()))
        .chain(raw.transports.0.iter().map(|(n, _)| n.value.as_str()))
        .collect();
    let mut conveyors = Vec::new();
    // A conveyor pointing at a misspelled name would also leave its intended
    // target "unconnected"; skip those follow-on errors and report only the cause.
    let mut endpoints_ok = true;
    for (i, (name, c)) in raw.conveyors.0.iter().enumerate() {
        let from = b.endpoint(&objects, "conveyor", name, &c.from, End::From);
        let to = b.endpoint(&objects, "conveyor", name, &c.to, End::To);
        endpoints_ok &= from.is_some() && to.is_some();
        match from {
            Some(Node::Source(s)) => source_outputs[s].push(i),
            Some(Node::Server(s)) => server_outputs[s].push(i),
            _ => {}
        }
        match to {
            Some(Node::Server(s)) => server_inputs[s].push(i),
            Some(Node::Sink(s)) => sink_inputs[s].push(i),
            _ => {}
        }
        // A belt (length, speed, spacing), or a path with only a travel
        // time: one meter at a meter per travel time, no spacing, no limit.
        let belt = [
            ("length", &c.length),
            ("speed", &c.speed),
            ("spacing", &c.spacing),
        ];
        let (length, speed, spacing) = match &c.travel_time {
            Some(t) => {
                if let Some((key, at)) = belt.iter().find_map(|(k, v)| v.as_ref().map(|v| (k, v))) {
                    b.error(
                        at,
                        format!(
                            "conveyor `{}` has a `travel_time`, so it has no `{key}`: parts take that time, with no limit on how many are on it",
                            name.value
                        ),
                    );
                }
                if matches!(c.kind, raw::ConveyorKind::NonAccumulating) {
                    b.error(
                        name,
                        format!(
                            "conveyor `{}` has a `travel_time`, so it can't be `non_accumulating`: parts on it never stop one another",
                            name.value
                        ),
                    );
                }
                let time = b.positive_quantity(t, Dimension::Time, "travel_time");
                (time.map(|_| 1.0), time.map(|t| 1.0 / t), Some(0.0))
            }
            None => {
                let missing: Vec<&str> = belt
                    .iter()
                    .filter(|(_, v)| v.is_none())
                    .map(|(k, _)| *k)
                    .collect();
                if !missing.is_empty() {
                    b.error(
                        name,
                        format!(
                            "conveyor `{}` needs `length`, `speed` and `spacing` (missing: {}), or only a `travel_time`",
                            name.value,
                            missing.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
                        ),
                    );
                    (None, None, None)
                } else {
                    (
                        b.positive_quantity(
                            c.length.as_ref().expect("checked"),
                            Dimension::Length,
                            "length",
                        ),
                        b.positive_quantity(
                            c.speed.as_ref().expect("checked"),
                            Dimension::Speed,
                            "speed",
                        ),
                        b.positive_quantity(
                            c.spacing.as_ref().expect("checked"),
                            Dimension::Length,
                            "spacing",
                        ),
                    )
                }
            }
        };
        let capacity = match (length, spacing) {
            (Some(_), Some(0.0)) => Some(u32::MAX),
            (Some(length), Some(spacing)) => {
                // Tolerance so that e.g. 0.3 m / 0.1 m counts as 3, not 2.
                let fit = (length / spacing + 1e-9).floor();
                if fit < 1.0 {
                    b.error(
                        c.spacing.as_ref().expect("a belt"),
                        format!(
                            "conveyor `{}` is shorter than one spacing, so it can't hold any parts",
                            name.value
                        ),
                    );
                    None
                } else {
                    Some(fit.min(u32::MAX as f64) as u32)
                }
            }
            _ => None,
        };
        if let (Some(from), Some(to), Some(length), Some(speed), Some(spacing), Some(capacity)) =
            (from, to, length, speed, spacing, capacity)
        {
            conveyors.push(Conveyor {
                name: name.value.clone(),
                kind: ConnectionKind::Conveyor,
                from,
                to,
                length,
                speed,
                spacing,
                accumulating: matches!(c.kind, raw::ConveyorKind::Accumulating),
                capacity,
                target_wait: None,
                starts_with: None,
                order: QueueOrder::FirstIn,
                patience: None,
                on_give_up: None,
                hold: None,
                preempts: None,
            });
        }
    }

    // Queues matched with others (`hold: { match: [...] }`): each queue's group.
    let (matches, matched) = b.match_groups(&raw, &names);

    // Queues come after the conveyors in `Spec::conveyors`.
    for (j, (name, q)) in raw.queues.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + j;
        let from = b.endpoint(&objects, "queue", name, &q.from, End::From);
        let to = b.endpoint(&objects, "queue", name, &q.to, End::To);
        endpoints_ok &= from.is_some() && to.is_some();
        match from {
            Some(Node::Source(s)) => source_outputs[s].push(i),
            Some(Node::Server(s)) => server_outputs[s].push(i),
            _ => {}
        }
        match to {
            Some(Node::Server(s)) => server_inputs[s].push(i),
            Some(Node::Sink(s)) => sink_inputs[s].push(i),
            _ => {}
        }
        let capacity = match &q.capacity {
            Some(c) if c.value.n == 0 => {
                b.error(
                    c,
                    format!(
                        "queue `{}` needs room for at least one part; leave `capacity` out for no limit",
                        name.value
                    ),
                );
                None
            }
            Some(c) => Some(Some(c.value.n)),
            None => Some(None),
        };
        let target_wait = match &q.target_wait {
            None => Some(None),
            // Zero counts the parts that didn't wait at all.
            Some(t) => b
                .zero_or_more_quantity(t, Dimension::Time, "target_wait")
                .map(Some),
        };
        let order = match &q.order {
            None => Some(QueueOrder::FirstIn),
            Some(order) => b.queue_order(order, &names),
        };
        let patience = match &q.patience {
            None => Some(None),
            Some(p) => b
                .per_type_timing(
                    p,
                    &types,
                    &format!("queue `{}` has a patience for", name.value),
                    &names,
                )
                .map(Some),
        };
        // Where a part that gives up goes: another connection from the same object.
        let on_give_up = match &q.on_give_up {
            None => Some(None),
            Some(g) if q.patience.is_none() => {
                b.error(g, format!("`on_give_up` goes with `patience`: queue `{}` has none, so no part gives up", name.value));
                None
            }
            Some(g) => {
                let from_of = |n: &str| {
                    raw.conveyors
                        .0
                        .iter()
                        .find(|(c, _)| c.value == n)
                        .map(|(_, c)| c.from.value.as_str())
                        .or_else(|| {
                            raw.queues
                                .0
                                .iter()
                                .find(|(c, _)| c.value == n)
                                .map(|(_, c)| c.from.value.as_str())
                        })
                        .or_else(|| {
                            raw.transports
                                .0
                                .iter()
                                .find(|(c, _)| c.value == n)
                                .map(|(_, c)| c.from.value.as_str())
                        })
                };
                let siblings: Vec<String> = conveyor_names
                    .iter()
                    .filter(|&&n| n != name.value && from_of(n) == Some(q.from.value.as_str()))
                    .map(|n| format!("`{n}`"))
                    .collect();
                match conveyor_names.iter().position(|&n| n == g.value) {
                    Some(_) if g.value == name.value => {
                        b.error(g, "`on_give_up` names another connection: a part that gives up leaves this one".to_string());
                        None
                    }
                    Some(i) if from_of(&g.value) == Some(q.from.value.as_str()) => Some(Some(i)),
                    _ => {
                        b.error(
                            g,
                            format!(
                                "`on_give_up` names another connection from `{}`, where the part goes back to choose: {}",
                                q.from.value,
                                if siblings.is_empty() { "it has none".to_string() } else { siblings.join(", ") }
                            ),
                        );
                        None
                    }
                }
            }
        };
        let hold = match (&q.hold, matched.get(name.value.as_str())) {
            (_, Some(&m)) => Some(Some(Hold::Match(m))),
            (None, None) => Some(None),
            // A match with errors: they were reported with the match.
            (Some(h), None) if h.value.matches.is_some() => None,
            (Some(h), None) => b.hold(name, h, &signal_names, &names).map(|hold| {
                if let Hold::Signal { signal, .. } = hold {
                    awaited[signal] = true;
                }
                Some(hold)
            }),
        };
        // Preemption: by an order that ranks parts, into a server taking one part at a time.
        let preempts = if !q.preempts.as_ref().is_some_and(|p| p.value) {
            if let Some(o) = &q.on_preempt {
                b.error(
                    o,
                    format!(
                        "queue `{}` has `on_preempt` but doesn't preempt (`preempts: true`)",
                        name.value
                    ),
                );
            }
            Some(None)
        } else {
            let ranks = matches!(
                order,
                Some(
                    QueueOrder::Lowest(_)
                        | QueueOrder::Highest(_)
                        | QueueOrder::LowestOf(_)
                        | QueueOrder::HighestOf(_)
                        | QueueOrder::ByType(_)
                )
            );
            let server = raw
                .servers
                .0
                .iter()
                .find(|(n, _)| n.value == q.to.value)
                .map(|(_, s)| s);
            let in_line = raw
                .lines
                .0
                .iter()
                .any(|(_, l)| l.stations.value.contains(&q.to.value));
            let problem = if !ranks && order.is_some() {
                Some("ranks parts: give it an `order` by an attribute or by type")
            } else if server.is_none() {
                Some("takes a server from a part: it has to feed a server")
            } else if server.is_some_and(|s| s.batch.is_some() || s.assembles.is_some()) || in_line
            {
                Some(
                    "takes a slot from a part, and its server collects batches or kits or moves with a line",
                )
            } else {
                None
            };
            match problem {
                Some(p) => {
                    b.error(
                        q.preempts.as_ref().expect("it preempts"),
                        format!("queue `{}` preempts by its order, which {p}", name.value),
                    );
                    None
                }
                None => match q.on_preempt.as_ref() {
                    Some(o) if matches!(o.value, raw::OnFailure::Scrap) => {
                        b.error(
                            o,
                            "`on_preempt` is `resume` or `restart`: a part taken out for a more urgent one goes back in line".to_string(),
                        );
                        None
                    }
                    o => Some(Some(match o.map(|o| o.value) {
                        Some(raw::OnFailure::Restart) => OnFailure::Restart,
                        _ => OnFailure::Resume,
                    })),
                },
            }
        };
        if let (
            Some(from),
            Some(to),
            Some(capacity),
            Some(target_wait),
            Some(order),
            Some(patience),
            Some(on_give_up),
            Some(hold),
            Some(preempts),
        ) = (
            from,
            to,
            capacity,
            target_wait,
            order,
            patience,
            on_give_up,
            hold,
            preempts,
        ) {
            conveyors.push(Conveyor {
                order,
                patience,
                on_give_up,
                hold,
                preempts,
                ..Conveyor::queue(name.value.clone(), from, to, capacity, target_wait)
            });
        }
    }

    // Vehicles: where they start, how fast, how long to load and unload.
    let mut vehicles = Vec::new();
    for (name, f) in &raw.vehicles.0 {
        if f.count.value.n == 0 {
            b.error(
                &f.count,
                format!("vehicles `{}` need a count of at least 1", name.value),
            );
        }
        let speed = b.positive_quantity(&f.speed, Dimension::Speed, "speed");
        let empty_speed = match &f.empty_speed {
            None => speed,
            Some(s) => b.positive_quantity(s, Dimension::Speed, "empty_speed"),
        };
        let zero = Spanned {
            value: Scalar::Text("0 s".into()),
            referenced: name.referenced,
            defined: name.defined,
        };
        let load_time = b.distribution(f.load_time.as_ref().unwrap_or(&zero));
        let unload_time = b.distribution(f.unload_time.as_ref().unwrap_or(&zero));
        let carries = match &f.carries {
            None => Some(1),
            Some(n) if (1..=1000).contains(&n.value.n) => Some(n.value.n),
            Some(n) => {
                b.error(
                    n,
                    format!(
                        "vehicles `{}` carry from 1 to 1000 parts a trip, not {}",
                        name.value, n.value
                    ),
                );
                None
            }
        };
        let waits = match &f.waits {
            None => Some(SimTime::ZERO),
            Some(w) => b.quantity(w, Dimension::Time).and_then(|t| {
                if t < 0.0 {
                    b.error(w, "`waits` can't be negative".to_string());
                    None
                } else {
                    b.fixed_time(w, t, "`waits`")
                }
            }),
        };
        // With one part a trip, a vehicle is full at once and `waits` never
        // applies: allowed, so a decision on `carries` can go down to 1.
        let schedule = b.schedule_ref(name, &f.schedule, &schedule_names);
        let fleet_failures = b.failures(&format!("vehicles `{}`", name.value), &f.failures, None);
        let mut park_at = Some(Vec::new());
        for place in f.park_at.iter().flat_map(|p| &p.value) {
            match objects.get(place.value.as_str()) {
                Some(Object {
                    kind: Kind::Source,
                    index,
                }) => park_at.as_mut().map(|v| v.push(Node::Source(*index))),
                Some(Object {
                    kind: Kind::Server,
                    index,
                }) => park_at.as_mut().map(|v| v.push(Node::Server(*index))),
                Some(Object {
                    kind: Kind::Sink,
                    index,
                }) => park_at.as_mut().map(|v| v.push(Node::Sink(*index))),
                _ => {
                    b.error(
                        place,
                        format!(
                            "`park_at` lists sources, servers or sinks, and `{}` isn't one",
                            place.value
                        ),
                    );
                    park_at = None;
                    None
                }
            };
        }
        if let Some(p) = &f.park_at
            && p.value.is_empty()
        {
            b.error(p, "`park_at` lists at least one place; leave it out and vehicles wait where they unloaded".to_string());
            park_at = None;
        }
        let home = match objects.get(f.home.value.as_str()) {
            Some(Object {
                kind: Kind::Source,
                index,
            }) => Some(Node::Source(*index)),
            Some(Object {
                kind: Kind::Server,
                index,
            }) => Some(Node::Server(*index)),
            Some(Object {
                kind: Kind::Sink,
                index,
            }) => Some(Node::Sink(*index)),
            _ => {
                b.error(
                    &f.home,
                    format!(
                        "`home` is a source, server or sink, and `{}` isn't one",
                        f.home.value
                    ),
                );
                None
            }
        };
        if let (
            Some(speed),
            Some(empty_speed),
            Some(park_at),
            Some(load_time),
            Some(unload_time),
            Some(home),
            Some(carries),
            Some(waits),
            Some(schedule),
            Some(failures),
        ) = (
            speed,
            empty_speed,
            park_at,
            load_time,
            unload_time,
            home,
            carries,
            waits,
            schedule,
            fleet_failures,
        ) {
            let count = f.count.value.max(1);
            let breaks = f
                .breaks
                .as_ref()
                .and_then(|br| b.breaks("vehicles", name, count, br));
            vehicles.push(Fleet {
                name: name.value.clone(),
                count,
                speed,
                empty_speed,
                park_at,
                load_time,
                unload_time,
                home,
                carries,
                waits,
                schedule,
                failures,
                breaks,
            });
        }
    }

    // Transports come after the queues in `Spec::conveyors`.
    for (k, (name, t)) in raw.transports.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + raw.queues.0.len() + k;
        let from = b.endpoint(&objects, "transport", name, &t.from, End::From);
        let to = b.endpoint(&objects, "transport", name, &t.to, End::To);
        endpoints_ok &= from.is_some() && to.is_some();
        match from {
            Some(Node::Source(s)) => source_outputs[s].push(i),
            Some(Node::Server(s)) => server_outputs[s].push(i),
            _ => {}
        }
        match to {
            Some(Node::Server(s)) => server_inputs[s].push(i),
            Some(Node::Sink(s)) => sink_inputs[s].push(i),
            _ => {}
        }
        let fleets = b.fleets(&t.by, &raw);
        let distance = b.positive_quantity(&t.distance, Dimension::Length, "distance");
        let target_wait = match &t.target_wait {
            None => Some(None),
            // Zero counts the parts that didn't wait at all.
            Some(w) => b
                .zero_or_more_quantity(w, Dimension::Time, "target_wait")
                .map(Some),
        };
        let capacity = match &t.capacity {
            Some(c) if c.value.n == 0 => {
                b.error(c, format!("transport `{}` needs room for at least one part; leave `capacity` out for no limit", name.value));
                None
            }
            Some(c) => Some(Some(c.value.n)),
            None => Some(None),
        };
        if let (
            Some(from),
            Some(to),
            Some(fleets),
            Some(distance),
            Some(capacity),
            Some(target_wait),
        ) = (from, to, fleets, distance, capacity, target_wait)
        {
            conveyors.push(Conveyor {
                target_wait,
                ..Conveyor::transport(name.value.clone(), from, to, capacity, fleets, distance)
            });
        }
    }

    let mut sources = Vec::new();
    for (i, (name, s)) in raw.sources.0.iter().enumerate() {
        let creates = b.creates(name, &s.creates, &types);
        let mut replay = None;
        if let (Some(f), None) = (&s.day_factor, &s.arrivals_per_hour) {
            b.error(
                f,
                format!(
                    "source `{}`: `day_factor` multiplies the rates of `arrivals_per_hour`, which this source doesn't have",
                    name.value
                ),
            );
        }
        let interarrival = match (&s.interarrival, &s.arrivals_per_hour) {
            _ if s.restocks.is_some() => b.restock(name, s, &raw).map(Arrivals::Restock),
            _ if s.arrival_times.is_some() => b
                .arrival_times(name, s, &types, &attribute_kinds, creates.as_deref())
                .map(|(times, rows)| {
                    replay = rows;
                    Arrivals::Trace(times)
                }),
            (Some(gap), None) => b.distribution(gap).map(Arrivals::Interarrival),
            (None, Some(profile)) => {
                let day_factor = match &s.day_factor {
                    Some(f) => b.day_factor(name, f, &names).map(Some),
                    None => Some(None),
                };
                b.arrival_profile(name, profile).zip(day_factor).map(
                    |((periods, weekly), day_factor)| Arrivals::Profile {
                        periods,
                        weekly,
                        day_factor,
                    },
                )
            }
            (Some(gap), Some(_)) => {
                b.error(
                    gap,
                    format!(
                        "source `{}` has both `interarrival` and `arrivals_per_hour`; keep one",
                        name.value
                    ),
                );
                None
            }
            (None, None) => {
                b.error(
                    name,
                    format!(
                        "source `{}` needs `interarrival` (time between arrivals), `arrivals_per_hour` (a rate by time of day) or `restocks` (a queue it keeps stocked)",
                        name.value
                    ),
                );
                None
            }
        };
        let group = match &s.group {
            None => Some(None),
            Some(g) => b.count(g, "`group`").map(Some),
        };
        let sets = b.sets(&s.sets, &names);
        let schedule = b.schedule_ref(name, &s.schedule, &schedule_names);
        let output = endpoints_ok
            .then(|| {
                b.output_rule(
                    name,
                    "source",
                    &s.output,
                    &source_outputs[i],
                    &conveyor_names,
                    &types,
                    &names,
                )
            })
            .flatten();
        if let (
            Some(creates),
            Some(interarrival),
            Some(group),
            Some((outputs, routing)),
            Some(schedule),
            Some(sets),
        ) = (creates, interarrival, group, output, schedule, sets)
        {
            sources.push(Source {
                name: name.value.clone(),
                creates,
                arrivals: interarrival,
                group,
                when_blocked: match s.when_blocked {
                    raw::WhenBlocked::Wait => WhenBlocked::Wait,
                    raw::WhenBlocked::Drop => WhenBlocked::Drop,
                },
                outputs,
                routing,
                schedule,
                sets,
                signals: b.signals_sent(&s.signals, &signal_names),
                replay,
            });
        }
    }

    let mut resources = Vec::new();
    for (name, r) in &raw.resources.0 {
        let schedule = b.schedule_ref(name, &r.schedule, &schedule_names).flatten();
        let (capacity, mut capacity_by_time) = b
            .capacity(&format!("resource `{}`", name.value), &r.capacity)
            .unwrap_or((0, None));
        if let Some(breaks) = &r.breaks {
            if capacity_by_time.is_some() {
                b.error(
                    breaks,
                    format!(
                        "resource `{}` has a capacity by time of day, so it takes no `breaks`: they're taken from a plain number of units; leave the breaks out of the periods instead",
                        name.value
                    ),
                );
            } else if capacity > 0 {
                capacity_by_time = b.breaks("resource", name, capacity, breaks);
            }
        }
        let mut order = Vec::new();
        for server in r.order.iter().flat_map(|o| &o.value) {
            let needs_it =
                |s: &raw::RawServer| s.needs.0.iter().any(|(n, _)| n.value == name.value);
            match raw
                .servers
                .0
                .iter()
                .position(|(n, _)| n.value == server.value)
            {
                Some(i) if !needs_it(&raw.servers.0[i].1) => b.error(
                    server,
                    format!(
                        "server `{}` doesn't need `{}`, so it can't be in its `order`",
                        server.value, name.value
                    ),
                ),
                Some(i) if order.contains(&i) => {
                    b.error(server, format!("`{}` is listed twice", server.value))
                }
                Some(i) => order.push(i),
                None => b.error(
                    server,
                    format!("`order` lists servers, and `{}` isn't one", server.value),
                ),
            }
        }
        let walks = r.walks.as_ref().and_then(|w| b.walks(&raw, name, w));
        resources.push(Resource {
            name: name.value.clone(),
            capacity,
            capacity_by_time,
            schedule,
            order,
            walks,
        });
    }

    let mut servers = Vec::new();
    for (i, (name, s)) in raw.servers.0.iter().enumerate() {
        let kind = b.server_kind(name, s, &types, &names);
        let batch_wait = b.batch_wait(name, s);
        let mut capacity_by_time = None;
        let capacity = match &s.capacity {
            Some(c) => match b.capacity(&format!("server `{}`", name.value), c) {
                Some((_, Some(_))) if matches!(kind, Some(ServerKind::Batch(_))) => {
                    b.error(
                        c,
                        format!(
                            "server `{}` processes batches, so its capacity can't change with the time of day",
                            name.value
                        ),
                    );
                    None
                }
                Some((n, profile)) => {
                    if let Some(ServerKind::Batch(batch)) = kind
                        && n % batch != 0
                    {
                        b.error(
                            c,
                            format!(
                                "server `{}` processes batches of {batch}, so its capacity must be a multiple of {batch}",
                                name.value
                            ),
                        );
                    }
                    capacity_by_time = profile;
                    Some(n)
                }
                None => None,
            },
            // A batch server holds one batch by default.
            None => Some(match kind {
                Some(ServerKind::Batch(n)) => n,
                _ => 1,
            }),
        };
        if kind.as_ref().is_some_and(|k| *k != ServerKind::Single)
            && matches!(s.process_time.value, raw::RawPerType::ByType(_))
        {
            b.error(
                &s.process_time,
                format!(
                    "server `{}` processes batches or kits, so it has one process time, not one per part type",
                    name.value
                ),
            );
        }
        let process_time = b.per_type_timing(
            &s.process_time,
            &types,
            &format!("server `{}` has a process time for", name.value),
            &names,
        );
        let schedule = b.schedule_ref(name, &s.schedule, &schedule_names);
        let needs = b.resource_units(name, "needs", &s.needs, &objects, &raw);
        let takes = b.resource_units(name, "takes", &s.takes, &objects, &raw);
        let needs_ok = needs.is_some() && takes.is_some();
        let (needs, takes) = (needs.unwrap_or_default(), takes.unwrap_or_default());
        let mut gives_back = Vec::new();
        for resource in s.gives_back.iter().flat_map(|g| &g.value) {
            match objects.get(resource.value.as_str()) {
                Some(Object {
                    kind: Kind::Resource,
                    index,
                }) => gives_back.push(*index),
                _ => b.error(
                    resource,
                    format!(
                        "`gives_back` lists resources, and `{}` isn't one",
                        resource.value
                    ),
                ),
            }
        }
        let (failures, failures_ok) = match b.failures(
            &format!("server `{}`", name.value),
            &s.failures,
            Some((name, &objects, &raw)),
        ) {
            Some(f) => (f, true),
            None => (Vec::new(), false),
        };
        let splits_into = match &s.splits_into {
            None => Some(Vec::new()),
            Some(split) if !split.value.0.is_empty() => {
                // The first type at least 1, the others maybe none (#321).
                let mut out = Vec::new();
                let mut ok = true;
                for (k, (entity, count)) in split.value.0.iter().enumerate() {
                    let entity = b.part_type(entity, &entity.value, &types, "`splits_into` names");
                    let count = b.count_from(
                        &Spanned {
                            value: count.clone(),
                            referenced: split.referenced,
                            defined: split.defined,
                        },
                        "the number of parts in `splits_into`",
                        if k == 0 { 1 } else { 0 },
                    );
                    match (entity, count) {
                        (Some(e), Some(c)) if out.iter().all(|&(o, _)| o != e) => out.push((e, c)),
                        (Some(_), Some(_)) => {
                            b.error(split, "`splits_into` names a part type twice".to_string());
                            ok = false;
                        }
                        _ => ok = false,
                    }
                }
                ok.then_some(out)
            }
            Some(split) => {
                b.error(
                    split,
                    "`splits_into` names part types and how many of each, like `{ carton: 12 }`"
                        .to_string(),
                );
                None
            }
        };
        let changeover = match &s.changeover {
            None => Some(None),
            Some(c) => b.changeover(name, c, &types).map(Some),
        };
        // Pickup and drop-off (#223): queues that aren't inputs or outputs.
        let queue_index = |q: &str| {
            raw.queues
                .0
                .iter()
                .position(|(n, _)| n.value == q)
                .map(|k| (raw.conveyors.0.len() + k, &raw.queues.0[k].1))
        };
        let queue_names: Vec<&str> = raw.queues.0.iter().map(|(n, _)| n.value.as_str()).collect();
        let mut inputs_here = server_inputs[i].clone();
        let mut outputs_here = server_outputs[i].clone();
        let mut carrying_ok = true;
        let picks_up = s.picks_up.as_ref().and_then(|p| {
            let from = &p.value.from;
            let Some((index, _)) = queue_index(&from.value) else {
                b.error(
                    from,
                    format!(
                        "`picks_up` takes parts from a queue, and `{}` isn't one{}",
                        from.value,
                        crate::messages::did_you_mean(&from.value, &queue_names)
                            .map(|q| format!(": did you mean `{q}`?"))
                            .unwrap_or_default()
                    ),
                );
                carrying_ok = false;
                return None;
            };
            if !inputs_here.contains(&index) {
                b.error(
                    from,
                    format!(
                        "server `{}` picks up from queue `{}`, so the queue has to end there (`to: {}`)",
                        name.value, from.value, name.value
                    ),
                );
                carrying_ok = false;
                return None;
            }
            inputs_here.retain(|&c| c != index);
            if endpoints_ok && inputs_here.is_empty() {
                b.error(
                    name,
                    format!(
                        "server `{}` picks up from `{}`, so the parts that carry them need another way in",
                        name.value, from.value
                    ),
                );
                carrying_ok = false;
            }
            let up_to = match &p.value.up_to {
                Some(n) if n.value.n == 0 => {
                    b.error(n, "`up_to` is the most a part carries: at least 1".to_string());
                    carrying_ok = false;
                    0
                }
                Some(n) => n.value.n,
                None => u32::MAX,
            };
            Some(PickUp { from: index, up_to })
        });
        let drops_off = s.drops_off.as_ref().and_then(|d| {
            let Some((index, queue)) = queue_index(&d.value) else {
                b.error(
                    d,
                    format!(
                        "`drops_off` names a queue, and `{}` isn't one{}",
                        d.value,
                        crate::messages::did_you_mean(&d.value, &queue_names)
                            .map(|q| format!(": did you mean `{q}`?"))
                            .unwrap_or_default()
                    ),
                );
                carrying_ok = false;
                return None;
            };
            if !outputs_here.contains(&index) {
                b.error(
                    d,
                    format!(
                        "server `{}` drops parts off on queue `{}`, so the queue has to start there (`from: {}`)",
                        name.value, d.value, name.value
                    ),
                );
                carrying_ok = false;
                return None;
            }
            if queue.capacity.is_some() {
                b.error(
                    d,
                    format!(
                        "queue `{}` takes what server `{}` drops off, all at once, so it can't have a `capacity`",
                        d.value, name.value
                    ),
                );
                carrying_ok = false;
            }
            outputs_here.retain(|&c| c != index);
            if endpoints_ok && outputs_here.is_empty() {
                b.error(
                    name,
                    format!(
                        "server `{}` drops parts off on `{}`, so the parts that carried them need another way out",
                        name.value, d.value
                    ),
                );
                carrying_ok = false;
            }
            Some(index)
        });
        // A group kit takes its group's parts whatever their order (#321).
        let group_kit = matches!(
            s.assembles.as_ref().map(|a| &a.value),
            Some(raw::RawAssembles::Word(_))
        );
        let input = endpoints_ok
            .then(|| {
                if group_kit && s.input.is_none() && inputs_here.len() > 1 {
                    Some((inputs_here.clone(), InputRule::FirstCome))
                } else {
                    b.input_rule(name, &s.input, &inputs_here, &conveyor_names, &names)
                }
            })
            .flatten();
        let sets = b.sets(&s.sets, &names);
        let output = endpoints_ok
            .then(|| {
                b.output_rule(
                    name,
                    "server",
                    &s.output,
                    &outputs_here,
                    &conveyor_names,
                    &types,
                    &names,
                )
            })
            .flatten();
        if let (
            Some(capacity),
            Some(process_time),
            true,
            true,
            Some((inputs, input_rule)),
            Some((outputs, routing)),
            Some(schedule),
            Some(kind),
            Some(splits_into),
            Some(changeover),
            Some(sets),
            Some(batch_wait),
            true,
        ) = (
            capacity,
            process_time,
            failures_ok,
            needs_ok,
            input,
            output,
            schedule,
            kind,
            splits_into,
            changeover,
            sets,
            batch_wait,
            carrying_ok,
        ) {
            servers.push(Server {
                name: name.value.clone(),
                capacity,
                capacity_by_time,
                splits_into,
                changeover,
                process_time,
                needs,
                takes,
                gives_back,
                value_added: s.value_added,
                schedule,
                kind,
                batch_wait,
                failures,
                inputs,
                input_rule,
                outputs,
                routing,
                sets,
                signals: b.signals_sent(&s.signals, &signal_names),
                picks_up,
                drops_off,
            });
        }
    }

    let mut sinks = Vec::new();
    for (i, (name, _)) in raw.sinks.0.iter().enumerate() {
        if endpoints_ok && sink_inputs[i].is_empty() {
            b.error(
                name,
                format!("sink `{}` has no incoming conveyor or queue", name.value),
            );
        }
        let sink = &raw.sinks.0[i].1;
        let sets = b.sets_only_variables(name, &sink.sets, &names);
        sinks.push(Sink {
            name: name.value.clone(),
            sets: sets.unwrap_or_default(),
            signals: b.signals_sent(&sink.signals, &signal_names),
        });
    }
    for (signal, sent) in signal_names.iter().zip(&signal_sent_at) {
        if !awaited[signal_names
            .iter()
            .position(|n| n == signal)
            .expect("listed")]
        {
            b.error(
                *sent,
                format!(
                    "no queue holds for the signal `{signal}`: give a queue `hold: {{ signal: {signal} }}`, or remove it"
                ),
            );
        }
    }
    let measures = b.measures(&raw, &objects, &types, &names);
    if raw.sources.0.is_empty() {
        b.diagnostics.push(Diagnostic {
            position: None,
            message: "the model has no sources".to_string(),
        });
    }

    let experiment = b.experiment(&raw.experiment);
    let (expectations, problems) = expectations(&raw, &b.defaults);
    b.diagnostics.extend(problems);
    let (observations, problems) = observations(&raw, &b.defaults);
    b.diagnostics.extend(problems);
    // Paced lines: their own namespace (only `lines` names them).
    let mut lines = Vec::new();
    let mut in_a_line: Vec<Option<&str>> = vec![None; raw.servers.0.len()];
    for (name, l) in &raw.lines.0 {
        b.check_name(name);
        let takt = b
            .positive_quantity(&l.takt, Dimension::Time, "takt")
            .and_then(|t| b.fixed_time(&l.takt, t, "`takt`"));
        let mut stations = Vec::new();
        let mut ok = true;
        for station in &l.stations.value {
            let Some(i) = raw.servers.0.iter().position(|(n, _)| n.value == *station) else {
                b.error(
                    &l.stations,
                    format!("line `{}`: `{station}` isn't a server", name.value),
                );
                ok = false;
                continue;
            };
            if raw.servers.0[i]
                .1
                .capacity
                .as_ref()
                .is_some_and(|c| !matches!(c.value, raw::RawCapacity::Fixed(1)))
                || raw.servers.0[i].1.batch.is_some()
            {
                b.error(&l.stations, format!("line `{}`: station `{station}` must hold one part at a time (capacity 1, no batches)", name.value));
                ok = false;
            }
            if let Some(other) = in_a_line[i] {
                b.error(
                    &l.stations,
                    format!("`{station}` is already a station of line `{other}`"),
                );
                ok = false;
            }
            in_a_line[i] = Some(name.value.as_str());
            stations.push(i);
        }
        if l.stations.value.len() < 2 {
            b.error(
                &l.stations,
                format!("line `{}` needs at least two stations", name.value),
            );
            ok = false;
        }
        if let (true, Some(takt)) = (ok, takt) {
            lines.push(PacedLine {
                name: name.value.clone(),
                stations,
                takt,
            });
        }
    }
    let words = match &raw.parts {
        None => Words::default(),
        Some(w) => {
            for word in [&w.one, &w.many] {
                let text = word.value.trim();
                if text.is_empty() || text.len() > 40 || text.contains(['\n', '{', '}']) {
                    b.error(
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
    };
    let throughput_per = match &raw.outputs.throughput_per {
        None => ThroughputPer::Hour,
        Some(per) => match per.value.as_str() {
            "hour" => ThroughputPer::Hour,
            "day" => ThroughputPer::Day,
            "week" => ThroughputPer::Week,
            name => match schedule_names.iter().position(|s| *s == name) {
                Some(i) => ThroughputPer::WorkingHour(i),
                None => {
                    b.error(
                        per,
                        format!(
                            "`throughput_per` is `hour`, `day`, `week` or a schedule's name (for per working hour), not `{name}`"
                        ),
                    );
                    ThroughputPer::Hour
                }
            },
        },
    };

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
        entities: raw
            .entities
            .0
            .iter()
            .map(|(n, _)| n.value.clone())
            .collect(),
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
        signals: signal_names,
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

/// Rates of arrivals the clock can follow (#376): each day's `day_factor` is
/// a number, and arrivals aren't closer together than the clock's step.
fn check_rates(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    /// Per second: one per microsecond.
    const FASTEST: f64 = 1e6;
    let mut diagnostics = Vec::new();
    for (source, (name, r)) in spec.sources.iter().zip(&raw.sources.0) {
        let (Arrivals::Profile { periods, .. }, Some(rates)) =
            (&source.arrivals, &r.arrivals_per_hour)
        else {
            continue;
        };
        let name = &name.value;
        let mut error = |at: &serde_saphyr::Location, message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(at),
                message,
            });
        };
        const TOO_FAST: &str =
            "more than one arrival per microsecond, the shortest time the clock measures";
        let busiest = periods.iter().map(|p| p.2).fold(0.0, f64::max);
        if busiest > FASTEST {
            error(
                &rates.referenced,
                format!(
                    "source `{name}`: {:e} per hour is {TOO_FAST}",
                    busiest * 3600.0
                ),
            );
            continue;
        }
        let Some(factor) = &r.day_factor else {
            continue;
        };
        let wrong = spec
            .day_factors(source)
            .enumerate()
            .find(|(_, f)| !f.is_finite() || f * busiest > FASTEST);
        if let Some((day, f)) = wrong {
            let day = day + 1;
            error(
                &factor.referenced,
                if f.is_finite() {
                    format!(
                        "source `{name}`: on day {day} of the run `day_factor` is {f:e}, which makes {TOO_FAST}"
                    )
                } else {
                    format!(
                        "source `{name}`: `day_factor` isn't a number on day {day} of the run: it divides by zero"
                    )
                },
            );
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Power per state on servers and vehicles (`energy:`), in kW, and the price
/// of a kWh.
fn energy(b: &mut Builder, raw: &RawModel) -> crate::Energy {
    let mut power = |owner: &str, e: &Spanned<raw::RawEnergy>| {
        let mut read = |v: &Option<Spanned<Scalar>>, state: &str| -> Option<f64> {
            let Some(v) = v else { return Some(0.0) };
            let kw = match &v.value {
                Scalar::Number(n) => Some(*n),
                Scalar::Text(t) => {
                    let t = t.trim();
                    if let Some(n) = t.strip_suffix("kW") {
                        n.trim().parse::<f64>().ok()
                    } else if let Some(n) = t.strip_suffix('W') {
                        n.trim().parse::<f64>().ok().map(|w| w / 1000.0)
                    } else {
                        t.parse::<f64>().ok()
                    }
                }
            };
            match kw {
                Some(kw) if kw.is_finite() && kw >= 0.0 => Some(kw),
                _ => {
                    b.error(v, format!("{owner}'s power when {state} is zero or more kW, like `12`, `\"12 kW\"` or `\"500 W\"`"));
                    None
                }
            }
        };
        let e = &e.value;
        let (working, idle, failed, off) = (
            read(&e.working, "working"),
            read(&e.idle, "idle"),
            read(&e.failed, "failed"),
            read(&e.off, "off shift"),
        );
        Some(crate::Power {
            working: working?,
            idle: idle?,
            failed: failed?,
            off: off?,
        })
    };
    let servers = raw
        .servers
        .0
        .iter()
        .map(|(n, s)| {
            s.energy
                .as_ref()
                .and_then(|e| power(&format!("server `{}`", n.value), e))
        })
        .collect();
    let vehicles = raw
        .vehicles
        .0
        .iter()
        .map(|(n, f)| {
            f.energy
                .as_ref()
                .and_then(|e| power(&format!("vehicles `{}`", n.value), e))
        })
        .collect();
    let price = raw.energy_price.as_ref().and_then(|p| {
        if p.value.is_finite() && p.value.n >= 0.0 {
            Some(p.value.n)
        } else {
            b.error(
                p,
                "`energy_price` is what a kWh costs: zero or more".to_string(),
            );
            None
        }
    });
    crate::Energy {
        servers,
        vehicles,
        price,
    }
}

/// The rates the engine charges to parts, to split each part's cost by what
/// it was doing: only for a model with costs and a server that adds value
/// (the times are split only then too).
fn part_costs(spec: &Spec, costs: &Costs) -> Option<PartCosts> {
    if !costs.any() || !spec.servers.iter().any(|s| s.value_added) {
        return None;
    }
    // On shift and busy, per second.
    let busy = |c: &Option<TimeCost>| c.map_or(0.0, |c| (c.per_hour + c.busy_per_hour) / 3600.0);
    Some(PartCosts {
        servers: spec
            .servers
            .iter()
            .zip(&costs.servers)
            .map(|(s, c)| match s.kind {
                // A batch's rate is shared by the parts processed together.
                ServerKind::Batch(n) => busy(c) / f64::from(n),
                _ => busy(c),
            })
            .collect(),
        resources: costs.resources.iter().map(busy).collect(),
        vehicles: costs.vehicles.iter().map(busy).collect(),
        queues: costs
            .conveyors
            .iter()
            .map(|c| c.map_or(0.0, |c| c.per_part_hour / 3600.0))
            .collect(),
    })
}

/// A table column's name and the unit in its header, if any: `cut_time [min]`.
fn column_name(header: &str) -> (&str, Option<&str>) {
    match header.split_once('[') {
        Some((name, rest)) => (name.trim(), rest.strip_suffix(']').map(str::trim)),
        None => (header.trim(), None),
    }
}

/// Whether a formula draws at random.
fn draws(e: &Expr) -> bool {
    e.any(&mut |x| matches!(x, Expr::Draw { .. }))
}

/// Whether a formula reads a part: its attributes, its type or a table value.
fn reads_a_part(e: &Expr) -> bool {
    e.any(&mut |x| {
        matches!(
            x,
            Expr::Attribute(_) | Expr::IsType(_) | Expr::Lookup { .. }
        )
    })
}

fn reads_now(e: &Expr) -> bool {
    e.any(&mut |x| matches!(x, Expr::Now | Expr::Calendar { .. }))
}

/// The `cost:` of each object: only the rates that apply to it, each a
/// number of zero or more.
fn costs(b: &mut Builder, raw: &RawModel) -> Costs {
    use raw::RawCost;
    const TIME: &[&str] = &["per_hour", "busy_per_hour", "overtime_per_hour"];
    // Vehicles have no schedule, so no overtime.
    const FLEET: &[&str] = &["per_hour", "busy_per_hour"];
    fn rates(c: &RawCost) -> [(&'static str, &Option<Spanned<raw::Plain>>); 6] {
        [
            ("per_hour", &c.per_hour),
            ("busy_per_hour", &c.busy_per_hour),
            ("overtime_per_hour", &c.overtime_per_hour),
            ("per_part", &c.per_part),
            ("per_order", &c.per_order),
            ("per_part_hour", &c.per_part_hour),
        ]
    }
    // The rates set, checked against what this kind of object takes.
    let read = |b: &mut Builder, what: &str, name: &str, c: &RawCost, allowed: &[&str]| {
        let mut ok = true;
        for (key, rate) in rates(c) {
            let Some(rate) = rate else { continue };
            if !allowed.contains(&key) {
                b.error(
                    rate,
                    format!(
                        "{what} `{name}` has no `{key}` cost: its `cost` takes {}",
                        allowed
                            .iter()
                            .map(|k| format!("`{k}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                ok = false;
            } else if !(rate.value.is_finite() && rate.value.n >= 0.0) {
                b.error(
                    rate,
                    format!("{what} `{name}`: `{key}` is a cost, a number of zero or more"),
                );
                ok = false;
            }
        }
        ok
    };
    let time_cost = |c: &RawCost| {
        let per_hour = c.per_hour.as_ref().map_or(0.0, |r| r.value.n);
        TimeCost {
            per_hour,
            busy_per_hour: c.busy_per_hour.as_ref().map_or(0.0, |r| r.value.n),
            overtime_per_hour: c.overtime_per_hour.as_ref().map_or(per_hour, |r| r.value.n),
        }
    };
    let mut costs = Costs::default();
    for (name, s) in &raw.sources.0 {
        let allowed: &[&str] = if s.restocks.is_some() {
            &["per_part", "per_order"]
        } else {
            &["per_part"]
        };
        costs.sources.push(s.cost.as_ref().and_then(|c| {
            read(b, "source", &name.value, c, allowed).then(|| PartCost {
                per_part: c.per_part.as_ref().map_or(0.0, |r| r.value.n),
                per_order: c.per_order.as_ref().map_or(0.0, |r| r.value.n),
            })
        }));
    }
    for (what, allowed, list, out) in [
        (
            "server",
            TIME,
            raw.servers
                .0
                .iter()
                .map(|(n, s)| (n, s.cost.as_ref()))
                .collect::<Vec<_>>(),
            &mut costs.servers,
        ),
        (
            "resource",
            TIME,
            raw.resources
                .0
                .iter()
                .map(|(n, r)| (n, r.cost.as_ref()))
                .collect(),
            &mut costs.resources,
        ),
        (
            "vehicles",
            FLEET,
            raw.vehicles
                .0
                .iter()
                .map(|(n, f)| (n, f.cost.as_ref()))
                .collect(),
            &mut costs.vehicles,
        ),
    ] {
        for (name, c) in list {
            out.push(c.and_then(|c| read(b, what, &name.value, c, allowed).then(|| time_cost(c))));
        }
    }
    // Conveyors, then queues, then transports, as in `Spec::conveyors`.
    let rate = |r: &Option<Spanned<raw::Plain>>| r.as_ref().map_or(0.0, |r| r.value.n);
    for (name, c) in &raw.conveyors.0 {
        costs.conveyors.push(c.cost.as_ref().and_then(|c| {
            read(
                b,
                "conveyor",
                &name.value,
                c,
                &["per_hour", "per_part_hour"],
            )
            .then(|| crate::ConnectionCost {
                per_hour: rate(&c.per_hour),
                per_part_hour: rate(&c.per_part_hour),
            })
        }));
    }
    for (name, q) in &raw.queues.0 {
        costs.conveyors.push(q.cost.as_ref().and_then(|c| {
            read(b, "queue", &name.value, c, &["per_part_hour"]).then(|| crate::ConnectionCost {
                per_hour: 0.0,
                per_part_hour: rate(&c.per_part_hour),
            })
        }));
    }
    costs
        .conveyors
        .extend(std::iter::repeat_n(None, raw.transports.0.len()));
    costs
}

/// Resources parts carry (`takes`): few enough, always available, given
/// back somewhere, and never carried out of the model.
fn check_carried(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut report = |at: &Spanned<String>, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(&at.referenced),
            message,
        })
    };
    let taken = |r: usize| {
        spec.servers
            .iter()
            .any(|s| s.takes.iter().any(|t| t.0 == r))
    };
    let types_at = spec.types_at();
    let mut carried = 0;
    for (r, (name, _)) in raw.resources.0.iter().enumerate() {
        if !taken(r) {
            continue;
        }
        carried += 1;
        if carried == MAX_CARRIED + 1 {
            report(
                name,
                format!("parts can carry at most {MAX_CARRIED} resources (`takes`)"),
            );
        }
        if spec.resources[r].schedule.is_some() {
            report(
                name,
                format!(
                    "`{}` is carried by parts (`takes`), so it can't have a schedule: units in a part's hands can't go off shift",
                    name.value
                ),
            );
        }
        if !spec.servers.iter().any(|s| s.gives_back.contains(&r)) {
            report(
                name,
                format!(
                    "parts take `{}` but no server gives it back: add `gives_back: [{}]` where they should let go of it",
                    name.value, name.value
                ),
            );
        }
    }
    for (i, (name, raw_server)) in raw.servers.0.iter().enumerate() {
        let server = &spec.servers[i];
        // Errors about a resource point at where this server names it.
        let named_in_takes = |r: usize| {
            raw_server
                .takes
                .0
                .iter()
                .find(|(n, _)| n.value == spec.resources[r].name)
                .map_or(name, |(n, _)| n)
        };
        let named_in_gives_back = |r: usize| {
            raw_server
                .gives_back
                .iter()
                .flat_map(|g| &g.value)
                .find(|n| n.value == spec.resources[r].name)
                .unwrap_or(name)
        };
        for &r in &server.gives_back {
            if !taken(r) {
                report(
                    named_in_gives_back(r),
                    format!(
                        "server `{}` gives back `{}`, but no server `takes` it",
                        name.value, spec.resources[r].name
                    ),
                );
            }
        }
        let per_start = if let ServerKind::Batch(n) = server.kind {
            n
        } else {
            1
        };
        for &(r, units) in &server.takes {
            if units * per_start > spec.resources[r].capacity {
                report(
                    named_in_takes(r),
                    format!(
                        "server `{}` takes {} `{}` for each of its batch of {per_start}, but there are only {}: it could never start",
                        name.value, units, spec.resources[r].name, spec.resources[r].capacity
                    ),
                );
            }
            if server.gives_back.contains(&r) {
                continue;
            }
            // Every way out must pass a server that gives it back, following
            // each part type along the routes it can take.
            let n = spec.entities.len();
            let mut stack: Vec<(usize, usize)> = (0..n)
                .filter(|&e| types_at.servers[i][e])
                .map(|e| (i, e))
                .collect();
            let mut seen = vec![vec![false; n]; spec.servers.len()];
            for &(_, e) in &stack {
                seen[i][e] = true;
            }
            let mut leak = None;
            while let Some((s, e)) = stack.pop() {
                for (e, next) in spec.ways_out(Node::Server(s), e).into_iter().flatten() {
                    for c in next {
                        match spec.conveyors[c].to {
                            Node::Sink(k) => leak = leak.or(Some(k)),
                            Node::Server(t)
                                if !seen[t][e] && !spec.servers[t].gives_back.contains(&r) =>
                            {
                                seen[t][e] = true;
                                stack.push((t, e));
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(k) = leak {
                report(
                    named_in_takes(r),
                    format!(
                        "parts that take `{}` at `{}` can reach `{}` still carrying it: add `gives_back: [{}]` to a server on the way",
                        spec.resources[r].name,
                        name.value,
                        spec.sinks[k].name,
                        spec.resources[r].name
                    ),
                );
            }
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Starting stock in queues (`starts_with`), and that every restocking
/// source's parts can get to the queue it keeps stocked.
fn check_stock(spec: &mut Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut error = |at: &serde_saphyr::Location, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(at),
            message,
        })
    };
    let types_at = spec.types_at();
    for (j, (name, q)) in raw.queues.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + j;
        let Some(start) = &q.starts_with else {
            continue;
        };
        let here: Vec<usize> = (0..spec.entities.len())
            .filter(|&e| types_at.conveyors[i][e])
            .collect();
        let found = match &start.value {
            raw::RawStartsWith::Count(n) => match here.as_slice() {
                [e] => Some((*e, *n)),
                _ => {
                    error(
                        &start.referenced,
                        format!(
                            "queue `{}` gets more than one part type; say which it starts with, like `starts_with: {{ {}: {n} }}`",
                            name.value,
                            here.first().map_or("part", |&e| spec.entities[e].as_str())
                        ),
                    );
                    None
                }
            },
            raw::RawStartsWith::Typed(map) => match map.0.as_slice() {
                [(t, n)] => match spec.entities.iter().position(|e| *e == t.value) {
                    Some(e) => Some((e, *n)),
                    None => {
                        error(
                            &t.referenced,
                            format!("`{}` isn't listed under `entities`", t.value),
                        );
                        None
                    }
                },
                _ => {
                    error(
                        &start.referenced,
                        "`starts_with` names one part type and how many".to_string(),
                    );
                    None
                }
            },
        };
        if let Some((e, n)) = found {
            if n > u64::from(spec.conveyors[i].capacity) || n > 1_000_000 {
                error(
                    &start.referenced,
                    format!("queue `{}` can't start with more than it holds", name.value),
                );
            } else {
                spec.conveyors[i].starts_with = Some((e, n as u32));
            }
        }
    }
    for (s, (name, _)) in raw.sources.0.iter().enumerate() {
        let Arrivals::Restock(r) = &spec.sources[s].arrivals else {
            continue;
        };
        // Its parts must be able to reach the queue.
        let mut seen = vec![Node::Source(s)];
        let mut stack = vec![Node::Source(s)];
        let mut reaches = false;
        while let Some(n) = stack.pop() {
            for (c, conveyor) in spec
                .conveyors
                .iter()
                .enumerate()
                .filter(|(_, c)| c.from == n)
            {
                if c == r.queue {
                    reaches = true;
                }
                if !seen.contains(&conveyor.to) {
                    seen.push(conveyor.to);
                    stack.push(conveyor.to);
                }
            }
        }
        if !reaches {
            error(
                &name.referenced,
                format!(
                    "source `{}` restocks `{}`, but its parts can't get there",
                    name.value, spec.conveyors[r.queue].name
                ),
            );
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Every server must be fed by a source, and every part must be able to
/// reach a sink: otherwise parts circulate or wait forever.
fn check_reachability(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    // Forward from the sources.
    let mut fed = vec![false; spec.servers.len()];
    let mut stack: Vec<Node> = (0..spec.sources.len()).map(Node::Source).collect();
    while let Some(node) = stack.pop() {
        for c in &spec.conveyors {
            if c.from == node
                && let Node::Server(s) = c.to
                && !fed[s]
            {
                fed[s] = true;
                stack.push(c.to);
            }
        }
    }
    // Backward from the sinks.
    let drains = |node: Node| -> bool {
        let mut seen = vec![node];
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            for c in spec.conveyors.iter().filter(|c| c.from == n) {
                if matches!(c.to, Node::Sink(_)) {
                    return true;
                }
                if !seen.contains(&c.to) {
                    seen.push(c.to);
                    stack.push(c.to);
                }
            }
        }
        false
    };

    let mut diagnostics = Vec::new();
    for (s, (name, _)) in raw.servers.0.iter().enumerate() {
        if !fed[s] {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!("server `{}` can't be reached from any source", name.value),
            });
        } else if !drains(Node::Server(s)) {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!(
                    "parts at server `{}` can never reach a sink: every path from it loops back",
                    name.value
                ),
            });
        }
    }
    for (s, (name, _)) in raw.sources.0.iter().enumerate() {
        if !drains(Node::Source(s)) {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!("parts from source `{}` can never reach a sink", name.value),
            });
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Which part types can reach each object, following `by_type` routes:
/// every server must have a process time, and every `by_type` rule a
/// route, for each of them.
fn check_part_types(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let n = spec.entities.len();
    let reach = spec.types_at();
    let (at_server, at_source) = (&reach.servers, &reach.sources);
    let mut diagnostics = Vec::new();
    let mut report = |name: &Spanned<String>, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(&name.referenced),
            message,
        })
    };
    let missing = |arrives: &[bool], has: &dyn Fn(usize) -> bool| -> Vec<String> {
        (0..n)
            .filter(|&e| arrives[e] && !has(e))
            .map(|e| format!("`{}`", spec.entities[e]))
            .collect()
    };
    for (i, (name, _)) in raw.servers.0.iter().enumerate() {
        let server = &spec.servers[i];
        if let ServerKind::Assembly {
            recipe,
            makes,
            by_group,
            ..
        } = &server.kind
        {
            // A group's parts are brought to the front of plain queues.
            if *by_group
                && let Some(&c) = server.inputs.iter().find(|&&c| {
                    spec.conveyors[c].kind != ConnectionKind::Queue
                        || spec.conveyors[c].hold.is_some()
                })
            {
                report(
                    name,
                    format!(
                        "server `{}` assembles a group, which it picks from its queues, so `{}` has to be a queue without a `hold`",
                        name.value, spec.conveyors[c].name
                    ),
                );
            }
            // A group's kit takes any type.
            let foreign = missing(&at_server[i], &|e| {
                *by_group || recipe.iter().any(|&(r, _)| r == e)
            });
            if !foreign.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` gets parts of type {}, which aren't in what it assembles: they'd wait forever",
                        name.value,
                        foreign.join(", ")
                    ),
                );
            }
            let never: Vec<String> = recipe
                .iter()
                .filter(|&&(e, _)| !at_server[i][e])
                .map(|&(e, _)| format!("`{}`", spec.entities[e]))
                .collect();
            if !never.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` assembles {}, but none can reach it: no kit would ever be complete",
                        name.value,
                        never.join(", ")
                    ),
                );
            }
            // Routing after an assembly only ever sees what it makes.
            if let Routing::ByType(routes) = &server.routing
                && routes[*makes].is_none()
            {
                report(
                    name,
                    format!(
                        "server `{}` makes `{}`, but its `by_type` rule has no route for it",
                        name.value, spec.entities[*makes]
                    ),
                );
            }
            continue;
        }
        if let PerType::ByType(times) = &server.process_time {
            let gaps = missing(&at_server[i], &|e| times[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` gets parts of type {}, but `process_time` has no time for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
        if let Routing::ByType(routes) = &server.routing {
            // A split sends out what it splits into.
            let made: Vec<bool> = (0..n)
                .map(|e| server.splits_into.iter().any(|&(t, _)| t == e))
                .collect();
            let (out, what) = if server.splits_into.is_empty() {
                (&at_server[i], "gets parts of type")
            } else {
                (&made, "splits parts into")
            };
            let gaps = missing(out, &|e| routes[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` {what} {}, but its `by_type` rule has no route for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    for (j, (name, _)) in raw.queues.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + j;
        if let Some(PerType::ByType(times)) = &spec.conveyors[i].patience {
            let gaps = missing(&reach.conveyors[i], &|e| times[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "queue `{}` gets parts of type {}, but `patience` has no time for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    for (i, (name, _)) in raw.sources.0.iter().enumerate() {
        if let Routing::ByType(routes) = &spec.sources[i].routing {
            let gaps = missing(&at_source[i], &|e| routes[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "source `{}` creates parts of type {}, but its `by_type` rule has no route for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// The model's part types, for checking names given per type.
/// Replayed arrival times, and what else the file's rows say.
type Replayed = (std::sync::Arc<[f64]>, Option<std::sync::Arc<ReplayRows>>);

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
        self.diagnostics.push(Diagnostic {
            position: Position::from_location(&at.referenced),
            message,
        });
    }

    /// Vehicles and units that walk are each somewhere, so they exist from
    /// the start, however few move: a model has only so many (#374).
    fn movers(&mut self, raw: &RawModel, vehicles: &[Fleet], resources: &[Resource]) {
        const MOST: u64 = 10_000;
        let mut total = 0;
        let mut add = |n: u32| {
            let before = total;
            total += u64::from(n);
            // Said once, where it goes over.
            before <= MOST && total > MOST
        };
        for (name, f) in &raw.vehicles.0 {
            // One with an error elsewhere isn't there.
            let fleet = vehicles.iter().find(|v| v.name == name.value);
            if fleet.is_some_and(|v| add(v.count)) {
                self.error(
                    &f.count,
                    format!(
                        "with vehicles `{}`, the model has more than {MOST} vehicles and walking units",
                        name.value
                    ),
                );
            }
        }
        for ((name, r), resource) in raw.resources.0.iter().zip(resources) {
            if r.walks.is_some() && add(resource.capacity) {
                self.error(
                    &r.capacity,
                    format!(
                        "with resource `{}`, the model has more than {MOST} vehicles and walking units",
                        name.value
                    ),
                );
            }
        }
    }

    /// The model's own measures (`measures:`).
    fn measures(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        types: &Types,
        names: &Names,
    ) -> Vec<Measure> {
        let mut out = Vec::new();
        let mut timed = 0;
        for (name, m) in &raw.measures.0 {
            self.check_name(name);
            if let Some(existing) = objects.get(name.value.as_str()) {
                self.error(
                    name,
                    format!(
                        "`{}` is already used by a {}; a measure needs a name of its own, since results name objects and measures the same way",
                        name.value,
                        existing.kind.describe()
                    ),
                );
            }
            if let Some(track) = &m.track {
                if let Some(kind) = self.track_measure(names, name, m, track) {
                    out.push(Measure {
                        name: name.value.clone(),
                        kind,
                    });
                }
                continue;
            }
            if let Some(record) = &m.record {
                let kind = if m.from.is_some()
                    || m.to.is_some()
                    || m.count.is_some()
                    || m.level.is_some()
                {
                    self.error(
                        name,
                        format!(
                            "measure `{}` mixes kinds: it has either `from` and `to`, or `count`, or `level`, or `record` and `at`; make one measure of each",
                            name.value
                        ),
                    );
                    None
                } else {
                    self.record_measure(raw, objects, types, names, name, m, record)
                };
                if let Some(kind) = kind {
                    out.push(Measure {
                        name: name.value.clone(),
                        kind,
                    });
                }
                continue;
            }
            if let Some(at) = &m.at {
                self.error(
                    at,
                    format!(
                        "measure `{}` has `at` but no `record`: it records a formula, like `now - due`, as parts leave `at`",
                        name.value
                    ),
                );
                continue;
            }
            let kind = match (&m.from, &m.to, &m.count, &m.level) {
                (Some(from), Some(to), None, None) => {
                    let from = self.measure_place(raw, objects, name, from, "from");
                    let to = self.measure_places(raw, objects, name, to, "to");
                    let slot = timed;
                    timed += 1;
                    if slot == MAX_TIMED {
                        self.error(
                            name,
                            format!(
                                "a model can have at most {MAX_TIMED} measures of the time between two points"
                            ),
                        );
                    }
                    match (from, to, self.part_filter(name, m, types, names)) {
                        (Some(from), Some(to), Some(filter)) => Some(MeasureKind::Between {
                            from,
                            to,
                            slot,
                            filter,
                        }),
                        _ => None,
                    }
                }
                (None, None, Some(at), None) => {
                    let at = self.measure_places(raw, objects, name, at, "count");
                    match (at, self.part_filter(name, m, types, names)) {
                        (Some(at), Some(filter)) => Some(MeasureKind::Count { at, filter }),
                        _ => None,
                    }
                }
                (None, None, None, Some(level)) => {
                    let mut places = Vec::new();
                    let mut ok = true;
                    for object in &level.value.0 {
                        let at = Spanned {
                            value: object.clone(),
                            referenced: level.referenced,
                            defined: level.defined,
                        };
                        match self.measure_place(raw, objects, name, &at, "level") {
                            Some(p) if places.contains(&p) => {
                                self.error(
                                    level,
                                    format!("measure `{}`: `{object}` is listed twice", name.value),
                                );
                                ok = false;
                            }
                            Some(p) => places.push(p),
                            None => ok = false,
                        }
                    }
                    if level.value.0.is_empty() {
                        self.error(
                            level,
                            format!(
                                "measure `{}`: `level` lists at least one server, queue, conveyor or transport",
                                name.value
                            ),
                        );
                        ok = false;
                    }
                    for (key, given) in [("of", m.of.is_some()), ("when", m.when.is_some())] {
                        if given {
                            self.error(
                                name,
                                format!(
                                    "measure `{}`: a level counts every part, so it takes no `{key}`",
                                    name.value
                                ),
                            );
                            ok = false;
                        }
                    }
                    ok.then_some(MeasureKind::Level { places })
                }
                (Some(from), None, None, None) => {
                    self.error(
                        from,
                        format!(
                            "measure `{}` has `from` but no `to`: it measures the time from entering `from` until leaving `to`",
                            name.value
                        ),
                    );
                    None
                }
                (None, Some(to), None, None) => {
                    self.error(
                        to,
                        format!(
                            "measure `{}` has `to` but no `from`: it measures the time from entering `from` until leaving `to`",
                            name.value
                        ),
                    );
                    None
                }
                (None, None, None, None) => {
                    self.error(
                        name,
                        format!(
                            "measure `{}` needs `from` and `to` (the time between two points), `count` (parts through an object), `level` (parts in some objects together) or `record` and `at` (a formula for each part)",
                            name.value
                        ),
                    );
                    None
                }
                _ => {
                    self.error(
                        name,
                        format!(
                            "measure `{}` mixes kinds: it has either `from` and `to`, or `count`, or `level`; make one measure of each",
                            name.value
                        ),
                    );
                    None
                }
            };
            if let Some(kind) = kind {
                out.push(Measure {
                    name: name.value.clone(),
                    kind,
                });
            }
        }
        out
    }

    /// A measure that follows a formula over time (`track`): the variables
    /// and the parts in servers and connections (`press_in.parts`).
    fn track_measure(
        &mut self,
        names: &Names,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        track: &Spanned<Scalar>,
    ) -> Option<MeasureKind> {
        let others = [
            ("from", m.from.is_some()),
            ("to", m.to.is_some()),
            ("count", m.count.is_some()),
            ("level", m.level.is_some()),
            ("record", m.record.is_some()),
            ("at", m.at.is_some()),
            ("of", m.of.is_some()),
            ("when", m.when.is_some()),
        ];
        if let Some((key, _)) = others.iter().find(|(_, there)| *there) {
            self.error(
                track,
                format!(
                    "measure `{}` follows a formula over time (`track`), so it takes no `{key}`: it doesn't follow parts, and its formula says what it counts",
                    name.value
                ),
            );
            return None;
        }
        let text = match &track.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let (expr, kind) = match formula::parse(&text, names) {
            Ok(parsed) => parsed,
            Err(message) => {
                self.error(track, message);
                return None;
            }
        };
        let problem = if draws(&expr) {
            Some("can't draw at random, since measuring never changes what happens")
        } else if reads_a_part(&expr) {
            Some(
                "follows the model over time, so it reads variables and the parts in objects (`press_in.parts`), not a part's attributes, type or table values",
            )
        } else if reads_now(&expr) {
            Some(
                "can't read `now` or the date: it's followed between events, when what it reads changes",
            )
        } else {
            None
        };
        if let Some(problem) = problem {
            self.error(
                track,
                format!("measure `{}`: `track` {problem}", name.value),
            );
            return None;
        }
        Some(MeasureKind::Track {
            value: expr,
            time: kind == FormulaKind::Time,
            share: kind == FormulaKind::Truth,
            formula: text.trim().to_string(),
        })
    }

    /// A measure that records a formula (`record`) as parts leave `at`.
    #[allow(clippy::too_many_arguments)]
    fn record_measure(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        types: &Types,
        names: &Names,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        record: &Spanned<Scalar>,
    ) -> Option<MeasureKind> {
        let Some(at) = &m.at else {
            self.error(
                record,
                format!(
                    "measure `{}` records a formula, and needs `at`: the object parts leave (or the sink they reach) when it's recorded",
                    name.value
                ),
            );
            return None;
        };
        let place = self.measure_place(raw, objects, name, at, "at");
        let text = match &record.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let value = match formula::parse(&text, names) {
            Ok((expr, _)) if draws(&expr) => {
                self.error(
                    record,
                    format!(
                        "measure `{}`: `record` can't draw at random, since measuring never changes what happens",
                        name.value
                    ),
                );
                None
            }
            Ok((_, FormulaKind::Truth)) => {
                self.error(
                    record,
                    format!(
                        "`record` is a value, like `now - due` or `rework`, but `{}` is a condition; to count the parts it holds for, use `count` with `when`",
                        text.trim()
                    ),
                );
                None
            }
            Ok((expr, kind)) => Some((expr, kind == FormulaKind::Time)),
            Err(message) => {
                self.error(record, message);
                None
            }
        };
        let filter = self.part_filter(name, m, types, names);
        match (place, value, filter) {
            (Some(at), Some((value, time)), Some(filter)) => Some(MeasureKind::Record {
                at,
                value,
                time,
                formula: text.trim().to_string(),
                filter,
            }),
            _ => None,
        }
    }

    /// The object a measure's `what` (`from`, `to`, `count`, `level` or `at`) names.
    /// One object, or a list of different ones, for `to` and `count`.
    fn measure_places(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        name: &Spanned<String>,
        list: &Spanned<raw::RawNames>,
        key: &str,
    ) -> Option<Vec<Place>> {
        if list.value.0.is_empty() {
            self.error(
                list,
                format!(
                    "measure `{}`: `{key}` names at least one object",
                    name.value
                ),
            );
            return None;
        }
        let mut places = Vec::new();
        let mut ok = true;
        for object in &list.value.0 {
            let at = Spanned {
                value: object.clone(),
                referenced: list.referenced,
                defined: list.defined,
            };
            match self.measure_place(raw, objects, name, &at, key) {
                Some(p) if places.contains(&p) => {
                    self.error(
                        list,
                        format!("measure `{}`: `{object}` is listed twice", name.value),
                    );
                    ok = false;
                }
                Some(p) => places.push(p),
                None => ok = false,
            }
        }
        ok.then_some(places)
    }

    fn measure_place(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        name: &Spanned<String>,
        at: &Spanned<String>,
        what: &str,
    ) -> Option<Place> {
        // Connections are indexed in `Spec::conveyors` as conveyors, then queues, then transports.
        let found = objects.get(at.value.as_str());
        let place = found.and_then(|o| match o.kind {
            Kind::Source => Some(Place::Source(o.index)),
            Kind::Server => Some(Place::Server(o.index)),
            Kind::Conveyor => Some(Place::Conveyor(o.index)),
            Kind::Queue => Some(Place::Conveyor(raw.conveyors.0.len() + o.index)),
            Kind::Transport => Some(Place::Conveyor(
                raw.conveyors.0.len() + raw.queues.0.len() + o.index,
            )),
            Kind::Sink => Some(Place::Sink(o.index)),
            Kind::Fleet | Kind::Resource => None,
        });
        let problem = match (place, what) {
            (Some(Place::Sink(_)), "from") => Some(format!(
                "measure `{}`: `from` can't be sink `{}`: parts end there",
                name.value, at.value
            )),
            (Some(Place::Source(_) | Place::Sink(_)), "level") => Some(format!(
                "measure `{}`: `level` lists servers, queues, conveyors and transports, and `{}` is a {}",
                name.value,
                at.value,
                found.expect("found").kind.describe()
            )),
            (Some(_), _) => None,
            (None, _) => Some(match found {
                Some(o) => format!(
                    "measure `{}`: `{what}` names a source, server, conveyor, queue, transport or sink, and `{}` is a {}",
                    name.value,
                    at.value,
                    o.kind.describe()
                ),
                None => format!(
                    "measure `{}`: `{what}` names an object, and there's no `{}`",
                    name.value, at.value
                ),
            }),
        };
        match problem {
            Some(message) => {
                self.error(at, message);
                None
            }
            None => place,
        }
    }

    /// Which parts a measure counts: `of` (part types) and `when` (a condition).
    fn part_filter(
        &mut self,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        types: &Types,
        names: &Names,
    ) -> Option<PartFilter> {
        let mut filter = PartFilter::default();
        let mut ok = true;
        if let Some(of) = &m.of {
            if of.value.0.is_empty() {
                self.error(
                    of,
                    format!(
                        "measure `{}`: `of` lists at least one part type",
                        name.value
                    ),
                );
                ok = false;
            }
            for t in &of.value.0 {
                match self.part_type(of, t, types, &format!("measure `{}` is of", name.value)) {
                    Some(e) if !filter.types.contains(&e) => filter.types.push(e),
                    Some(_) => {}
                    None => ok = false,
                }
            }
        }
        if let Some(when) = &m.when {
            let text = match &when.value {
                Scalar::Number(n) => n.to_string(),
                Scalar::Text(t) => t.clone(),
            };
            match formula::parse(&text, names) {
                Ok((expr, FormulaKind::Truth)) if draws(&expr) => {
                    self.error(
                        when,
                        format!(
                            "measure `{}`: `when` can't draw at random, since measuring never changes what happens",
                            name.value
                        ),
                    );
                    ok = false;
                }
                Ok((expr, FormulaKind::Truth)) => filter.when = Some(expr),
                Ok((_, kind)) => {
                    self.error(
                        when,
                        format!(
                            "`when` is a condition, like `rework >= 1`, but `{}` is {}",
                            text.trim(),
                            kind.describe()
                        ),
                    );
                    ok = false;
                }
                Err(message) => {
                    self.error(when, message);
                    ok = false;
                }
            }
        }
        ok.then_some(filter)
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

    /// `arrivals_per_hour`: periods of the day (`"12:00-14:00"`) with a rate
    /// each, as (start, end, parts per second) in seconds from midnight. A
    /// period that runs past midnight (`"22:00-02:00"`) is split in two.
    fn arrival_profile(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<raw::OrderedMap<Spanned<raw::RawRate>>>,
    ) -> Option<RateProfile> {
        if raw.value.0.iter().any(|(k, _)| k.value == "file") {
            return self.rate_file(source, raw);
        }
        let mut entries = Vec::new();
        let mut ok = true;
        for (period, rate) in &raw.value.0 {
            match &rate.value {
                raw::RawRate::Number(n) => entries.push((period, *n)),
                _ => {
                    self.error(
                        rate,
                        format!(
                            "the rate for `{}` is a number of arrivals per hour, like `\"{}\": 40` (or read the rates from a file: `{{ file: data/arrivals.csv, periods: hour, column: rate }}`)",
                            period.value, period.value
                        ),
                    );
                    ok = false;
                }
            }
        }
        if !ok {
            return None;
        }
        let periods = self.day_periods(entries.into_iter(), |period, rate| {
            (!(rate.is_finite() && rate >= 0.0))
                .then(|| format!("the rate for `{period}` must be zero or more arrivals per hour"))
        })?;
        self.some_arrivals(source, raw, periods.iter().map(|p| p.2))?;
        Some((
            periods
                .into_iter()
                .map(|(s, e, r, _)| (s, e, r / 3600.0))
                .collect(),
            false,
        ))
    }

    fn some_arrivals<T>(
        &mut self,
        source: &Spanned<String>,
        at: &Spanned<T>,
        mut rates: impl Iterator<Item = f64>,
    ) -> Option<()> {
        if rates.any(|r| r > 0.0) {
            return Some(());
        }
        self.error(
            at,
            format!(
                "source `{}` never has any arrivals: every rate is zero",
                source.value
            ),
        );
        None
    }

    /// `arrivals_per_hour: { file, periods, column | days }`: rates by
    /// period of the day from a data file, the same every day (`column`) or
    /// by weekday (`days: { mon: weekdays, sat: saturday }`) (#316).
    fn rate_file(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<raw::OrderedMap<Spanned<raw::RawRate>>>,
    ) -> Option<RateProfile> {
        use raw::RawRate;
        const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let (mut file, mut periods, mut column, mut days) = (None, None, None, None);
        let mut ok = true;
        for (key, value) in &raw.value.0 {
            match (key.value.as_str(), &value.value) {
                ("file", RawRate::Text(t)) => file = Some((value, t)),
                ("periods", RawRate::Text(t)) => periods = Some((value, t)),
                ("column", RawRate::Text(t)) => column = Some((value, t)),
                ("days", RawRate::Map(m)) => days = Some((value, m)),
                ("file" | "periods" | "column", _) => {
                    let like = match key.value.as_str() {
                        "file" => "data/arrivals.csv",
                        "periods" => "hour",
                        _ => "rate",
                    };
                    self.error(value, format!("`{}` is a name, like `{like}`", key.value));
                    ok = false;
                }
                ("days", _) => {
                    self.error(value, "`days` gives each weekday its column, like `{ mon: weekdays, sat: saturday }`".to_string());
                    ok = false;
                }
                (k, _) => {
                    self.error(key, format!("rates from a file take `file`, `periods` and `column` or `days`; `{k}` isn't one of them"));
                    ok = false;
                }
            }
        }
        let (Some((file_at, file)), Some((periods_at, periods_column))) = (file, periods) else {
            if ok {
                self.error(raw, format!("source `{}` reads its rates from a file: add `periods:`, the file's column with the periods of the day (`08:00-09:00`)", source.value));
            }
            return None;
        };
        if column.is_some() == days.is_some() {
            if ok {
                self.error(raw, format!("source `{}` reads its rates from a file: add `column:` (the same rates every day) or `days:` (a column for each weekday, like `{{ mon: weekdays, sat: saturday }}`), one of them", source.value));
            }
            return None;
        }
        if !ok {
            return None;
        }
        let text = match read_table(self.data, file) {
            Ok(text) => text,
            Err(message) => {
                self.error(file_at, message);
                return None;
            }
        };
        let find = |b: &mut Self, name: &str, at: &dyn Fn(&mut Self, String)| {
            let found = text.header.iter().position(|h| column_name(h).0 == name);
            if found.is_none() {
                at(
                    b,
                    format!(
                        "{file} has no column `{name}` (columns: {})",
                        shown(&text.header)
                    ),
                );
            }
            found
        };
        let p = find(self, periods_column, &|b, m| b.error(periods_at, m))?;
        // Which column each day reads: (day, column, where it's written).
        let mut wanted: Vec<(usize, usize, Spanned<()>)> = Vec::new();
        let here = |referenced, defined| Spanned {
            value: (),
            referenced,
            defined,
        };
        match (column, days) {
            (Some((at, name)), _) => {
                let c = find(self, name, &|b, m| b.error(at, m))?;
                wanted.push((0, c, here(at.referenced, at.defined)));
            }
            (_, Some((_, days))) => {
                for (day, name) in &days.0 {
                    let Some(d) = WEEKDAYS.iter().position(|w| *w == day.value) else {
                        self.error(
                            day,
                            format!(
                                "`{}` isn't a weekday: use mon, tue, wed, thu, fri, sat or sun",
                                day.value
                            ),
                        );
                        ok = false;
                        continue;
                    };
                    match find(self, &name.value, &|b, m| b.error(name, m)) {
                        Some(c) => wanted.push((d, c, here(name.referenced, name.defined))),
                        None => ok = false,
                    }
                }
            }
            _ => unreachable!(),
        }
        if !ok {
            return None;
        }
        let weekly = days.is_some();
        // The periods, as written in the file, placed at `periods:` for messages.
        let rows: Vec<&Vec<String>> = text
            .rows
            .iter()
            .filter(|r| r.get(p).is_some_and(|f| !f.trim().is_empty()))
            .collect();
        let spans: Vec<Spanned<String>> = rows
            .iter()
            .map(|r| Spanned {
                value: r[p].trim().to_string(),
                referenced: periods_at.referenced,
                defined: periods_at.defined,
            })
            .collect();
        let mut out = Vec::new();
        for (day, c, at) in wanted {
            let mut values = Vec::with_capacity(rows.len());
            for (n, r) in rows.iter().enumerate() {
                let field = r.get(c).map_or("", |f| f.as_str());
                match text.number(field) {
                    Some(v) if v >= 0.0 => values.push(v),
                    _ => {
                        self.error(&at, format!("{file}, the row for `{}`: `{field}` in column `{}` isn't zero or more arrivals per hour", spans[n].value, column_name(&text.header[c]).0));
                        return None;
                    }
                }
            }
            let periods = self.day_periods(spans.iter().zip(values), |_, _| None)?;
            if weekly && periods.len() > spans.len() {
                self.error(&at, format!("{file}: by weekday, a period ends by midnight: split one that runs past it, like `22:00-02:00`, into `22:00-24:00` and the next day's `00:00-02:00`"));
                return None;
            }
            let offset = day as f64 * 24.0 * 3600.0;
            out.extend(
                periods
                    .into_iter()
                    .map(|(s, e, r, _)| (s + offset, e + offset, r / 3600.0)),
            );
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.some_arrivals(source, raw, out.iter().map(|p| p.2))?;
        Some((out, weekly))
    }

    /// Periods of the day (`"12:00-14:00"`) with a value each, as (start,
    /// end, value, where it's written) in seconds from midnight, sorted. A
    /// period that runs past midnight (`"22:00-02:00"`) is split in two.
    /// `bad_value` says what's wrong with a value, if anything.
    fn day_periods<'a>(
        &mut self,
        entries: impl Iterator<Item = (&'a Spanned<String>, f64)>,
        bad_value: impl Fn(&str, f64) -> Option<String>,
    ) -> Option<DayPeriods<'a>> {
        let clock = |text: &str, end: bool| -> Option<f64> {
            let (h, m) = text.trim().split_once(':')?;
            let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
            let valid = m <= 59 && h < 24 || (end && h == 24 && m == 0);
            valid.then_some(f64::from(h * 3600 + m * 60))
        };
        let mut ok = true;
        let mut periods = Vec::new();
        for (period, value) in entries {
            let parsed = period
                .value
                .split_once('-')
                .and_then(|(a, b)| Some((clock(a, false)?, clock(b, true)?)));
            let Some((start, end)) = parsed else {
                self.error(
                    period,
                    format!(
                        "`{}` isn't a time of day: write it like `12:00-14:00`",
                        period.value
                    ),
                );
                ok = false;
                continue;
            };
            if let Some(message) = bad_value(&period.value, value) {
                self.error(period, message);
                ok = false;
                continue;
            }
            if start < end {
                periods.push((start, end, value, period));
            } else if start > end {
                periods.push((start, 24.0 * 3600.0, value, period));
                periods.push((0.0, end, value, period));
            } else {
                self.error(
                    period,
                    format!("`{}` starts and ends at the same time", period.value),
                );
                ok = false;
            }
        }
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in periods.windows(2) {
            if w[1].0 < w[0].1 {
                self.error(
                    w[1].3,
                    format!("`{}` overlaps `{}`", w[1].3.value, w[0].3.value),
                );
                ok = false;
            }
        }
        ok.then_some(periods)
    }

    /// A server's or resource's `capacity`: a whole number (at least 1), or
    /// periods of the day with a whole number each (zero outside them).
    /// Gives the most it ever is, and the profile for periods.
    fn capacity(
        &mut self,
        what: &str,
        raw: &Spanned<raw::RawCapacity>,
    ) -> Option<(u32, Option<CapacityProfile>)> {
        let periods = match &raw.value {
            raw::RawCapacity::Fixed(n) => {
                return match u32::try_from(*n) {
                    Ok(0) | Err(_) => {
                        self.error(raw, format!("{what} needs a capacity of at least 1"));
                        None
                    }
                    Ok(n) => Some((n, None)),
                };
            }
            raw::RawCapacity::ByTime(periods) => periods,
            raw::RawCapacity::Formula(_) => unreachable!("worked out by `RawModel::numbers`"),
        };
        if periods.is_empty() {
            self.error(
                raw,
                format!(
                    "{what} needs a capacity: a number, or periods of the day with a number each"
                ),
            );
            return None;
        }
        let periods = self.day_periods(periods.iter().map(|(p, v)| (p, v.n)), |period, n| {
            (!(n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX))).then(
                || format!("the capacity for `{period}` must be a whole number, zero or more"),
            )
        })?;
        let max = periods.iter().map(|p| p.2 as u32).max().unwrap_or(0);
        if max == 0 {
            self.error(
                raw,
                format!("{what} never has any capacity: every period's is zero"),
            );
            return None;
        }
        let micros = |secs: f64| SimTime::from_micros(secs as i64 * 1_000_000);
        let profile = CapacityProfile {
            periods: periods
                .into_iter()
                .map(|(s, e, n, _)| (micros(s), micros(e), n as u32))
                .collect(),
        };
        Some((max, Some(profile)))
    }

    /// The fleets a transport's `by` names, in its order.
    fn fleets(&mut self, by: &Spanned<raw::Names>, raw: &RawModel) -> Option<Vec<usize>> {
        let mut fleets = Vec::new();
        let mut ok = true;
        for name in &by.value.0 {
            match raw.vehicles.0.iter().position(|(n, _)| n.value == *name) {
                None => {
                    self.error(
                        by,
                        format!("`by` names vehicles, and there are no vehicles `{name}`"),
                    );
                    ok = false;
                }
                Some(f) if fleets.contains(&f) => {
                    self.error(by, format!("`by` lists `{name}` twice"));
                    ok = false;
                }
                Some(f) => fleets.push(f),
            }
        }
        if by.value.0.is_empty() {
            self.error(by, "`by` names at least one fleet of vehicles".to_string());
            ok = false;
        }
        ok.then_some(fleets)
    }

    /// Breaks taken in turn (#315): from each time in `at`, the units go one
    /// after the other, each for `length`, so `capacity` minus those on
    /// break are on duty. Worked out as a capacity by time of day.
    fn breaks(
        &mut self,
        what: &str,
        name: &Spanned<String>,
        capacity: u32,
        raw: &Spanned<raw::RawBreaks>,
    ) -> Option<CapacityProfile> {
        const DAY: i64 = 24 * 3600;
        let length =
            self.positive_quantity(&raw.value.length, Dimension::Time, "a break's length")?;
        let length = (length * 1e6).round() as i64;
        let turns = length.checked_mul(i64::from(capacity));
        if turns.is_none_or(|t| t > DAY * 1_000_000) {
            self.error(
                &raw.value.length,
                format!(
                    "{what} `{}`: {capacity} breaks of this length in turn last more than a day",
                    name.value
                ),
            );
            return None;
        }
        let at = &raw.value.at;
        if at.value.0.is_empty() {
            self.error(
                at,
                format!(
                    "{what} `{}`: `at` lists at least one time of day",
                    name.value
                ),
            );
            return None;
        }
        let mut starts = Vec::new();
        for text in &at.value.0 {
            let clock = text.trim().split_once(':').and_then(|(h, m)| {
                let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
                (h < 24 && m <= 59).then_some((h * 3600 + m * 60) * 1_000_000)
            });
            match clock {
                Some(t) if starts.contains(&t) => {
                    self.error(at, format!("`{text}` is listed twice"));
                    return None;
                }
                Some(t) => starts.push(t),
                None => {
                    self.error(
                        at,
                        format!("`{text}` isn't a time of day: write it as HH:MM, like \"10:30\""),
                    );
                    return None;
                }
            }
        }
        // From each start, one unit is away until all have been: windows
        // within one day (split at midnight).
        let day = DAY * 1_000_000;
        let turns = length * i64::from(capacity);
        let mut windows = Vec::new();
        for &s in &starts {
            if s + turns <= day {
                windows.push((s, s + turns));
            } else {
                windows.push((s, day));
                windows.push((0, s + turns - day));
            }
        }
        let mut cuts: Vec<i64> = windows
            .iter()
            .flat_map(|&(a, b)| [a, b])
            .chain([0, day])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut periods: Vec<(SimTime, SimTime, u32)> = Vec::new();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let away = windows.iter().filter(|&&(s, e)| s <= a && b <= e).count() as u32;
            let on = capacity.saturating_sub(away);
            match periods.last_mut() {
                Some(last) if last.2 == on => last.1 = SimTime::from_micros(b),
                _ => periods.push((SimTime::from_micros(a), SimTime::from_micros(b), on)),
            }
        }
        Some(CapacityProfile { periods })
    }

    /// The index of a declared attribute, or an error at `name`.
    fn attribute(&mut self, name: &Spanned<String>, names: &Names) -> Option<usize> {
        let found = names.attributes.iter().position(|(n, _)| *n == name.value);
        if found.is_none() {
            let known: Vec<String> = names
                .attributes
                .iter()
                .map(|(n, _)| format!("`{n}`"))
                .collect();
            self.error(
                name,
                format!(
                    "`{}` isn't listed under `attributes` (attributes: {})",
                    name.value,
                    if known.is_empty() {
                        "none".into()
                    } else {
                        known.join(", ")
                    }
                ),
            );
        }
        found
    }

    /// A queue's `order`.
    fn queue_order(
        &mut self,
        order: &Spanned<raw::RawQueueOrder>,
        names: &Names,
    ) -> Option<QueueOrder> {
        let at = |value: &String| Spanned {
            value: value.clone(),
            referenced: order.referenced,
            defined: order.defined,
        };
        match &order.value {
            raw::RawQueueOrder::FirstIn => Some(QueueOrder::FirstIn),
            raw::RawQueueOrder::LastIn => Some(QueueOrder::LastIn),
            // An attribute, or a formula of attributes and variables (Arena's Search).
            raw::RawQueueOrder::Lowest(a) | raw::RawQueueOrder::Highest(a) => {
                let lowest = matches!(order.value, raw::RawQueueOrder::Lowest(_));
                // A lone name is an attribute (misspelled, if it isn't one).
                let lone =
                    !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if lone || names.attributes.iter().any(|(n, _)| *n == a.as_str()) {
                    let i = self.attribute(&at(a), names)?;
                    return Some(if lowest {
                        QueueOrder::Lowest(i)
                    } else {
                        QueueOrder::Highest(i)
                    });
                }
                match formula::parse(a, names) {
                    Ok((expr, _)) if draws(&expr) => {
                        self.error(order, format!("the order `{a}` can't draw at random: each part's place in line is worked out once, as it joins"));
                        None
                    }
                    Ok((expr, _)) if expr.any(&mut |x| matches!(x, Expr::Reading(_))) => {
                        self.error(order, format!("the order `{a}` can't read the objects' state (`.parts`, `.busy`...): parts are put in order by values that stay the same while they wait"));
                        None
                    }
                    Ok((expr, _)) => Some(if lowest {
                        QueueOrder::LowestOf(expr)
                    } else {
                        QueueOrder::HighestOf(expr)
                    }),
                    Err(message) => {
                        self.error(
                            order,
                            format!("the order `{a}` is an attribute or a formula: {message}"),
                        );
                        None
                    }
                }
            }
            raw::RawQueueOrder::ByType(types) => {
                // Types not listed come after those listed.
                let mut rank = vec![types.len(); names.entities.len()];
                let mut ok = true;
                for (i, t) in types.iter().enumerate() {
                    match names.entities.iter().position(|e| e == t) {
                        Some(e) if rank[e] < types.len() => {
                            self.error(order, format!("`{t}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => rank[e] = i,
                        None => {
                            self.error(
                                order,
                                format!(
                                    "`{t}` isn't a part type (part types: {})",
                                    names.entities.join(", ")
                                ),
                            );
                            ok = false;
                        }
                    }
                }
                ok.then_some(QueueOrder::ByType(rank))
            }
        }
    }

    /// Resource units a server `needs` or `takes`: each a listed resource,
    /// at least 1 and no more than there are.
    fn resource_units(
        &mut self,
        server: &Spanned<String>,
        verb: &str,
        map: &raw::OrderedMap<Spanned<raw::Whole>>,
        objects: &HashMap<&str, Object>,
        raw: &RawModel,
    ) -> Option<Vec<(usize, u32)>> {
        let mut units = Vec::new();
        let mut ok = true;
        for (resource, n) in &map.0 {
            match objects.get(resource.value.as_str()) {
                Some(Object {
                    kind: Kind::Resource,
                    index,
                }) => {
                    let capacity = raw.resources.0[*index].1.capacity.value.max();
                    if n.value.n == 0 {
                        self.error(
                            n,
                            format!(
                                "server `{}` {verb} at least 1 `{}`; remove it if none",
                                server.value, resource.value
                            ),
                        );
                        ok = false;
                    } else if u64::from(n.value.n) > capacity {
                        self.error(
                            n,
                            format!(
                                "server `{}` {verb} {} `{}`, but there are only {capacity}: it could never start",
                                server.value, n.value, resource.value
                            ),
                        );
                        ok = false;
                    }
                    units.push((*index, n.value.n));
                }
                _ => {
                    let known: Vec<String> = raw
                        .resources
                        .0
                        .iter()
                        .map(|(n, _)| format!("`{}`", n.value))
                        .collect();
                    self.error(
                        resource,
                        format!(
                            "server `{}` {verb} `{}`, which isn't listed under `resources` (resources: {})",
                            server.value,
                            resource.value,
                            if known.is_empty() { "none".into() } else { known.join(", ") }
                        ),
                    );
                    ok = false;
                }
            }
        }
        ok.then_some(units)
    }

    /// `sets`: attribute -> formula, each giving what its attribute holds.
    fn sets(
        &mut self,
        raw: &raw::OrderedMap<Spanned<Scalar>>,
        names: &Names,
    ) -> Option<Vec<(SetTarget, Expr)>> {
        let mut sets = Vec::new();
        let mut ok = true;
        for (attribute, value) in &raw.0 {
            let target = if let Some(i) = names
                .attributes
                .iter()
                .position(|(n, _)| *n == attribute.value)
            {
                (SetTarget::Attribute(i), names.attributes[i].1)
            } else if let Some(i) = names.variables.iter().position(|n| *n == attribute.value) {
                (SetTarget::Variable(i), FormulaKind::Number)
            } else {
                let known: Vec<String> = names
                    .attributes
                    .iter()
                    .map(|(n, _)| format!("`{n}`"))
                    .collect();
                let variables: Vec<String> =
                    names.variables.iter().map(|n| format!("`{n}`")).collect();
                let list = |v: Vec<String>| {
                    if v.is_empty() {
                        "none".to_string()
                    } else {
                        v.join(", ")
                    }
                };
                self.error(
                    attribute,
                    if variables.is_empty() {
                        format!(
                            "`{}` isn't listed under `attributes` (attributes: {})",
                            attribute.value,
                            list(known)
                        )
                    } else {
                        format!(
                            "`{}` isn't listed under `attributes` or `variables` (attributes: {}; variables: {})",
                            attribute.value,
                            list(known),
                            list(variables)
                        )
                    },
                );
                ok = false;
                continue;
            };
            let text = match &value.value {
                Scalar::Number(n) => n.to_string(),
                Scalar::Text(t) => t.clone(),
            };
            match formula::parse(&text, names) {
                Ok((expr, kind)) if kind == target.1 => sets.push((target.0, expr)),
                Ok((_, kind)) => {
                    self.error(
                        value,
                        format!(
                            "`{}` holds {}, but `{}` is {}",
                            attribute.value,
                            target.1.describe(),
                            text.trim(),
                            kind.describe()
                        ),
                    );
                    ok = false;
                }
                Err(message) => {
                    self.error(value, message);
                    ok = false;
                }
            }
        }
        ok.then_some(sets)
    }

    /// A sink's `sets`: variables only, since the part leaves the model.
    fn sets_only_variables(
        &mut self,
        name: &Spanned<String>,
        raw: &raw::OrderedMap<Spanned<Scalar>>,
        names: &Names,
    ) -> Option<Vec<(SetTarget, Expr)>> {
        let sets = self.sets(raw, names)?;
        let mut ok = true;
        for ((key, _), (target, _)) in raw.0.iter().zip(&sets) {
            if matches!(target, SetTarget::Attribute(_)) {
                self.error(
                    key,
                    format!(
                        "sink `{}` sets only variables: `{}` is an attribute, and the part leaves the model here",
                        name.value, key.value
                    ),
                );
                ok = false;
            }
        }
        ok.then_some(sets)
    }

    /// The signals an object sends, as indices into the model's signals.
    fn signals_sent(
        &mut self,
        raw: &Option<Spanned<raw::RawNames>>,
        signals: &[String],
    ) -> Vec<usize> {
        let Some(raw) = raw else {
            return Vec::new();
        };
        for name in &raw.value.0 {
            self.check_name(&Spanned {
                value: name.clone(),
                referenced: raw.referenced,
                defined: raw.defined,
            });
        }
        raw.value
            .0
            .iter()
            .map(|n| signals.iter().position(|s| s == n).expect("collected"))
            .collect()
    }

    /// The queues held to go on together (`hold: { match: [...], by }`):
    /// the matches, and the match each matched queue belongs to.
    fn match_groups(
        &mut self,
        raw: &RawModel,
        names: &Names,
    ) -> (Vec<Match>, HashMap<String, usize>) {
        let mut matches = Vec::new();
        let mut matched: HashMap<String, usize> = HashMap::new();
        let queue_index = |n: &str| raw.queues.0.iter().position(|(q, _)| q.value == n);
        for (name, q) in &raw.queues.0 {
            let Some(hold) = &q.hold else { continue };
            let h = &hold.value;
            let Some(others) = &h.matches else {
                if let Some(by) = &h.by {
                    self.error(
                        by,
                        format!("queue `{}`: `by` goes with `match`", name.value),
                    );
                }
                continue;
            };
            if h.signal.is_some() || h.until.is_some() || h.releases.is_some() {
                self.error(hold, format!("queue `{}` holds until matched, or until a signal or a condition: give one of them", name.value));
                continue;
            }
            let mut queues = vec![name.value.clone()];
            let mut ok = true;
            for other in &others.value {
                let problem = if queues.contains(other) {
                    Some(format!("`{other}` is listed twice, or is the queue itself"))
                } else if queue_index(other).is_none() {
                    Some(format!(
                        "`{other}` isn't a queue: a match holds queues, whose parts wait"
                    ))
                } else if raw
                    .queues
                    .0
                    .iter()
                    .any(|(n, q)| n.value == *other && q.hold.is_some())
                {
                    Some(format!(
                        "queue `{other}` has a hold of its own: list it in one queue's `match`, and leave its own `hold` out"
                    ))
                } else {
                    None
                };
                if let Some(p) = problem {
                    self.error(others, format!("queue `{}`'s match: {p}", name.value));
                    ok = false;
                }
                queues.push(other.clone());
            }
            if others.value.is_empty() {
                self.error(others, format!("queue `{}`'s match needs another queue to match with: `match: [other_queue]`", name.value));
                ok = false;
            }
            if let Some(q) = queues.iter().find(|q| matched.contains_key(q.as_str())) {
                self.error(others, format!("queue `{q}` is already in another match"));
                ok = false;
            }
            let by = match &h.by {
                None => Some(None),
                Some(b) => match self.attribute(b, names) {
                    // Two parts almost never get somewhere at the same microsecond.
                    Some(a) if names.attributes[a].1 == FormulaKind::Time => {
                        self.error(
                            b,
                            format!(
                                "queue `{}` can't match by `{}`: it holds a time, and two parts almost never have the same time to the microsecond, so none would ever go on. Match by a number they share, like an order number",
                                name.value, b.value
                            ),
                        );
                        None
                    }
                    a => a.map(Some),
                },
            };
            let (true, Some(by)) = (ok, by) else { continue };
            let m = matches.len();
            for q in &queues {
                matched.insert(q.clone(), m);
            }
            matches.push(Match {
                queues: queues
                    .iter()
                    .map(|q| raw.conveyors.0.len() + queue_index(q).expect("checked"))
                    .collect(),
                by,
            });
        }
        (matches, matched)
    }

    /// A queue's `hold`: until a signal, or until a condition (on the
    /// variables, the clock and the part at the front).
    fn hold(
        &mut self,
        name: &Spanned<String>,
        raw: &Spanned<raw::RawHold>,
        signals: &[String],
        names: &Names,
    ) -> Option<Hold> {
        let h = &raw.value;
        match (&h.signal, &h.until) {
            (Some(signal), None) => {
                let Some(index) = signals.iter().position(|s| *s == signal.value) else {
                    self.error(
                        signal,
                        format!(
                            "no object sends the signal `{}` that queue `{}` holds for: add `signals: {}` to the server, source or sink whose parts should let them go",
                            signal.value, name.value, signal.value
                        ),
                    );
                    return None;
                };
                let releases = match &h.releases {
                    None => None,
                    Some(r) => match &r.value {
                        raw::RawReleases::Count(n) if *n >= 1 => Some(*n),
                        raw::RawReleases::Word(w) if w == "all" => None,
                        _ => {
                            self.error(
                                r,
                                "`releases` is how many parts each signal lets go: a whole number of at least 1, or `all`".into(),
                            );
                            return None;
                        }
                    },
                };
                Some(Hold::Signal {
                    signal: index,
                    releases,
                })
            }
            (None, Some(until)) => {
                if let Some(r) = &h.releases {
                    self.error(r, "`releases` goes with `signal`, not with `until`".into());
                    return None;
                }
                match formula::parse(&until.value, names) {
                    Ok((expr, formula::Kind::Truth)) if !draws(&expr) => {
                        Some(Hold::Condition(expr))
                    }
                    Ok((_, formula::Kind::Truth)) => {
                        self.error(
                            until,
                            format!(
                                "queue `{}` holds until a condition, which can't draw at random: it's checked again and again",
                                name.value
                            ),
                        );
                        None
                    }
                    Ok((_, kind)) => {
                        self.error(
                            until,
                            format!(
                                "queue `{}` holds until a condition, like `free > 0`, not {}",
                                name.value,
                                kind.describe()
                            ),
                        );
                        None
                    }

                    Err(message) => {
                        self.error(until, message);
                        None
                    }
                }
            }
            _ => {
                self.error(
                    raw,
                    format!(
                        "queue `{}` holds until a signal (`hold: {{ signal: ready }}`) or a condition (`hold: {{ until: \"free > 0\" }}`): give one of them",
                        name.value
                    ),
                );
                None
            }
        }
    }

    fn distribution(&mut self, value: &Spanned<Scalar>) -> Option<Distribution> {
        self.distribution_at(value, &value.value, "")
    }

    /// A distribution, with errors reported at `at` (prefixed with `what`).
    fn distribution_at<T>(
        &mut self,
        at: &Spanned<T>,
        value: &Scalar,
        what: &str,
    ) -> Option<Distribution> {
        let result = match value {
            Scalar::Number(n) => {
                convert_number(*n, Dimension::Time, &self.defaults).and_then(constant)
            }
            // A bare name: one of the model's distributions. A distribution written
            // out always has parentheses or a number, so a name can't be one.
            Scalar::Text(t) if is_name(t.trim()) => match self.named.get(t.trim()) {
                Some(Some(d)) => Ok(d.clone()),
                Some(None) => return None,
                // A variable alone: its starting value, a constant time.
                None if self.constants.contains_key(t.trim()) => self
                    .with_variables(t)
                    .and_then(|t| parse_time_distribution_with(&t, &self.defaults, self.data)),
                None => Err(if self.named.is_empty() {
                    format!(
                        "`{}` isn't a distribution: write one such as \"exponential(4 min)\", or define `{}` under `distributions:`",
                        t.trim(),
                        t.trim()
                    )
                } else {
                    let mut names: Vec<&str> = self.named.keys().map(String::as_str).collect();
                    names.sort_unstable();
                    format!(
                        "no distribution `{}` (the model has: {})",
                        t.trim(),
                        names.join(", ")
                    )
                }),
            },
            Scalar::Text(t) => self
                .with_variables(t)
                .and_then(|t| parse_time_distribution_with(&t, &self.defaults, self.data)),
        };
        result
            .map_err(|message| self.error(at, format!("{what}{message}")))
            .ok()
    }

    /// A distribution's text with the variables written where a number goes
    /// replaced by their starting values (#314): `exponential(gap min)` with
    /// `gap: 4` is `exponential(4 min)`. Only at the start of the text or of
    /// an argument, so units and the distribution's name are never read as
    /// variables.
    fn with_variables(&self, text: &str) -> Result<String, String> {
        // Lists (`empirical`, `discrete`) name files and columns: left as written.
        let lists = ["empirical", "discrete"];
        let name = text.trim().split('(').next().unwrap_or("").trim();
        if self.constants.is_empty() || lists.contains(&name) {
            return Ok(text.to_string());
        }
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        let mut value_starts = true;
        while i < chars.len() {
            let c = chars[i];
            if value_starts && (c.is_ascii_alphabetic() || c == '_') {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let next = chars[i..].iter().find(|c| !c.is_whitespace());
                // A distribution's name or a parameter's: not a value.
                let is_value = !matches!(next, Some('(' | ':'));
                match self.constants.get(&word) {
                    Some(Ok(v)) if is_value => out.push_str(&format!("{v}")),
                    Some(Err(object)) if is_value => {
                        return Err(format!(
                            "`{word}` is changed by the `sets` of `{object}`, so a distribution can't read it: a distribution's numbers are fixed when the model loads, from the variables' starting values"
                        ));
                    }
                    _ => out.push_str(&word),
                }
                value_starts = false;
                continue;
            }
            if !c.is_whitespace() {
                value_starts = matches!(c, '(' | ',' | ':');
            }
            out.push(c);
            i += 1;
        }
        Ok(out)
    }

    /// What a server does with its parts: one at a time, batches or kits.
    /// `max_wait` and `min_batch`: `Some(None)` when there are none, `None` on an error.
    /// How many of a component a kit takes: a whole number from 1, or a
    /// formula giving a plain number, read from the kit's timed part (#316).
    fn kit_count(
        &mut self,
        server: &Spanned<String>,
        part_type: &Spanned<String>,
        count: &Spanned<Scalar>,
        names: &Names,
    ) -> Option<KitCount> {
        match &count.value {
            Scalar::Number(n) if n.fract() == 0.0 && *n >= 1.0 && *n <= u32::MAX as f64 => {
                Some(KitCount::Fixed(*n as u32))
            }
            Scalar::Number(_) => {
                self.error(
                    count,
                    format!("a kit takes a whole number of `{}`, at least 1, or a formula like `cartons`", part_type.value),
                );
                None
            }
            Scalar::Text(text) => match formula::parse(text.trim(), names) {
                Ok((expr, FormulaKind::Number)) => Some(KitCount::Formula(expr)),
                Ok((_, kind)) => {
                    self.error(
                        count,
                        format!(
                            "server `{}` takes `{}` of `{}`, which gives {}: a count is a plain number, like `cartons` or `items / 12` (rounded)",
                            server.value,
                            text.trim(),
                            part_type.value,
                            kind.describe()
                        ),
                    );
                    None
                }
                Err(message) => {
                    self.error(
                        count,
                        format!(
                            "server `{}` takes of `{}`: {message}",
                            server.value, part_type.value
                        ),
                    );
                    None
                }
            },
        }
    }

    fn batch_wait(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawServer,
    ) -> Option<Option<BatchWait>> {
        let Some(max_wait) = &s.max_wait else {
            if let Some(min) = &s.min_batch {
                self.error(
                    min,
                    "`min_batch` goes with `max_wait`: the fewest parts a batch starts with once it has waited that long".to_string(),
                );
                return None;
            }
            return Some(None);
        };
        let Some(batch) = &s.batch else {
            self.error(
                max_wait,
                format!(
                    "`max_wait` goes with `batch`: server `{}` doesn't collect batches",
                    name.value
                ),
            );
            return None;
        };
        let max_wait = self.duration(max_wait, true, "`max_wait`")?;
        let min = match &s.min_batch {
            None => 1,
            Some(min) if min.value.n == 0 || min.value.n > batch.value.n => {
                self.error(
                    min,
                    format!(
                        "`min_batch` is from 1 to the batch ({}): the fewest parts it starts with",
                        batch.value
                    ),
                );
                return None;
            }
            Some(min) => min.value.n,
        };
        Some(Some(BatchWait { max_wait, min }))
    }

    fn server_kind(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawServer,
        types: &Types,
        names: &Names,
    ) -> Option<ServerKind> {
        match (&s.batch, &s.assembles, &s.makes) {
            (Some(batch), Some(_), _) => {
                self.error(
                    batch,
                    format!("server `{}` can batch or assemble, not both", name.value),
                );
                None
            }
            (Some(batch), None, makes) => {
                if let Some(makes) = makes {
                    self.error(makes, "`makes` goes with `assembles`".to_string());
                    return None;
                }
                if batch.value.n == 0 {
                    self.error(
                        batch,
                        format!("server `{}` needs a batch of at least 1", name.value),
                    );
                    return None;
                }
                Some(ServerKind::Batch(batch.value.n))
            }
            (None, Some(assembles), makes) => {
                let recipe = match &assembles.value {
                    raw::RawAssembles::Recipe(recipe) => Some(recipe),
                    raw::RawAssembles::Word(w) if w == "group" => None,
                    raw::RawAssembles::Word(w) => {
                        self.error(
                            assembles,
                            format!("`assembles` is a kit, like `{{ frame: 1, wheel: 2 }}`, or `group` (the parts one split made), got `{w}`"),
                        );
                        return None;
                    }
                };
                let Some(makes) = makes else {
                    self.error(
                        name,
                        format!(
                            "server `{}` assembles parts; add `makes:` with the part type it makes",
                            name.value
                        ),
                    );
                    return None;
                };
                let what = format!("server `{}` makes", name.value);
                let made = self.part_type(makes, &makes.value, types, &what);
                let mut out = Vec::new();
                let mut ok = true;
                let by_group = recipe.is_none();
                // A group's kit is whatever its split made.
                if let Some(t) = s.keeps_clock_of.as_ref().filter(|_| by_group) {
                    let what = format!("server `{}` keeps the clock of", name.value);
                    let clock_of = self.part_type(t, &t.value, types, &what);
                    let makes = made?;
                    return clock_of.map(|e| ServerKind::Assembly {
                        recipe: Vec::new(),
                        makes,
                        clock_of: Some(e),
                        by_group,
                    });
                }
                if by_group {
                    return made.map(|makes| ServerKind::Assembly {
                        recipe: Vec::new(),
                        makes,
                        clock_of: None,
                        by_group,
                    });
                }
                let recipe = recipe.expect("not a group");
                for (part_type, count) in &recipe.0 {
                    let what = format!("server `{}` assembles", name.value);
                    let e = self.part_type(part_type, &part_type.value, types, &what);
                    let count = self.kit_count(name, part_type, count, names);
                    match (e, count) {
                        (Some(e), Some(count)) => out.push((e, count)),
                        _ => ok = false,
                    }
                }
                if recipe.0.is_empty() {
                    self.error(name, format!("server `{}` assembles nothing", name.value));
                    ok = false;
                }
                let clock_of = match &s.keeps_clock_of {
                    None => None,
                    Some(t) => {
                        let what = format!("server `{}` keeps the clock of", name.value);
                        match self.part_type(t, &t.value, types, &what) {
                            Some(e) if out.iter().any(|&(c, _)| c == e) => Some(e),
                            Some(_) => {
                                self.error(t, format!("`keeps_clock_of` names a part type in the kit, and `{}` isn't", t.value));
                                ok = false;
                                None
                            }
                            None => {
                                ok = false;
                                None
                            }
                        }
                    }
                };
                // A count from a formula reads the part the kit is timed from,
                // so the kit takes exactly one of those, collected first.
                let formula = ok
                    .then(|| {
                        recipe
                            .0
                            .iter()
                            .zip(&out)
                            .find(|(_, (_, c))| c.fixed().is_none())
                    })
                    .flatten();
                if let Some(((t, _), _)) = formula {
                    let lead = clock_of.and_then(|e| out.iter().find(|(c, _)| *c == e));
                    let clock = s.keeps_clock_of.as_ref().map_or("", |k| k.value.as_str());
                    match lead {
                        Some((_, KitCount::Fixed(1))) => {}
                        Some(_) => {
                            self.error(
                                t,
                                format!("server `{}` works out how many `{}` a kit takes from its `{clock}`, so the kit takes exactly 1 `{clock}`", name.value, t.value),
                            );
                            ok = false;
                        }
                        None => {
                            self.error(
                                t,
                                format!("server `{}` works out how many `{}` a kit takes from a formula, which reads the part the kit is timed from: add `keeps_clock_of:` with that part type (the order, say)", name.value, t.value),
                            );
                            ok = false;
                        }
                    }
                }
                let makes = made?;
                ok.then_some(ServerKind::Assembly {
                    recipe: out,
                    makes,
                    clock_of,
                    by_group: false,
                })
            }
            (None, None, Some(makes)) => {
                self.error(makes, "`makes` goes with `assembles`".to_string());
                None
            }
            (None, None, None) => {
                if let Some(t) = &s.keeps_clock_of {
                    self.error(t, "`keeps_clock_of` goes with `assembles`".to_string());
                    return None;
                }
                Some(ServerKind::Single)
            }
        }
    }

    /// An optional `schedule:` reference: `Some(None)` when absent,
    /// `Some(Some(i))` when known, `None` (an error) when unknown.
    /// How a resource's units walk (`walks:`): the servers that need it and
    /// its home need a distance between each pair, from `distances` or
    /// `distance`.
    fn walks(
        &mut self,
        raw: &RawModel,
        name: &Spanned<String>,
        w: &Spanned<raw::RawWalks>,
    ) -> Option<Walks> {
        let w_ = &w.value;
        let servers: Vec<&str> = raw
            .servers
            .0
            .iter()
            .map(|(n, _)| n.value.as_str())
            .collect();
        let speed = self.positive_quantity(&w_.speed, Dimension::Speed, "a walking speed");
        let home = servers.iter().position(|s| *s == w_.home.value);
        if home.is_none() {
            self.error(
                &w_.home,
                format!(
                    "`home` is the server `{}`'s units start at, and `{}` isn't a server",
                    name.value, w_.home.value
                ),
            );
        }
        // Resources parts carry go with the parts, not on foot.
        let carried = raw
            .servers
            .0
            .iter()
            .any(|(_, s)| s.takes.0.iter().any(|(n, _)| n.value == name.value));
        if carried {
            self.error(
                w,
                format!(
                    "`{}` is carried by parts (`takes`), so its units don't walk on their own",
                    name.value
                ),
            );
        }
        let default = match &w_.distance {
            None => None,
            Some(d) => self.quantity(d, Dimension::Length).filter(|d| *d >= 0.0),
        };
        let n = servers.len();
        let mut distances = vec![vec![f64::NAN; n]; n];
        for (i, row) in distances.iter_mut().enumerate() {
            row[i] = 0.0;
        }
        let mut ok = speed.is_some() && home.is_some() && !carried;
        for (a, row) in &w_.distances.0 {
            let Some(i) = servers.iter().position(|s| *s == a.value) else {
                self.error(
                    a,
                    format!(
                        "`distances` are between servers, and `{}` isn't one",
                        a.value
                    ),
                );
                ok = false;
                continue;
            };
            for (b, d) in &row.0 {
                let Some(j) = servers.iter().position(|s| *s == b.value) else {
                    self.error(
                        b,
                        format!(
                            "`distances` are between servers, and `{}` isn't one",
                            b.value
                        ),
                    );
                    ok = false;
                    continue;
                };
                match self.quantity(d, Dimension::Length) {
                    Some(m) if m >= 0.0 => {
                        distances[i][j] = m;
                        distances[j][i] = m;
                    }
                    Some(_) => {
                        self.error(d, "a distance can't be negative".to_string());
                        ok = false;
                    }
                    None => ok = false,
                }
            }
        }
        // Where the units go: the servers that need them, and home.
        let mut places: Vec<usize> = raw
            .servers
            .0
            .iter()
            .enumerate()
            .filter(|(_, (_, s))| s.needs.0.iter().any(|(r, _)| r.value == name.value))
            .map(|(i, _)| i)
            .collect();
        if let Some(h) = home
            && !places.contains(&h)
        {
            places.push(h);
        }
        let mut missing = Vec::new();
        for (x, &i) in places.iter().enumerate() {
            for &j in &places[x + 1..] {
                if distances[i][j].is_nan() {
                    match default {
                        Some(d) => {
                            distances[i][j] = d;
                            distances[j][i] = d;
                        }
                        None => missing.push(format!("{} and {}", servers[i], servers[j])),
                    }
                }
            }
        }
        if !missing.is_empty() {
            self.error(
                w,
                format!(
                    "`{}` walks, and has no distance between {}: list them under `distances`, or give a `distance` for the rest",
                    name.value,
                    missing.join(", ")
                ),
            );
            ok = false;
        }
        // Pairs no unit walks between can stay unknown.
        ok.then(|| Walks {
            speed: speed.expect("checked"),
            home: home.expect("checked"),
            distances,
        })
    }

    /// A table's `rows` (#314): a file's cells replaced, and rows it lacks
    /// added. Says whether they were all right.
    fn table_cells(
        &mut self,
        table: &Spanned<String>,
        rows: &Spanned<raw::OrderedMap<raw::OrderedMap<Spanned<raw::Plain>>>>,
        text: &mut TableText,
        key_column: usize,
        by_type: bool,
        entities: &[&str],
    ) -> bool {
        let mut ok = true;
        if rows.value.0.is_empty() {
            self.error(
                rows,
                format!(
                    "table `{}`'s `rows` are empty: a row is its key and its values, like `oak: {{ cut_time: 6 }}`",
                    table.value
                ),
            );
            return false;
        }
        for (key, cells) in &rows.value.0 {
            let number = key
                .value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|k| k.is_finite());
            if by_type && !entities.contains(&key.value.as_str()) {
                self.error(
                    key,
                    format!(
                        "table `{}` has a row for `{}`, which isn't one of the model's part types",
                        table.value, key.value
                    ),
                );
                ok = false;
                continue;
            }
            if !by_type && number.is_none() {
                self.error(
                    key,
                    format!(
                        "table `{}`: rows are found by an attribute, so their keys are numbers, not `{}`",
                        table.value, key.value
                    ),
                );
                ok = false;
                continue;
            }
            let found = text.rows.iter().position(|row| {
                let field = row.get(key_column).map_or("", |f| f.as_str());
                if by_type {
                    field == key.value
                } else {
                    text.number(field) == number
                }
            });
            let row = found.unwrap_or_else(|| {
                let mut row = vec![String::new(); text.header.len()];
                row[key_column] = key.value.clone();
                text.rows.push(row);
                text.rows.len() - 1
            });
            for (column, cell) in &cells.0 {
                let Some(c) = (0..text.header.len())
                    .find(|&c| c != key_column && column_name(&text.header[c]).0 == column.value)
                else {
                    self.error(
                        column,
                        format!(
                            "table `{}` has no column `{}` (columns: {})",
                            table.value,
                            column.value,
                            shown(&text.header)
                        ),
                    );
                    ok = false;
                    continue;
                };
                if text.rows[row].len() <= c {
                    text.rows[row].resize(c + 1, String::new());
                }
                text.rows[row][c] = cell.value.n.to_string();
            }
            // A row the file lacks has to be whole.
            for (c, header) in text.header.iter().enumerate() {
                if found.is_none() && c != key_column && text.rows[row][c].is_empty() {
                    self.error(
                        key,
                        format!(
                            "table `{}`: the row for `{}` needs a value for `{}`",
                            table.value,
                            key.value,
                            column_name(header).0
                        ),
                    );
                    ok = false;
                }
            }
        }
        ok
    }

    /// The model's tables (`tables:`), read from their files or written in it. A table with an
    /// error is left out, so formulas naming it fail too.
    fn tables(
        &mut self,
        raw: &RawModel,
        entities: &[&str],
        attributes: &[(&str, FormulaKind)],
        variables: &[&str],
    ) -> Vec<formula::Table> {
        let mut out = Vec::new();
        for (name, t) in &raw.tables.0 {
            self.check_name(name);
            if let Some(message) = formula::reserved(&name.value) {
                self.error(name, message.replace("an attribute's", "a table's"));
                continue;
            }
            if attributes.iter().any(|(a, _)| *a == name.value)
                || variables.contains(&name.value.as_str())
            {
                self.error(
                    name,
                    format!("`{}` is already an attribute or a variable; a table needs a name of its own", name.value),
                );
                continue;
            }
            // Mistakes in the file are reported where it's named.
            let at = t.file.as_ref().unwrap_or(name);
            let mut text = match &t.file {
                Some(file) => match read_table(self.data, &file.value) {
                    Ok(text) => text,
                    Err(message) => {
                        self.error(file, message);
                        continue;
                    }
                },
                None => match &t.rows {
                    Some(rows) => written_table(rows),
                    None => {
                        self.error(
                            name,
                            format!(
                                "table `{}` needs `file` and `key`, or its `rows` written here",
                                name.value
                            ),
                        );
                        continue;
                    }
                },
            };
            let label = match &t.file {
                Some(file) => file.value.clone(),
                None => format!("table `{}`", name.value),
            };
            let file = &label;
            let key_column = match (&t.file, &t.key) {
                // Written in the model: the keys are the rows' names.
                (None, None) => 0,
                (None, Some(key)) => {
                    self.error(
                        key,
                        "`key` names the file's column with the keys: a table without a `file` has them as the names of its `rows`".to_string(),
                    );
                    continue;
                }
                (Some(at), None) => {
                    self.error(
                        at,
                        format!(
                            "table `{}` needs `key`: the column that names each row's part type, or holds its key (columns: {})",
                            name.value,
                            shown(&text.header)
                        ),
                    );
                    continue;
                }
                (Some(_), Some(key)) => {
                    let found = text
                        .header
                        .iter()
                        .position(|h| column_name(h).0 == key.value);
                    let Some(column) = found else {
                        self.error(
                            key,
                            format!(
                                "{file} has no column `{}` (columns: {})",
                                key.value,
                                shown(&text.header)
                            ),
                        );
                        continue;
                    };
                    column
                }
            };
            if let Some(rows) = &t.rows
                && !self.table_cells(name, rows, &mut text, key_column, t.by.is_none(), entities)
            {
                continue;
            }
            // Each value column's name and unit: `cut_time [min]`, or `units`.
            let units = t.units.as_ref().map(|u| &u.value.0);
            let mut columns = Vec::new();
            let mut ok = true;
            for (i, header) in text.header.iter().enumerate() {
                if i == key_column {
                    continue;
                }
                let (column, unit) = column_name(header);
                let unit = units
                    .and_then(|u| {
                        u.iter()
                            .find(|(c, _)| c.value == column)
                            .map(|(_, u)| u.as_str())
                    })
                    .or(unit);
                let scale = match unit {
                    None => None,
                    Some(u) => match parse_quantity(
                        &format!("1 {u}"),
                        Dimension::Time,
                        &DefaultUnits::default(),
                    ) {
                        Ok(s) => Some(s),
                        Err(_) => {
                            self.error(
                                at,
                                format!("{file}: the unit of `{column}` is `{u}`, and a table's units are times: s, min, h or d"),
                            );
                            ok = false;
                            continue;
                        }
                    },
                };
                columns.push((i, column.to_string(), scale));
            }
            if let Some(u) = units {
                for (c, _) in u {
                    if !columns.iter().any(|(_, n, _)| *n == c.value) {
                        self.error(
                            c,
                            format!(
                                "`units` names `{}`, and {file} has no such value column",
                                c.value
                            ),
                        );
                        ok = false;
                    }
                }
            }
            // The rows' keys: part types, or numbers for an attribute.
            let key = match &t.by {
                None => None,
                Some(by) => match attributes.iter().position(|(a, _)| *a == by.value) {
                    Some(i) if attributes[i].1 == FormulaKind::Number => Some(i),
                    Some(_) => {
                        self.error(
                            by,
                            format!(
                                "`by` names a plain-number attribute, and `{}` holds a time",
                                by.value
                            ),
                        );
                        ok = false;
                        None
                    }
                    None => {
                        self.error(
                            by,
                            format!("`by` names an attribute, and there's no `{}`", by.value),
                        );
                        ok = false;
                        None
                    }
                },
            };
            let mut rows: Vec<(f64, usize)> = Vec::new(); // (key, row)
            for (r, row) in text.rows.iter().enumerate() {
                let field = row.get(key_column).map_or("", |f| f.as_str());
                let line = r + 2;
                match key {
                    None => {
                        // Rows for part types the model doesn't have are skipped.
                        if let Some(e) = entities.iter().position(|e| *e == field) {
                            if rows.iter().any(|(k, _)| *k == e as f64) {
                                self.error(
                                    at,
                                    format!(
                                        "{file}, row {line}: part type `{field}` has a row already"
                                    ),
                                );
                                ok = false;
                            }
                            rows.push((e as f64, r));
                        }
                    }
                    Some(_) => match text.number(field) {
                        Some(k) => {
                            if rows.iter().any(|(x, _)| *x == k) {
                                self.error(
                                    at,
                                    format!("{file}, row {line}: key {k} has a row already"),
                                );
                                ok = false;
                            }
                            rows.push((k, r));
                        }
                        None => {
                            self.error(
                                at,
                                format!("{file}, row {line}: the key `{field}` isn't a number"),
                            );
                            ok = false;
                        }
                    },
                }
            }
            if key.is_some() && rows.is_empty() {
                self.error(at, format!("{file} has no rows"));
                ok = false;
            }
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut values_of = Vec::new();
            for (i, column, scale) in &columns {
                let mut values = Vec::with_capacity(rows.len());
                for &(_, r) in &rows {
                    let field = text.rows[r].get(*i).map_or("", |f| f.as_str());
                    match text.number(field) {
                        Some(v) => values.push(v * scale.unwrap_or(1.0)),
                        None => {
                            self.error(
                                at,
                                format!(
                                    "{file}, row {}: `{field}` in `{column}` isn't a number",
                                    r + 2
                                ),
                            );
                            ok = false;
                            break;
                        }
                    }
                }
                values_of.push(values);
            }
            if !ok {
                continue;
            }
            let (lookup, missing) = match key {
                None => (
                    LookupKey::Type,
                    entities
                        .iter()
                        .enumerate()
                        .filter(|(e, _)| !rows.iter().any(|(k, _)| *k == *e as f64))
                        .map(|(_, n)| n.to_string())
                        .collect(),
                ),
                Some(index) => (
                    LookupKey::Attribute {
                        index,
                        keys: rows.iter().map(|(k, _)| *k).collect(),
                    },
                    Vec::new(),
                ),
            };
            let columns = columns
                .iter()
                .zip(values_of)
                .map(|((_, column, scale), values)| {
                    let kind = if scale.is_some() {
                        FormulaKind::Time
                    } else {
                        FormulaKind::Number
                    };
                    // By part type: one value per type, NaN for those without a row.
                    let values: Vec<f64> = match key {
                        None => (0..entities.len())
                            .map(|e| {
                                rows.iter()
                                    .position(|(k, _)| *k == e as f64)
                                    .map_or(f64::NAN, |at| values[at])
                            })
                            .collect(),
                        Some(_) => values,
                    };
                    (column.clone(), kind, values.into())
                })
                .collect();
            out.push(formula::Table {
                name: name.value.clone(),
                key: lookup,
                columns,
                missing,
            });
        }
        out
    }

    /// A server's or a fleet's failures; `None` after an error. Only servers
    /// (`server` given, with what resolves resources) count parts, hold
    /// resources for repairs, or scrap.
    fn failures(
        &mut self,
        owner: &str,
        list: &[raw::RawFailure],
        server: Option<(&Spanned<String>, &HashMap<&str, Object>, &RawModel)>,
    ) -> Option<Vec<Failure>> {
        let parts_allowed = server.is_some();
        let mut failures = Vec::new();
        let mut ok = true;
        for (j, f) in list.iter().enumerate() {
            self.check_name(&f.name);
            if list[..j].iter().any(|g| g.name.value == f.name.value) {
                self.error(
                    &f.name,
                    format!("{owner} has two failures named `{}`", f.name.value),
                );
            }
            let uptime = match f.counts {
                raw::FailureClock::Parts if !parts_allowed => {
                    self.error(
                        &f.name,
                        format!(
                            "{owner}'s failures count time (`busy_time` or `clock_time`), not parts"
                        ),
                    );
                    None
                }
                raw::FailureClock::Parts => {
                    let count = match &f.uptime.value {
                        Scalar::Number(n) if n.fract() == 0.0 && *n >= 0.0 => {
                            raw::RawCount::Fixed(*n as u64)
                        }
                        Scalar::Number(n) => raw::RawCount::Text(n.to_string()),
                        Scalar::Text(t) => match t.trim().parse::<u64>() {
                            Ok(n) => raw::RawCount::Fixed(n),
                            Err(_) => raw::RawCount::Text(t.clone()),
                        },
                    };
                    let at = Spanned {
                        value: count,
                        referenced: f.uptime.referenced,
                        defined: f.uptime.defined,
                    };
                    self.count(&at, "a failure's `uptime` in parts")
                        .map(Uptime::Parts)
                }
                _ => self.distribution(&f.uptime).map(Uptime::Time),
            };
            let downtime = self.distribution(&f.downtime);
            let needs = match server {
                _ if f.needs.0.is_empty() => Some(Vec::new()),
                None => {
                    self.error(
                        &f.needs.0[0].0,
                        format!("{owner}'s repairs hold no resources: only a server's failure takes `needs`"),
                    );
                    None
                }
                Some((name, objects, raw)) => {
                    let units =
                        self.resource_units(name, "needs for a repair", &f.needs, objects, raw);
                    // Units that walk have a place; a repair doesn't send them anywhere yet.
                    if let Some(units) = &units
                        && let Some(&(r, _)) = units
                            .iter()
                            .find(|&&(r, _)| raw.resources.0[r].1.walks.is_some())
                    {
                        self.error(
                            &f.needs.0[units.iter().position(|&(x, _)| x == r).expect("found")].0,
                            format!(
                                "resource `{}` walks between servers, and a repair can't send it yet: use a resource that doesn't walk",
                                raw.resources.0[r].0.value
                            ),
                        );
                        None
                    } else {
                        units
                    }
                }
            };
            if server.is_none() && matches!(f.on_failure, raw::OnFailure::Scrap) {
                self.error(
                    &f.name,
                    format!("{owner}'s failures don't scrap: a vehicle's load waits for the repair (`resume` or `restart`)"),
                );
                ok = false;
            }
            match (uptime, downtime, needs) {
                (Some(uptime), Some(downtime), Some(needs)) => failures.push(Failure {
                    name: f.name.value.clone(),
                    uptime,
                    downtime,
                    clock: match f.counts {
                        raw::FailureClock::BusyTime => FailureClock::BusyTime,
                        raw::FailureClock::ClockTime => FailureClock::ClockTime,
                        raw::FailureClock::Parts => FailureClock::Parts,
                    },
                    on_failure: match f.on_failure {
                        raw::OnFailure::Resume => OnFailure::Resume,
                        raw::OnFailure::Restart => OnFailure::Restart,
                        raw::OnFailure::Scrap => OnFailure::Scrap,
                    },
                    needs,
                }),
                _ => ok = false,
            }
        }
        ok.then_some(failures)
    }

    fn schedule_ref(
        &mut self,
        object: &Spanned<String>,
        schedule: &Option<Spanned<String>>,
        names: &[&str],
    ) -> Option<Option<usize>> {
        let Some(schedule) = schedule else {
            return Some(None);
        };
        match names.iter().position(|n| *n == schedule.value) {
            Some(i) => Some(Some(i)),
            None => {
                let known = if names.is_empty() {
                    "none".to_string()
                } else {
                    names
                        .iter()
                        .map(|n| format!("`{n}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                self.error(
                    schedule,
                    format!(
                        "`{}` follows schedule `{}`, which isn't listed under `schedules` (schedules: {known})",
                        object.value, schedule.value
                    ),
                );
                None
            }
        }
    }

    /// A schedule's working periods within the week (see [`Schedule`]).
    fn schedule(
        &mut self,
        name: &Spanned<String>,
        raw: &raw::RawSchedule,
    ) -> Option<Vec<(SimTime, SimTime)>> {
        const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        const DAY: i64 = 24 * 3600 * 1_000_000;
        let week = Schedule::WEEK.as_micros();
        let mut ok = true;
        let days: Vec<usize> = match &raw.days {
            None => (0..7).collect(),
            Some(days) => {
                let mut out = Vec::new();
                for d in &days.value {
                    match DAYS.iter().position(|x| x.eq_ignore_ascii_case(d.trim())) {
                        Some(i) if out.contains(&i) => {
                            self.error(days, format!("`{d}` is listed twice"));
                            ok = false;
                        }
                        Some(i) => out.push(i),
                        None => {
                            self.error(
                                days,
                                format!("`{d}` isn't a day: use mon, tue, wed, thu, fri, sat, sun"),
                            );
                            ok = false;
                        }
                    }
                }
                if days.value.is_empty() {
                    self.error(days, format!("schedule `{}` has no days", name.value));
                    ok = false;
                }
                out
            }
        };
        if raw.shifts.value.is_empty() {
            self.error(
                &raw.shifts,
                format!("schedule `{}` has no shifts", name.value),
            );
            return None;
        }
        let clock = |text: &str, end: bool| -> Option<i64> {
            let (h, m) = text.trim().split_once(':')?;
            let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
            let valid = (0..=59).contains(&m) && (0..24).contains(&h) || (end && h == 24 && m == 0);
            valid.then_some((h * 60 + m) * 60 * 1_000_000)
        };
        let mut periods: Vec<(i64, i64)> = Vec::new();
        for shift in &raw.shifts.value {
            let parsed = shift
                .split_once('-')
                .and_then(|(a, b)| Some((clock(a, false)?, clock(b, true)?)));
            let Some((start, end)) = parsed else {
                self.error(
                    &raw.shifts,
                    format!("`{shift}` isn't a shift: write it like `06:00-14:00`"),
                );
                ok = false;
                continue;
            };
            if start == end {
                self.error(
                    &raw.shifts,
                    format!(
                        "`{shift}` starts and ends at the same time; `00:00-24:00` is a whole day"
                    ),
                );
                ok = false;
                continue;
            }
            for &d in &days {
                let s = d as i64 * DAY + start;
                // Ending at or before its start: the shift ends the next day.
                let e = d as i64 * DAY + end + if end <= start { DAY } else { 0 };
                if e > week {
                    periods.push((s, week));
                    periods.push((0, e - week));
                } else {
                    periods.push((s, e));
                }
            }
        }
        if !ok {
            return None;
        }
        // Sorted, overlapping or touching periods merged.
        periods.sort();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (s, e) in periods {
            match merged.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        Some(
            merged
                .into_iter()
                .map(|(s, e)| (SimTime::from_micros(s), SimTime::from_micros(e)))
                .collect(),
        )
    }

    /// A restocking source: the queue it keeps stocked, when and how much
    /// it orders, and the lead time.
    /// Arrival times replayed from a data file (`arrival_times`), in
    /// seconds from the start of the run, sorted.
    fn arrival_times(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawSource,
        types: &Types,
        attributes: &[(&str, FormulaKind)],
        creates: Option<&[(usize, f64)]>,
    ) -> Option<Replayed> {
        let at = s.arrival_times.as_ref()?;
        let mut ok = true;
        let args = &at.value;
        if args.quantity.is_some()
            && let Some(group) = &s.group
        {
            ok = false;
            self.error(
                group,
                format!(
                    "source `{}` reads each arrival's `quantity` from its file, so it has no `group`",
                    name.value
                ),
            );
        }
        for (field, present) in [
            (
                "interarrival",
                s.interarrival.as_ref().map(|v| (v.referenced, v.defined)),
            ),
            (
                "arrivals_per_hour",
                s.arrivals_per_hour
                    .as_ref()
                    .map(|v| (v.referenced, v.defined)),
            ),
            (
                "schedule",
                s.schedule.as_ref().map(|v| (v.referenced, v.defined)),
            ),
        ] {
            if let Some((referenced, defined)) = present {
                ok = false;
                self.error(
                    &Spanned { value: (), referenced, defined },
                    format!(
                        "source `{}` replays `arrival_times`, so it can't also have `{field}`: the file already says when parts come",
                        name.value
                    ),
                );
            }
        }
        if args.kind.is_some() || args.quantity.is_some() || !args.attributes.0.is_empty() {
            let rows = self.replay_rows(name, at, types, attributes, creates?);
            return rows.filter(|_| ok).map(|(t, r)| (t, Some(r)));
        }
        let scale = crate::expr::file_unit("arrival_times", args.unit.as_deref(), &self.defaults);
        let times = scale.and_then(|scale| {
            let mut times: Vec<f64> = read_column(self.data, &args.file, args.column.as_deref())?
                .into_iter()
                .map(|v| v * scale)
                .collect();
            times.sort_by(f64::total_cmp);
            Ok(times)
        });
        match times {
            Ok(times) if ok => Some((times.into(), None)),
            Ok(_) => None,
            Err(message) => {
                self.error(
                    at,
                    format!("`arrival_times` of source `{}`: {message}", name.value),
                );
                None
            }
        }
    }

    /// Replayed arrivals whose file says more than the times (#316): each
    /// row's part type, number of parts and attributes, read as a table
    /// with a header, rows sorted by time.
    fn replay_rows(
        &mut self,
        name: &Spanned<String>,
        at: &Spanned<raw::RawArrivalTimes>,
        types: &Types,
        attributes: &[(&str, FormulaKind)],
        creates: &[(usize, f64)],
    ) -> Option<(std::sync::Arc<[f64]>, std::sync::Arc<ReplayRows>)> {
        let args = &at.value;
        let what = format!("`arrival_times` of source `{}`", name.value);
        let scale =
            match crate::expr::file_unit("arrival_times", args.unit.as_deref(), &self.defaults) {
                Ok(scale) => scale,
                Err(message) => {
                    self.error(at, format!("{what}: {message}"));
                    return None;
                }
            };
        let table = match read_table(self.data, &args.file) {
            Ok(table) => table,
            Err(message) => {
                self.error(at, format!("{what}: {message}"));
                return None;
            }
        };
        let mut problems = Vec::new();
        let column = |c: &str, problems: &mut Vec<String>| {
            let found = table.header.iter().position(|h| h == c);
            if found.is_none() {
                problems.push(format!(
                    "{} has no column `{c}` (it has {})",
                    args.file,
                    table
                        .header
                        .iter()
                        .map(|h| format!("`{h}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            found
        };
        let time_at = match &args.column {
            Some(c) => column(c, &mut problems),
            None => {
                problems.push(
                    "name the column of the times with `column`, as the file has others".into(),
                );
                None
            }
        };
        let type_at = args.kind.as_deref().map(|c| column(c, &mut problems));
        let quantity_at = args.quantity.as_deref().map(|c| column(c, &mut problems));
        let mut attribute_columns = Vec::new();
        for (attribute, c) in &args.attributes.0 {
            match attributes.iter().position(|(a, _)| *a == attribute.value) {
                Some(index) => {
                    let time = matches!(attributes[index].1, FormulaKind::Time);
                    if let Some(i) = column(c, &mut problems) {
                        attribute_columns.push((index, i, time));
                    }
                }
                None => problems.push(format!(
                    "`{}` isn't an attribute: declare it under `attributes`",
                    attribute.value
                )),
            }
        }
        // Each row: its time, then the rest, checked one by one; the first
        // bad row is reported.
        let mut rows: Vec<(f64, usize, u32, Vec<f64>)> = Vec::with_capacity(table.rows.len());
        if problems.is_empty()
            && let Some(time_at) = time_at
        {
            for (n, row) in table.rows.iter().enumerate() {
                let line = n + 2;
                let field = |i: usize| row.get(i).map(String::as_str).unwrap_or("");
                let number = |i: usize| table.number(field(i));
                let row_problem = (|| {
                    let time = number(time_at).filter(|t| *t >= 0.0).ok_or_else(|| {
                        format!(
                            "row {line}'s time `{}` isn't a number, zero or more",
                            field(time_at)
                        )
                    })?;
                    let entity = match type_at.flatten() {
                        None => creates[0].0,
                        Some(i) => match types.index.get(field(i)) {
                            Some(&e) if creates.iter().any(|(c, _)| *c == e) => e,
                            _ => {
                                let made: Vec<String> = creates
                                    .iter()
                                    .map(|(c, _)| format!("`{}`", types.names[*c]))
                                    .collect();
                                return Err(format!(
                                    "row {line}'s type `{}` isn't one the source creates (`creates` lists {})",
                                    field(i),
                                    made.join(", ")
                                ));
                            }
                        },
                    };
                    let quantity = match quantity_at.flatten() {
                        None => 1,
                        Some(i) => number(i)
                            .filter(|q| *q >= 0.0 && q.fract() == 0.0 && *q <= 1e6)
                            .ok_or_else(|| {
                                format!(
                                    "row {line}'s quantity `{}` isn't a whole number of parts",
                                    field(i)
                                )
                            })? as u32,
                    };
                    let mut values = Vec::with_capacity(attribute_columns.len());
                    for &(_, i, time) in &attribute_columns {
                        let v = number(i)
                            .ok_or_else(|| format!("row {line}'s `{}` isn't a number", field(i)))?;
                        values.push(if time { v * scale } else { v });
                    }
                    Ok((time * scale, entity, quantity, values))
                })();
                match row_problem {
                    Ok(r) => rows.push(r),
                    Err(message) => {
                        problems.push(message);
                        break;
                    }
                }
            }
            if rows.is_empty() && problems.is_empty() {
                problems.push(format!("{} has no rows", args.file));
            }
        }
        if !problems.is_empty() {
            for message in problems {
                self.error(at, format!("{what}: {message}"));
            }
            return None;
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let times: Vec<f64> = rows.iter().map(|r| r.0).collect();
        let replay = ReplayRows {
            types: match type_at {
                Some(_) => rows.iter().map(|r| r.1).collect(),
                None => Vec::new(),
            },
            quantities: match quantity_at {
                Some(_) => rows.iter().map(|r| r.2).collect(),
                None => Vec::new(),
            },
            attributes: attribute_columns
                .iter()
                .enumerate()
                .map(|(k, &(a, _, _))| (a, rows.iter().map(|r| r.3[k]).collect()))
                .collect(),
        };
        Some((times.into(), std::sync::Arc::new(replay)))
    }

    fn restock(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawSource,
        raw: &RawModel,
    ) -> Option<Restock> {
        let what = format!(
            "source `{}` restocks a queue, so it can't also have",
            name.value
        );
        for (field, present) in [
            (
                "interarrival",
                s.interarrival.as_ref().map(|v| (v.referenced, v.defined)),
            ),
            (
                "arrivals_per_hour",
                s.arrivals_per_hour
                    .as_ref()
                    .map(|v| (v.referenced, v.defined)),
            ),
            ("group", s.group.as_ref().map(|v| (v.referenced, v.defined))),
            (
                "arrival_times",
                s.arrival_times.as_ref().map(|v| (v.referenced, v.defined)),
            ),
        ] {
            if let Some((referenced, defined)) = present {
                self.error(
                    &Spanned {
                        value: (),
                        referenced,
                        defined,
                    },
                    format!("{what} `{field}`: its orders bring its parts"),
                );
            }
        }
        let queue_name = s.restocks.as_ref().expect("caller checked");
        let queue = match raw
            .queues
            .0
            .iter()
            .position(|(n, _)| n.value == queue_name.value)
        {
            Some(j) => Some(raw.conveyors.0.len() + j),
            None => {
                self.error(
                    queue_name,
                    format!(
                        "`restocks` names a queue, and there's no queue `{}`",
                        queue_name.value
                    ),
                );
                None
            }
        };
        let reorder_point = match &s.reorder_point {
            Some(p) => Some(p.value.n),
            None => {
                self.error(
                    name,
                    format!(
                        "source `{}` needs a `reorder_point`: order when the stock falls to this",
                        name.value
                    ),
                );
                None
            }
        };
        let quantity = match (&s.order, &s.order_up_to) {
            (Some(q), None) if q.value.n >= 1 => Some(OrderQuantity::Fixed(q.value.n)),
            (Some(q), None) => {
                self.error(q, "`order` is at least 1 part".to_string());
                None
            }
            (None, Some(level)) => match reorder_point {
                Some(p) if level.value.n <= p => {
                    self.error(
                        level,
                        format!("`order_up_to` must be above the reorder point ({p})"),
                    );
                    None
                }
                _ => Some(OrderQuantity::UpTo(level.value.n)),
            },
            (Some(q), Some(_)) => {
                self.error(
                    q,
                    "give `order` (a fixed amount) or `order_up_to` (a level), not both"
                        .to_string(),
                );
                None
            }
            (None, None) => {
                self.error(name, format!("source `{}` needs `order` (parts per order) or `order_up_to` (a stock level)", name.value));
                None
            }
        };
        let lead_time = match &s.lead_time {
            Some(t) => self.distribution(t),
            None => {
                self.error(
                    name,
                    format!(
                        "source `{}` needs a `lead_time`: how long an order takes to come",
                        name.value
                    ),
                );
                None
            }
        };
        let review_every = match &s.review_every {
            None => Some(None),
            Some(t) => self
                .positive_quantity(t, Dimension::Time, "review_every")
                .and_then(|secs| self.fixed_time(t, secs, "`review_every`"))
                .map(Some),
        };
        Some(Restock {
            queue: queue?,
            reorder_point: reorder_point?,
            quantity: quantity?,
            lead_time: lead_time?,
            review_every: review_every?,
        })
    }

    /// A whole number of parts (at least 1), fixed or a uniform range.
    fn count(&mut self, at: &Spanned<raw::RawCount>, what: &str) -> Option<Count> {
        self.count_from(at, what, 1)
    }

    /// A count of at least `least` (0 or 1).
    fn count_from(&mut self, at: &Spanned<raw::RawCount>, what: &str, least: u64) -> Option<Count> {
        const MOST: u64 = 100_000;
        let ok = |n: u64| (least..=MOST).contains(&n);
        match &at.value {
            raw::RawCount::Fixed(n) if ok(*n) => Some(Count::Fixed(*n as u32)),
            raw::RawCount::Range { min, max } if ok(*min) && ok(*max) && min <= max => {
                Some(Count::Uniform {
                    min: *min as u32,
                    max: *max as u32,
                })
            }
            raw::RawCount::Text(text) => {
                let parsed = text
                    .trim()
                    .strip_prefix("discrete(")
                    .and_then(|rest| rest.trim_end().strip_suffix(')'))
                    .ok_or_else(|| {
                        format!("{what} is a whole number, `{{ min, max }}` or `discrete(1: 30%, 2: 70%)`, got `{text}`")
                    })
                    .and_then(|inner| {
                        if let Some(args) = FileArgs::parse("discrete", inner) {
                            let args = args?;
                            let values = read_column(self.data, &args.file, args.column.as_deref())?;
                            if let Some(v) = values.iter().find(|v| v.fract() != 0.0 || !ok(**v as u64)) {
                                return Err(format!(
                                    "the values in {what} are whole numbers from {least} to {MOST}, and {} has {v}",
                                    args.file
                                ));
                            }
                            let (values, cumulative) = frequencies(&values);
                            return Ok((values.iter().map(|v| *v as u32).collect(), cumulative));
                        }
                        crate::expr::discrete_items("discrete", inner, |v| {
                            v.parse::<u64>().ok().filter(|n| ok(*n)).map(|n| n as u32).ok_or_else(|| {
                                format!("the values in {what} are whole numbers from {least} to {MOST}, got `{v}`")
                            })
                        })
                    });
                match parsed {
                    Ok((values, cumulative)) => Some(Count::Discrete {
                        values: values.into(),
                        cumulative: cumulative.into(),
                    }),
                    Err(message) => {
                        self.error(at, message);
                        None
                    }
                }
            }
            _ => {
                self.error(
                    at,
                    format!("{what} is a whole number from {least} to {MOST}, `{{ min, max }}` with min ≤ max, or `discrete(..)`"),
                );
                None
            }
        }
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

    /// What a source creates: (type, share) pairs, shares summing to 1.
    fn creates(
        &mut self,
        source: &Spanned<String>,
        creates: &Spanned<raw::RawCreates>,
        types: &Types,
    ) -> Option<Vec<(usize, f64)>> {
        let what = format!("source `{}` creates", source.value);
        match &creates.value {
            raw::RawCreates::One(name) => {
                Some(vec![(self.part_type(creates, name, types, &what)?, 1.0)])
            }
            raw::RawCreates::List(names) => {
                if names.is_empty() {
                    self.error(
                        creates,
                        format!("source `{}` creates nothing", source.value),
                    );
                    return None;
                }
                let share = 1.0 / names.len() as f64;
                let mut out = Vec::new();
                let mut ok = true;
                for name in names {
                    match self.part_type(creates, name, types, &what) {
                        Some(e) if out.iter().any(|&(f, _)| f == e) => {
                            self.error(creates, format!("`{name}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => out.push((e, share)),
                        None => ok = false,
                    }
                }
                ok.then_some(out)
            }
            raw::RawCreates::Mix(mix) => {
                let mut out = Vec::new();
                let mut ok = true;
                for (name, share) in mix {
                    match self.part_type(creates, name, types, &what) {
                        Some(e) if out.iter().any(|&(f, _)| f == e) => {
                            self.error(creates, format!("`{name}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => out.push((e, share.n)),
                        None => ok = false,
                    }
                    if !(share.is_finite() && share.n > 0.0) {
                        self.error(
                            creates,
                            format!("the share of `{name}` must be greater than zero"),
                        );
                        ok = false;
                    }
                }
                if mix.is_empty() {
                    self.error(
                        creates,
                        format!("source `{}` creates nothing", source.value),
                    );
                    return None;
                }
                let sum: f64 = out.iter().map(|(_, s)| s).sum();
                if ok && (sum - 1.0).abs() > 1e-6 {
                    self.error(
                        creates,
                        format!(
                            "the shares of the part types source `{}` creates add up to {sum}, not 1",
                            source.value
                        ),
                    );
                    ok = false;
                }
                ok.then_some(out)
            }
        }
    }

    /// A time distribution, the same for every part type or given per type.
    /// A changeover: one time for any change of part type, or a time per
    /// change written `from->to` (other changes take none).
    fn changeover(
        &mut self,
        server: &Spanned<String>,
        value: &Spanned<raw::RawPerType>,
        types: &Types,
    ) -> Option<Changeover> {
        match &value.value {
            raw::RawPerType::Same(v) => Some(Changeover::Any(self.distribution_at(value, v, "")?)),
            raw::RawPerType::ByType(map) => {
                let n = types.names.len();
                let mut pairs = vec![vec![None; n]; n];
                let mut ok = true;
                let what = format!("server `{}` has a changeover", server.value);
                for (key, v) in map {
                    let Some((from, to)) = key.split_once("->") else {
                        self.error(value, format!("`{key}` isn't a change of part type: write it like `standard->premium`"));
                        ok = false;
                        continue;
                    };
                    let from = self.part_type(value, from.trim(), types, &format!("{what} from"));
                    let to = self.part_type(value, to.trim(), types, &format!("{what} to"));
                    let d = self.distribution_at(value, v, &format!("`{key}`: "));
                    match (from, to, d) {
                        (Some(f), Some(t), Some(d)) if f != t => pairs[f][t] = Some(d),
                        (Some(_), Some(_), Some(_)) => {
                            self.error(
                                value,
                                format!("`{key}` isn't a change: it's the same part type"),
                            );
                            ok = false;
                        }
                        _ => ok = false,
                    }
                }
                ok.then_some(Changeover::Pairs(pairs))
            }
        }
    }

    /// One distribution, or one per part type; `what` starts errors about
    /// unknown types ("server `mill` has a process time for").
    /// A time per part (a process time, a patience): a distribution, the
    /// same for every part type or one per type (a map, or a table column
    /// by part type), or a formula over the part.
    fn per_type_timing(
        &mut self,
        value: &Spanned<raw::RawPerType>,
        types: &Types,
        what: &str,
        names: &Names,
    ) -> Option<PerType<Timing>> {
        // A time column of a table by part type: one constant time per type.
        // (One found by an attribute is a formula, below.)
        if let raw::RawPerType::Same(Scalar::Text(text)) = &value.value
            && let Some((table, column)) = text.trim().split_once('.')
            && let Some(t) = self.tables.iter().find(|t| t.name == table)
            && t.key == LookupKey::Type
            // `times.cut + 1 min` is a formula.
            && (is_name(column) || t.columns.iter().any(|c| c.0 == column))
        {
            let t = t.clone();
            let Some((_, kind, values)) = t.columns.iter().find(|(c, _, _)| c == column) else {
                let columns: Vec<String> = t.columns.iter().map(|c| format!("`{}`", c.0)).collect();
                self.error(
                    value,
                    format!(
                        "table `{table}` has no column `{column}` (columns: {})",
                        columns.join(", ")
                    ),
                );
                return None;
            };
            if *kind != FormulaKind::Time {
                self.error(
                    value,
                    format!("`{table}.{column}` holds plain numbers: give the column a unit, in its header (`{column} [min]`) or in the table's `units`"),
                );
                return None;
            }
            if let Some(e) = values.iter().position(|v| *v < 0.0) {
                self.error(
                    value,
                    format!(
                        "`{table}.{column}` is below zero for `{}`: a time is zero or more",
                        types.names[e]
                    ),
                );
                return None;
            }
            // Part types without a row have no time: the same check as a
            // per-type map that leaves one out says so if they get here.
            return Some(PerType::ByType(
                values
                    .iter()
                    .map(|v| (!v.is_nan()).then_some(Timing::Draw(Distribution::Constant(*v))))
                    .collect(),
            ));
        }
        match &value.value {
            raw::RawPerType::Same(v) => Some(PerType::Same(self.timing_at(value, v, "", names)?)),
            raw::RawPerType::ByType(map) => {
                let mut out: Vec<Option<Timing>> = vec![None; types.names.len()];
                let mut ok = true;
                for (name, v) in map {
                    let e = self.part_type(value, name, types, what);
                    let d = self.timing_at(value, v, &format!("`{name}`: "), names);
                    match (e, d) {
                        (Some(e), Some(d)) => out[e] = Some(d),
                        _ => ok = false,
                    }
                }
                ok.then_some(PerType::ByType(out))
            }
        }
    }

    /// A time per part: a distribution (as every time field takes), or else
    /// a formula that gives a time (`0.5 min + items * 3 s`).
    fn timing_at<T>(
        &mut self,
        at: &Spanned<T>,
        value: &Scalar,
        what: &str,
        names: &Names,
    ) -> Option<Timing> {
        let Scalar::Text(text) = value else {
            return self.distribution_at(at, value, what).map(Timing::Draw);
        };
        let t = text.trim();
        let named = is_name(t) && self.named.contains_key(t);
        if named || !formula::looks_like_formula(t, names) {
            return self.distribution_at(at, value, what).map(Timing::Draw);
        }
        // A formula that happens to be a distribution stays one.
        if let Ok(d) = parse_time_distribution_with(t, &self.defaults, self.data) {
            return Some(Timing::Draw(d));
        }
        match formula::parse(t, names) {
            Ok((expr, FormulaKind::Time)) => Some(Timing::Formula(expr)),
            Ok((_, kind)) => {
                self.error(
                    at,
                    format!(
                        "{what}`{t}` gives {}, not a time: a time formula ends up in time units, like `items * 3 s`",
                        kind.describe()
                    ),
                );
                None
            }
            Err(message) => {
                self.error(at, format!("{what}{message}"));
                None
            }
        }
    }

    fn duration(
        &mut self,
        value: &Spanned<Scalar>,
        allow_zero: bool,
        what: &str,
    ) -> Option<SimTime> {
        let seconds = self.quantity(value, Dimension::Time)?;
        if seconds < 0.0 || (!allow_zero && seconds == 0.0) {
            let bound = if allow_zero {
                "negative"
            } else {
                "zero or negative"
            };
            self.error(value, format!("{what} can't be {bound}"));
            return None;
        }
        self.fixed_time(value, seconds, what)
    }

    /// A time the model fixes, refused when it's longer than the engine's clock can hold.
    fn fixed_time(&mut self, value: &Spanned<Scalar>, seconds: f64, what: &str) -> Option<SimTime> {
        if seconds > SimTime::LONGEST.as_secs_f64() {
            self.error(
                value,
                format!(
                    "{what} is too long: the longest time a model can hold is about 36,000 years"
                ),
            );
            return None;
        }
        Some(SimTime::from_secs_f64(seconds))
    }

    fn endpoint(
        &mut self,
        objects: &HashMap<&str, Object>,
        what: &str,
        conveyor: &Spanned<String>,
        target: &Spanned<String>,
        end: End,
    ) -> Option<Node> {
        let (word, verb) = match end {
            End::From => ("from", "starts at"),
            End::To => ("to", "goes to"),
        };
        let Some(object) = objects.get(target.value.as_str()) else {
            let names: Vec<&str> = objects.keys().copied().collect();
            let hint = crate::messages::did_you_mean(&target.value, &names)
                .map(|n| format!(": did you mean `{n}`?"))
                .unwrap_or_default();
            self.error(
                target,
                format!(
                    "{what} `{}` {verb} `{}`, which doesn't exist{hint}",
                    conveyor.value, target.value
                ),
            );
            return None;
        };
        let node = match (object.kind, end) {
            (Kind::Source, End::From) => Node::Source(object.index),
            (Kind::Server, _) => Node::Server(object.index),
            (Kind::Sink, End::To) => Node::Sink(object.index),
            (kind, _) => {
                let reason = match kind {
                    Kind::Source => "nothing can go into a source",
                    Kind::Sink => "nothing comes out of a sink",
                    Kind::Resource => "it's a resource, which servers use, not a place parts go",
                    Kind::Fleet => "it's vehicles, which carry parts along transports",
                    _ => "conveyors and queues connect objects, not other conveyors or queues",
                };
                self.error(
                    target,
                    format!(
                        "{what} `{}` can't have `{word}: {}`: {reason}",
                        conveyor.value, target.value
                    ),
                );
                return None;
            }
        };
        Some(node)
    }

    /// The outgoing conveyors of a source or server and how parts choose
    /// among them. A rule is required with two or more.
    // Each argument is a different lookup the rules need; bundling them would only hide that.
    #[allow(clippy::too_many_arguments)]
    fn output_rule(
        &mut self,
        name: &Spanned<String>,
        kind: &str,
        rule: &Option<Spanned<raw::RawOutputRule>>,
        outputs: &[usize],
        conveyor_names: &[&str],
        types: &Types,
        names: &Names,
    ) -> Option<(Vec<usize>, Routing)> {
        let list = |items: &[usize]| {
            items
                .iter()
                .map(|&c| format!("`{}`", conveyor_names[c]))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if outputs.is_empty() {
            self.error(
                name,
                format!("{kind} `{}` has no outgoing conveyor", name.value),
            );
            return None;
        }
        let Some(rule) = rule else {
            if outputs.len() == 1 {
                return Some((outputs.to_vec(), Routing::Single));
            }
            self.error(
                name,
                format!(
                    "{kind} `{}` has {} outgoing conveyors ({}); add `output: {{ rule: probability | round_robin | first_available | shortest_queue | by_type | by_condition }}` to say how parts choose",
                    name.value,
                    outputs.len(),
                    list(outputs)
                ),
            );
            return None;
        };
        let rule = &rule.value;
        let routes_apply = matches!(
            rule.rule.value,
            raw::OutputRuleKind::ByType
                | raw::OutputRuleKind::ByCondition
                | raw::OutputRuleKind::FirstAvailable
                | raw::OutputRuleKind::ShortestQueue
        );
        if rule.routes.is_some() && !routes_apply {
            self.error(
                &rule.rule,
                "`routes` only apply to `rule: by_type`, `by_condition`, `first_available` and `shortest_queue`".to_string(),
            );
            return None;
        }
        let line = match &rule.count {
            None => false,
            Some(c) if rule.rule.value != raw::OutputRuleKind::ShortestQueue => {
                self.error(
                    c,
                    "`count` only applies to `rule: shortest_queue`".to_string(),
                );
                return None;
            }
            Some(c) => match c.value.as_str() {
                "connection" => false,
                "line" => true,
                _ => {
                    self.error(
                        c,
                        "`count` is `connection` (the parts on each route, the default) or `line` (also those at the server it leads to)".to_string(),
                    );
                    return None;
                }
            },
        };
        if rule.weights.is_some() && rule.rule.value != raw::OutputRuleKind::Probability {
            self.error(
                &rule.rule,
                "`weights` only apply to `rule: probability`".to_string(),
            );
            return None;
        }
        let outgoing = |b: &mut Self, conveyor: &Spanned<String>| {
            let c = outputs
                .iter()
                .copied()
                .find(|&c| conveyor_names[c] == conveyor.value);
            if c.is_none() {
                b.error(
                    conveyor,
                    format!(
                        "`{}` isn't an outgoing conveyor of `{}` (those are {})",
                        conveyor.value,
                        name.value,
                        list(outputs)
                    ),
                );
            }
            c
        };
        let routing = match rule.rule.value {
            raw::OutputRuleKind::ByCondition => {
                let routes = match rule.routes.as_ref().map(|r| (&r.value, r)) {
                    Some((raw::RawRoutes::Conditions(routes), _)) if !routes.is_empty() => routes,
                    Some((_, at)) => {
                        self.error(
                            at,
                            "`rule: by_condition` takes a list of routes: `- { when: \"rework >= 2\", to: c_scrap }`, ending with `- { to: <conveyor> }` for every other part".to_string(),
                        );
                        return None;
                    }
                    None => {
                        self.error(
                            &rule.rule,
                            format!(
                                "`rule: by_condition` needs `routes`: a list of `{{ when: <condition>, to: <conveyor> }}` (one of {}), ending with `{{ to: <conveyor> }}` for every other part",
                                list(outputs)
                            ),
                        );
                        return None;
                    }
                };
                let mut found = Vec::new();
                let mut ok = true;
                for (i, route) in routes.iter().enumerate() {
                    let last = i + 1 == routes.len();
                    let to = outgoing(self, &route.to);
                    let when = match (&route.when, last) {
                        (None, true) => Some(None),
                        (None, false) => {
                            self.error(
                                &route.to,
                                "only the last route goes without `when`: a route without one takes every part, so those after it would never be used".to_string(),
                            );
                            None
                        }
                        (Some(when), true) => {
                            self.error(
                                when,
                                "the last route has no `when`: it takes every part the conditions before it don't, so none is left to chance".to_string(),
                            );
                            None
                        }
                        (Some(when), false) => {
                            let text = match &when.value {
                                Scalar::Number(n) => n.to_string(),
                                Scalar::Text(t) => t.clone(),
                            };
                            match formula::parse(&text, names) {
                                Ok((expr, FormulaKind::Truth)) => Some(Some(expr)),
                                Ok((_, kind)) => {
                                    self.error(
                                        when,
                                        format!(
                                            "`when` is a condition, like `rework >= 2`, but `{}` is {}",
                                            text.trim(),
                                            kind.describe()
                                        ),
                                    );
                                    None
                                }
                                Err(message) => {
                                    self.error(when, message);
                                    None
                                }
                            }
                        }
                    };
                    match (when, to) {
                        (Some(when), Some(to)) => found.push((when, to)),
                        _ => ok = false,
                    }
                }
                if !ok {
                    return None;
                }
                Routing::ByCondition(found)
            }
            raw::OutputRuleKind::ByType => {
                let routes = match rule.routes.as_ref().map(|r| (&r.value, r)) {
                    Some((raw::RawRoutes::ByType(routes), _)) => Some(routes),
                    Some((_, at)) => {
                        self.error(
                            at,
                            "`rule: by_type` takes `routes` as part type -> conveyor, like `{ frame: c_paint }`".to_string(),
                        );
                        return None;
                    }
                    None => None,
                };
                let Some(routes) = routes else {
                    self.error(
                        &rule.rule,
                        format!(
                            "`rule: by_type` needs `routes`: part type -> conveyor (one of {})",
                            list(outputs)
                        ),
                    );
                    return None;
                };
                let mut found: Vec<Option<usize>> = vec![None; types.names.len()];
                let mut ok = true;
                let what = format!("`{}` routes", name.value);
                for (part_type, conveyor) in &routes.0 {
                    let e = self.part_type(part_type, &part_type.value, types, &what);
                    let c = outgoing(self, conveyor);
                    match (e, c) {
                        (Some(e), Some(c)) => found[e] = Some(c),
                        _ => ok = false,
                    }
                }
                if !ok {
                    return None;
                }
                Routing::ByType(found)
            }
            raw::OutputRuleKind::RoundRobin => Routing::RoundRobin,
            raw::OutputRuleKind::FirstAvailable | raw::OutputRuleKind::ShortestQueue
                if rule.routes.is_some() || line =>
            {
                let shortest = rule.rule.value == raw::OutputRuleKind::ShortestQueue;
                let found = match rule.routes.as_ref().map(|r| (&r.value, r)) {
                    // `count: line` alone: every output, in order, open to all.
                    None => outputs.iter().map(|&c| (None, c)).collect(),
                    Some((raw::RawRoutes::Conditions(routes), at)) if !routes.is_empty() => {
                        let mut found: Vec<(Option<Expr>, usize)> = Vec::new();
                        let mut ok = true;
                        for route in routes {
                            let Some(to) = outgoing(self, &route.to) else {
                                ok = false;
                                continue;
                            };
                            if found.iter().any(|(_, c)| *c == to) {
                                self.error(
                                    &route.to,
                                    format!("`{}` is listed twice", route.to.value),
                                );
                                ok = false;
                                continue;
                            }
                            let when = match &route.when {
                                None => None,
                                Some(when) => {
                                    let text = match &when.value {
                                        Scalar::Number(n) => n.to_string(),
                                        Scalar::Text(t) => t.clone(),
                                    };
                                    match formula::parse(&text, names) {
                                        Ok((expr, FormulaKind::Truth)) if !draws(&expr) => {
                                            Some(expr)
                                        }
                                        Ok((_, FormulaKind::Truth)) => {
                                            self.error(when, "`when` here can't draw at random: it's checked again each time the part tries to leave".to_string());
                                            ok = false;
                                            continue;
                                        }
                                        Ok((_, kind)) => {
                                            self.error(
                                                when,
                                                format!(
                                                    "`when` is a condition, like `items <= 10`, but `{}` is {}",
                                                    text.trim(),
                                                    kind.describe()
                                                ),
                                            );
                                            ok = false;
                                            continue;
                                        }
                                        Err(message) => {
                                            self.error(when, message);
                                            ok = false;
                                            continue;
                                        }
                                    }
                                }
                            };
                            found.push((when, to));
                        }
                        if !ok {
                            return None;
                        }
                        let missing: Vec<usize> = outputs
                            .iter()
                            .copied()
                            .filter(|c| !found.iter().any(|(_, f)| f == c))
                            .collect();
                        if !missing.is_empty() {
                            self.error(
                                at,
                                format!(
                                    "every outgoing conveyor of `{}` is a route: add {}",
                                    name.value,
                                    list(&missing)
                                ),
                            );
                            return None;
                        }
                        if found.iter().all(|(w, _)| w.is_some()) {
                            self.error(
                                at,
                                "at least one route has no `when`, so every part has a way out"
                                    .to_string(),
                            );
                            return None;
                        }
                        found
                    }
                    Some((_, at)) => {
                        self.error(
                            at,
                            "`routes` here is a list of `{ to: <conveyor>, when: <condition> }`, the condition optional: the routes open to a part are those whose condition holds".to_string(),
                        );
                        return None;
                    }
                };
                Routing::Among {
                    routes: found,
                    shortest,
                    line,
                }
            }
            raw::OutputRuleKind::FirstAvailable => Routing::FirstAvailable,
            raw::OutputRuleKind::ShortestQueue => Routing::ShortestQueue,
            raw::OutputRuleKind::Probability => {
                let Some(weights) = &rule.weights else {
                    self.error(
                        &rule.rule,
                        format!("`rule: probability` needs `weights` for {}", list(outputs)),
                    );
                    return None;
                };
                let mut found: Vec<Option<f64>> = vec![None; outputs.len()];
                let mut ok = true;
                for (conveyor, weight) in &weights.0 {
                    let Some(k) = outputs
                        .iter()
                        .position(|&c| conveyor_names[c] == conveyor.value)
                    else {
                        self.error(
                            conveyor,
                            format!(
                                "`{}` isn't an outgoing conveyor of `{}` (those are {})",
                                conveyor.value,
                                name.value,
                                list(outputs)
                            ),
                        );
                        ok = false;
                        continue;
                    };
                    if !(weight.value.is_finite() && weight.value.n > 0.0) {
                        self.error(weight, "weights must be greater than zero".to_string());
                        ok = false;
                    }
                    found[k] = Some(weight.value.n);
                }
                let missing: Vec<usize> = outputs
                    .iter()
                    .zip(&found)
                    .filter(|(_, w)| w.is_none())
                    .map(|(&c, _)| c)
                    .collect();
                if ok && !missing.is_empty() {
                    self.error(
                        &rule.rule,
                        format!("`weights` has no entry for {}", list(&missing)),
                    );
                    ok = false;
                }
                let weights: Vec<f64> = found.into_iter().map(|w| w.unwrap_or(0.0)).collect();
                let sum: f64 = weights.iter().sum();
                if ok && (sum - 1.0).abs() > 1e-6 {
                    self.error(&rule.rule, format!("`weights` add up to {sum}, not 1"));
                    ok = false;
                }
                if !ok {
                    return None;
                }
                Routing::Probability(weights)
            }
        };
        Some((outputs.to_vec(), routing))
    }

    /// The incoming conveyors of a server, in the order its rule uses them.
    /// A rule is required with two or more.
    fn input_rule(
        &mut self,
        name: &Spanned<String>,
        rule: &Option<Spanned<raw::RawInputRule>>,
        inputs: &[usize],
        conveyor_names: &[&str],
        names: &Names,
    ) -> Option<(Vec<usize>, InputRule)> {
        let list = |items: &[usize]| {
            items
                .iter()
                .map(|&c| format!("`{}`", conveyor_names[c]))
                .collect::<Vec<_>>()
                .join(", ")
        };
        if inputs.is_empty() {
            self.error(
                name,
                format!("server `{}` has no incoming conveyor", name.value),
            );
            return None;
        }
        let Some(rule) = rule else {
            if inputs.len() == 1 {
                return Some((inputs.to_vec(), InputRule::Single));
            }
            self.error(
                name,
                format!(
                    "server `{}` has {} incoming conveyors ({}); add `input: {{ rule: first_come | priority | round_robin | lowest | highest }}` to say which part it takes next",
                    name.value,
                    inputs.len(),
                    list(inputs)
                ),
            );
            return None;
        };
        let rule = &rule.value;
        let by_attribute = matches!(
            rule.rule.value,
            raw::InputRuleKind::Lowest | raw::InputRuleKind::Highest
        );
        match (&rule.by, by_attribute) {
            (None, true) => {
                self.error(
                    &rule.rule,
                    "`lowest` and `highest` need `by: <attribute>`, the attribute they compare"
                        .to_string(),
                );
                return None;
            }
            (Some(by), false) => {
                self.error(
                    by,
                    "`by` only applies to `rule: lowest` and `rule: highest`".to_string(),
                );
                return None;
            }
            _ => {}
        }
        match (rule.rule.value, &rule.order) {
            (raw::InputRuleKind::Priority, None) => {
                self.error(
                    &rule.rule,
                    format!(
                        "`rule: priority` needs `order`, listing {} from highest priority to lowest",
                        list(inputs)
                    ),
                );
                None
            }
            (raw::InputRuleKind::Priority, Some(order)) => {
                let mut ordered = Vec::new();
                let mut ok = true;
                for conveyor in &order.value {
                    match inputs
                        .iter()
                        .find(|&&c| conveyor_names[c] == conveyor.value)
                    {
                        None => {
                            self.error(
                                conveyor,
                                format!(
                                    "`{}` isn't an incoming conveyor of `{}` (those are {})",
                                    conveyor.value,
                                    name.value,
                                    list(inputs)
                                ),
                            );
                            ok = false;
                        }
                        Some(&c) if ordered.contains(&c) => {
                            self.error(conveyor, format!("`{}` is listed twice", conveyor.value));
                            ok = false;
                        }
                        Some(&c) => ordered.push(c),
                    }
                }
                let missing: Vec<usize> = inputs
                    .iter()
                    .copied()
                    .filter(|c| !ordered.contains(c))
                    .collect();
                if ok && !missing.is_empty() {
                    self.error(order, format!("`order` is missing {}", list(&missing)));
                    ok = false;
                }
                ok.then_some((ordered, InputRule::Priority))
            }
            (_, Some(order)) => {
                self.error(
                    order,
                    "`order` only applies to `rule: priority`".to_string(),
                );
                None
            }
            (raw::InputRuleKind::FirstCome, None) => Some((inputs.to_vec(), InputRule::FirstCome)),
            (kind @ (raw::InputRuleKind::Lowest | raw::InputRuleKind::Highest), None) => {
                let by = rule.by.as_ref().expect("checked above");
                let a = self.attribute(by, names)?;
                let rule = if kind == raw::InputRuleKind::Lowest {
                    InputRule::Lowest(a)
                } else {
                    InputRule::Highest(a)
                };
                Some((inputs.to_vec(), rule))
            }
            (raw::InputRuleKind::RoundRobin, None) => {
                Some((inputs.to_vec(), InputRule::RoundRobin))
            }
        }
    }

    /// `experiment.starts_on`: a date, `2027-03-01`, that is a Monday (runs
    /// start on a Monday at 00:00, as schedules and `weekday` read them), in
    /// days from 1970-01-01.
    fn first_day(&mut self, date: &Spanned<String>) -> Option<i64> {
        use simulancer_engine::spec::{civil_from_days, days_from_civil, days_in_month};
        let text = date.value.trim();
        let parts: Vec<&str> = text.split('-').collect();
        let parsed = match parts.as_slice() {
            [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2 => {
                match (y.parse::<i64>(), m.parse::<u32>(), d.parse::<u32>()) {
                    (Ok(y), Ok(m), Ok(d))
                        if (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m) =>
                    {
                        Some(days_from_civil(y, m, d))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(days) = parsed else {
            self.error(
                date,
                format!(
                    "`starts_on` is a date written year-month-day, like `2027-03-01`, not `{text}`"
                ),
            );
            return None;
        };
        // 1970-01-01 was a Thursday: Monday is 0 here.
        let weekday = (days + 3).rem_euclid(7);
        if weekday != 0 {
            let show = |d: i64| {
                let (y, m, d) = civil_from_days(d);
                format!("{y:04}-{m:02}-{d:02}")
            };
            const NAMES: [&str; 7] = [
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
                "Sunday",
            ];
            self.error(
                date,
                format!(
                    "`starts_on` must be a Monday, since a run starts on Monday at 00:00 (schedules and `weekday` count from it); {text} is a {}: {} is the Monday before, {} the one after",
                    NAMES[weekday as usize],
                    show(days - weekday),
                    show(days - weekday + 7)
                ),
            );
            return None;
        }
        Some(days)
    }

    /// A source's `day_factor`: a plain-number formula of the date, the
    /// weekday and the variables' starting values, worked out at midnight.
    fn day_factor(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<Scalar>,
        names: &Names,
    ) -> Option<Expr> {
        let text = match &raw.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let what = format!("source `{}`: `day_factor`", source.value);
        // It's worked out once a day, for no part: what changes within a
        // day, or belongs to a part or an object, has no place in it.
        let no_part = Names {
            attributes: &[],
            entities: &[],
            variables: names.variables,
            tables: &[],
            objects: &[],
            readings: names.readings,
            first_day: names.first_day,
        };
        let words: Vec<&str> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        if let Some(w) = ["now", "time_of_day"].iter().find(|w| words.contains(w)) {
            self.error(
                raw,
                format!(
                    "{what} is worked out once a day, at midnight, so it can't read `{w}`: for rates by time of day, use the periods of `arrivals_per_hour`"
                ),
            );
            return None;
        }
        let (expr, kind) = match formula::parse(&text, &no_part) {
            Ok(parsed) => parsed,
            Err(message) => {
                self.error(
                    raw,
                    format!(
                        "{what}: {message} (it reads the date, `weekday` and the variables, not a part or an object)"
                    ),
                );
                return None;
            }
        };
        if kind != FormulaKind::Number {
            self.error(
                raw,
                format!(
                    "{what} is a plain number that multiplies the rates, like `\"if(day_of_month <= 5, 1.4, 1)\"`, not {}",
                    kind.describe()
                ),
            );
            return None;
        }
        if draws(&expr) {
            self.error(
                raw,
                format!("{what} can't draw at random: it's the same in every replication"),
            );
            return None;
        }
        // A variable some `sets` changes has no one value at midnight.
        for (i, name) in names.variables.iter().enumerate() {
            if expr.any(&mut |x| *x == Expr::Variable(i))
                && let Some(Err(object)) = self.constants.get(*name)
            {
                let object = object.clone();
                self.error(
                    raw,
                    format!(
                        "{what} reads the variable `{name}`, which `{object}` changes as the model runs: it can only read a variable's starting value"
                    ),
                );
                return None;
            }
        }
        Some(expr)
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
}

/// The `expect:` list, read into bounds; checked against the measures after a run.
fn expectations(
    raw: &RawModel,
    defaults: &DefaultUnits,
) -> (Vec<crate::Expectation>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for item in &raw.expect {
        let e = &item.value;
        let line = Position::from_location(&item.referenced).map(|p| p.line);
        let mut problem = |message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&item.referenced),
                message,
            })
        };
        if e.at_least.is_none() && e.at_most.is_none() {
            problem(format!(
                "the expectation on `{}` {} needs `at_least`, `at_most` or both",
                e.object, e.measure
            ));
            continue;
        }
        let whole_interval = match e.check.as_deref() {
            None | Some("mean") => false,
            Some("interval") => true,
            Some(other) => {
                problem(format!(
                    "`check` is `mean` (the mean must be in range) or `interval` (the whole 95% interval must be), got `{other}`"
                ));
                continue;
            }
        };
        let bound = |s: &Scalar| read_bound(s, defaults);
        out.push(crate::Expectation {
            label: e.label.clone(),
            object: e.object.clone(),
            measure: e.measure.clone(),
            at_least: e.at_least.as_ref().map(bound),
            at_most: e.at_most.as_ref().map(bound),
            whole_interval,
            line,
        });
    }
    (out, diagnostics)
}

pub(crate) fn read_limit(text: &str) -> crate::Bound {
    read_bound(&Scalar::Text(text.to_string()), &DefaultUnits::default())
}

/// A limit or an observed value as written, with every reading it allows.
fn read_bound(s: &Scalar, defaults: &DefaultUnits) -> crate::Bound {
    match s {
        Scalar::Number(n) => crate::Bound {
            text: n.to_string(),
            number: Some(*n),
            seconds: parse_quantity(&n.to_string(), Dimension::Time, defaults).ok(),
            share: None,
        },
        Scalar::Text(t) => {
            let t = t.trim();
            crate::Bound {
                text: t.to_string(),
                number: t.parse::<f64>().ok().filter(|v| v.is_finite()),
                seconds: parse_quantity(t, Dimension::Time, defaults).ok(),
                share: t
                    .strip_suffix('%')
                    .and_then(|n| n.trim().parse::<f64>().ok())
                    .map(|n| n / 100.0),
            }
        }
    }
}

/// The `observed:` list: values of the real system, one per period.
fn observations(
    raw: &RawModel,
    defaults: &DefaultUnits,
) -> (Vec<crate::Observation>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut diagnostics = Vec::new();
    for item in &raw.observed {
        let o = &item.value;
        let mut problem = |message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&item.referenced),
                message,
            })
        };
        let values: Vec<crate::Bound> = match (&o.value, &o.values) {
            (Some(v), None) => vec![read_bound(v, defaults)],
            (None, Some(vs)) if !vs.is_empty() => {
                vs.iter().map(|v| read_bound(v, defaults)).collect()
            }
            (Some(_), Some(_)) => {
                problem(format!(
                    "the observation of `{}` {} has both `value` and `values`: give one",
                    o.object, o.measure
                ));
                continue;
            }
            _ => {
                problem(format!(
                    "the observation of `{}` {} needs `value` (one period) or `values` (one per period)",
                    o.object, o.measure
                ));
                continue;
            }
        };
        let close_within = match &o.close_within {
            None => None,
            Some(t) => match t
                .trim()
                .strip_suffix('%')
                .and_then(|n| n.trim().parse::<f64>().ok())
                .filter(|n| *n > 0.0 && *n < 100.0)
            {
                Some(n) => Some(n / 100.0),
                None => {
                    problem(format!(
                        "`close_within` is a percentage between 0% and 100%, like `10%`, got `{t}`"
                    ));
                    continue;
                }
            },
        };
        out.push(crate::Observation {
            label: o.label.clone(),
            object: o.object.clone(),
            measure: o.measure.clone(),
            values,
            source: o.source.clone(),
            close_within,
            holdout: o.holdout,
            line: Position::from_location(&item.referenced).map(|p| p.line),
        });
    }
    (out, diagnostics)
}

/// A name as names are written: a letter or `_`, then letters, digits, `_` or `-`.
fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

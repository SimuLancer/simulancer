//! The validated model the engine runs, in standard units.
//!
//! Built by `simulancer-model` from a YAML file. Objects refer to each other
//! by index, in file order, so the same file always produces the same `Spec`.
//! All durations are seconds and all lengths are meters.

use std::sync::Arc;

use crate::SimTime;
use crate::rng::Rng;
use crate::stats::{ln_gamma, normal_cdf};

/// Most attributes a model can declare: each part carries all of them.
pub const MAX_ATTRIBUTES: usize = 8;

/// Most resources parts can carry from one server to another (`takes`).
pub const MAX_CARRIED: usize = 4;

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub entities: Vec<String>,
    /// What one part of each type holds (12 bottles in a case), for results
    /// per unit (#318): 1 unless the model says. Indexed like `entities`.
    pub units: Vec<u32>,
    /// Values each part carries, at most [`MAX_ATTRIBUTES`].
    pub attributes: Vec<Attribute>,
    pub sources: Vec<Source>,
    pub servers: Vec<Server>,
    pub conveyors: Vec<Conveyor>,
    pub sinks: Vec<Sink>,
    /// Shared resources (operators, tools) that servers need while processing.
    pub resources: Vec<Resource>,
    /// Weekly working times for sources, servers and resources.
    pub schedules: Vec<Schedule>,
    /// Vehicles that carry parts along transports.
    pub vehicles: Vec<Fleet>,
    /// Paced lines: stations that move their parts on together.
    pub lines: Vec<PacedLine>,
    /// The model's own measures (`measures:`), reported after the built-in ones.
    pub measures: Vec<Measure>,
    /// Numbers the whole model shares (`variables:`): counters and flags
    /// that `sets` change and formulas read.
    pub variables: Vec<Variable>,
    /// Signals objects send (`signals:`) and held queues wait for, by name.
    pub signals: Vec<String>,
    /// Queues held until each has a part to go with the others' (Arena's
    /// Match): [`Hold::Match`] points here.
    pub matches: Vec<Match>,
    /// What formulas read of the objects' state (`queue.parts`,
    /// `server.busy`...), worked out when a formula is evaluated:
    /// `Expr::Reading(variables.len() + i)` reads `readings[i]`.
    pub readings: Vec<Reading>,
    pub experiment: Experiment,
    /// Rates for splitting each part's cost; `None` when not needed.
    pub part_costs: Option<PartCosts>,
}

/// Something a formula reads of an object's state now, read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reading {
    /// The parts in a server or a connection.
    Parts(Place),
    /// A server's slots working on a part (or paused by a failure).
    Busy(usize),
    /// How many more parts a server could start now: 0 while it's down or
    /// off shift.
    Free(usize),
    /// A server's slots on duty now: its capacity at this time of day, 0
    /// off shift.
    Capacity(usize),
    /// Whether a server is down for a failure: 1 or 0.
    Down(usize),
    /// A resource's units in use.
    ResourceBusy(usize),
    /// A resource's units free now: 0 off shift.
    ResourceFree(usize),
    /// A resource's units on duty now: 0 off shift.
    ResourceCapacity(usize),
}

/// A number the whole model shares, starting at `initial` in each replication.
#[derive(Debug, Clone, PartialEq)]
pub struct Variable {
    pub name: String,
    pub initial: f64,
}

/// What a `sets` entry changes: an attribute of the part, or a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetTarget {
    /// Index into [`Spec::attributes`].
    Attribute(usize),
    /// Index into [`Spec::variables`].
    Variable(usize),
}

/// What keeps the parts in a queue until they may go on (Arena's Hold).
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    /// Until a signal (an index into [`Spec::signals`]) comes: each lets the
    /// parts waiting then go, `releases` of them at most (`None`: all).
    /// Parts that get on afterwards wait for the next signal.
    Signal {
        signal: usize,
        releases: Option<u32>,
    },
    /// While a condition on the variables is false. It's checked again
    /// whenever a variable changes.
    Condition(Expr),
    /// Until every queue of the match (an index into [`Spec::matches`]) has
    /// a part waiting: then one from each goes, together.
    Match(usize),
}

/// Queues whose parts go on together, one from each (Arena's Match).
#[derive(Debug, Clone, PartialEq)]
pub struct Match {
    /// Indices into [`Spec::conveyors`]: queues, each held by this match.
    pub queues: Vec<usize>,
    /// Only parts with the same value of this attribute go together; the
    /// first value every queue has waiting goes first. `None`: the parts at
    /// the front of each.
    pub by: Option<usize>,
}

/// Most time-between measures a model can have: each part carries a start
/// time for each.
pub const MAX_TIMED: usize = 8;

/// A measure the model defines. Measuring never changes what happens: no
/// random draws, no effect on parts.
#[derive(Debug, Clone, PartialEq)]
pub struct Measure {
    pub name: String,
    pub kind: MeasureKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MeasureKind {
    /// Seconds from when a part enters `from` until it next leaves one of
    /// `to` (reaches it, for a sink). `slot` is its place in each part's
    /// start times, below [`MAX_TIMED`].
    Between {
        from: Place,
        to: Vec<Place>,
        slot: usize,
        filter: PartFilter,
    },
    /// Parts that leave any of `at` (reach it, for a sink).
    Count { at: Vec<Place>, filter: PartFilter },
    /// The mean number of parts in these servers and connections together.
    Level { places: Vec<Place> },
    /// A formula's value for each part that leaves `at` (reaches it, for a
    /// sink): seconds when `time`. `formula` is its text, for people.
    Record {
        at: Place,
        value: Expr,
        time: bool,
        formula: String,
        filter: PartFilter,
    },
    /// A formula followed over time: its time-weighted mean, minimum and
    /// maximum. The formula reads the model's variables and the objects'
    /// state ([`Spec::readings`]). `time`: seconds; `share`: a condition, so
    /// its mean is the share of the time it holds.
    Track {
        value: Expr,
        time: bool,
        share: bool,
        formula: String,
    },
}

/// An object a measure starts or ends at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Source(usize),
    Server(usize),
    /// A conveyor, queue or transport: an index into [`Spec::conveyors`].
    Conveyor(usize),
    Sink(usize),
}

/// Which parts a measure counts, checked when it records one.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PartFilter {
    /// Only these part types (indices into [`Spec::entities`]); empty for all.
    pub types: Vec<usize>,
    /// Only parts for which this holds. Never draws at random.
    pub when: Option<Expr>,
}

/// A value each part carries, like a due date or a rework count. Times are
/// in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribute {
    pub name: String,
    /// Holds a time (in seconds) rather than a plain number.
    pub time: bool,
    pub default: f64,
}

/// A formula over a part's attributes, the clock and random draws. Checked
/// when the model is loaded (units, names), so evaluating it can't fail.
/// Comparisons and `and`/`or`/`not` give 1 for true and 0 for false.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// A plain number.
    Value(f64),
    /// A time, in seconds.
    Seconds(f64),
    /// Index into [`Spec::attributes`].
    Attribute(usize),
    /// Index into [`Spec::variables`].
    Variable(usize),
    /// Something of an object's state ([`Spec::readings`]), read from the
    /// values formulas get after the variables: `variables.len() + i`.
    Reading(usize),
    /// The simulation clock, in seconds.
    Now,
    /// Something of the date at the clock, for a run with a first date
    /// (#316): `first_day` is that date in days from 1970-01-01.
    Calendar {
        field: CalendarField,
        first_day: i64,
    },
    /// A random draw of times (in seconds) or of plain numbers.
    Draw {
        distribution: Distribution,
        time: bool,
    },
    /// Whether the part is of this type (an index into [`Spec::entities`]).
    IsType(usize),
    /// A value from a table column (`tables:`), for the part. `name` is
    /// `table.column`, for people.
    Lookup {
        name: Arc<str>,
        key: LookupKey,
        values: Arc<[f64]>,
    },
    Neg(Box<Expr>),
    Not(Box<Expr>),
    /// The largest whole number at or below the value (`floor(x)`).
    Floor(Box<Expr>),
    /// `if(condition, a, b)`: `a` where the condition holds, else `b`. Only
    /// the side it picks is evaluated (or draws).
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
}

/// What [`Expr::Calendar`] reads of the date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarField {
    /// 1 to 31.
    DayOfMonth,
    /// 1 for January to 12.
    Month,
    /// 28 to 31: how many days the month has.
    DaysInMonth,
}

impl CalendarField {
    /// This field of the date `days` from 1970-01-01.
    pub fn of(self, days: i64) -> f64 {
        let (year, month, day) = civil_from_days(days);
        match self {
            CalendarField::DayOfMonth => f64::from(day),
            CalendarField::Month => f64::from(month),
            CalendarField::DaysInMonth => f64::from(days_in_month(year, month)),
        }
    }
}

/// The year, month (1-12) and day (1-31) `days` from 1970-01-01, in the
/// proleptic Gregorian calendar (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Days from 1970-01-01 to this date (`days_from_civil`).
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// How a table finds a part's row.
#[derive(Debug, Clone, PartialEq)]
pub enum LookupKey {
    /// By its type: `values` has one per part type (indexed like
    /// [`Spec::entities`]).
    Type,
    /// By a plain-number attribute: the last row whose key (sorted, rising)
    /// is at or below the attribute's value, or the first row below them all.
    Attribute { index: usize, keys: Arc<[f64]> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    /// The remainder after dividing (`mod(a, b)`), never negative for a
    /// positive `b`: `mod(-1 h, 1 d)` is 23 h.
    Mod,
    /// The smaller of the two (`min(a, b)`).
    Min,
    /// The larger of the two (`max(a, b)`).
    Max,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
}

impl Expr {
    /// The value with these variables, for a formula that reads nothing else
    /// (no part, clock, table, object or draw): `None` for one that does.
    pub fn constant(&self, variables: &[f64]) -> Option<f64> {
        let varies = self.any(&mut |x| {
            matches!(
                x,
                Expr::Attribute(_)
                    | Expr::Reading(_)
                    | Expr::Now
                    | Expr::Calendar { .. }
                    | Expr::Draw { .. }
                    | Expr::IsType(_)
                    | Expr::Lookup { .. }
            )
        });
        (!varies).then(|| self.eval(&[], 0, SimTime::ZERO, variables, &mut Rng::from_seed(0)))
    }

    /// The value for a part with these attributes and type, at `now`, with
    /// the model's variables as they are.
    pub(crate) fn eval(
        &self,
        attributes: &[f64],
        entity: usize,
        now: SimTime,
        variables: &[f64],
        rng: &mut Rng,
    ) -> f64 {
        let truth = |b: bool| if b { 1.0 } else { 0.0 };
        match self {
            Expr::Value(v) | Expr::Seconds(v) => *v,
            Expr::Attribute(i) => attributes[*i],
            Expr::Variable(i) | Expr::Reading(i) => variables[*i],
            Expr::Now => now.as_secs_f64(),
            Expr::Calendar { field, first_day } => {
                field.of(first_day + (now.as_secs_f64() / 86_400.0).floor() as i64)
            }
            Expr::Draw { distribution, .. } => rng.sample(distribution),
            Expr::IsType(e) => truth(entity == *e),
            Expr::Lookup { key, values, .. } => match key {
                LookupKey::Type => values[entity],
                LookupKey::Attribute { index, keys } => {
                    let row = keys.partition_point(|k| *k <= attributes[*index]);
                    values[row.saturating_sub(1)]
                }
            },
            Expr::Neg(x) => -x.eval(attributes, entity, now, variables, rng),
            Expr::Not(x) => truth(x.eval(attributes, entity, now, variables, rng) == 0.0),
            // A value a hair under a whole number (a time in whole microseconds
            // divided by a day) counts as that number.
            Expr::Floor(x) => (x.eval(attributes, entity, now, variables, rng) + 1e-9).floor(),
            Expr::If(c, a, b) => {
                if c.eval(attributes, entity, now, variables, rng) != 0.0 {
                    a.eval(attributes, entity, now, variables, rng)
                } else {
                    b.eval(attributes, entity, now, variables, rng)
                }
            }
            Expr::Binary(op, a, b) => {
                let a = a.eval(attributes, entity, now, variables, rng);
                // `and` and `or` don't evaluate (or draw) their right side when the left decides.
                match op {
                    BinaryOp::And if a == 0.0 => return 0.0,
                    BinaryOp::Or if a != 0.0 => return 1.0,
                    _ => {}
                }
                let b = b.eval(attributes, entity, now, variables, rng);
                // Times are whole microseconds in the engine; compare them at that grain.
                let close = (a - b).abs() < 1e-9;
                match op {
                    BinaryOp::Add => a + b,
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Div => a / b,
                    BinaryOp::Mod => {
                        let r = a.rem_euclid(b);
                        // Within a microsecond of `b` is a whole number of `b`s.
                        if (b - r).abs() < 1e-6 { 0.0 } else { r }
                    }
                    BinaryOp::Min => a.min(b),
                    BinaryOp::Max => a.max(b),
                    BinaryOp::Lt => truth(a < b && !close),
                    BinaryOp::Le => truth(a < b || close),
                    BinaryOp::Gt => truth(a > b && !close),
                    BinaryOp::Ge => truth(a > b || close),
                    BinaryOp::Eq => truth(close),
                    BinaryOp::Ne => truth(!close),
                    BinaryOp::And | BinaryOp::Or => truth(b != 0.0),
                }
            }
        }
    }
}

/// Units shared by servers: a server holds the units it needs while it
/// processes a part.
#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    pub name: String,
    /// Units; with `capacity_by_time`, the most there are at any time.
    pub capacity: u32,
    /// Units that change with the time of day; `None` is always `capacity`.
    pub capacity_by_time: Option<CapacityProfile>,
    /// Index into [`Spec::schedules`]; `None` is always available.
    pub schedule: Option<usize>,
    /// Servers served first when units come back, highest priority first
    /// (indices into [`Spec::servers`]); others follow in the order they
    /// started waiting.
    pub order: Vec<usize>,
    /// Units that walk to the servers that need them; `None` for units that
    /// are wherever they're needed.
    pub walks: Option<Walks>,
}

/// How a resource's units walk between servers.
#[derive(Debug, Clone, PartialEq)]
pub struct Walks {
    /// Meters per second.
    pub speed: f64,
    /// The server where every unit is when the run starts.
    pub home: usize,
    /// Meters between each pair of servers, indexed like [`Spec::servers`]
    /// both ways (`distances[a][b]`), zero from a server to itself.
    pub distances: Vec<Vec<f64>>,
}

/// When something works, repeating every week. Time 0 is Monday 00:00.
#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    pub name: String,
    /// Working periods within the week, as [start, end) offsets from Monday
    /// 00:00: sorted, not overlapping, not touching, within one week.
    pub periods: Vec<(SimTime, SimTime)>,
    /// At the end of a shift, servers and resources on this schedule finish
    /// the work in hand (overtime) before they stop.
    pub finish_work: bool,
}

impl Schedule {
    pub const WEEK: SimTime = SimTime::from_micros(7 * 24 * 3600 * 1_000_000);

    /// Whether `t` falls in a working period.
    pub fn is_on(&self, t: SimTime) -> bool {
        let w = SimTime::from_micros(t.as_micros().rem_euclid(Self::WEEK.as_micros()));
        self.periods.iter().any(|&(s, e)| s <= w && w < e)
    }

    /// How long it's on between `from` and `to`.
    pub fn on_time(&self, from: SimTime, to: SimTime) -> SimTime {
        let week = Self::WEEK.as_micros();
        let (from, to) = (from.as_micros(), to.as_micros());
        let mut total = 0;
        // Each week overlapping [from, to), period by period.
        let mut base = from - from.rem_euclid(week);
        while base < to {
            for &(s, e) in &self.periods {
                let (s, e) = (base + s.as_micros(), base + e.as_micros());
                total += (e.min(to) - s.max(from)).max(0);
            }
            base += week;
        }
        SimTime::from_micros(total)
    }

    /// The first time after `t` at which `is_on` changes, if it ever does.
    pub fn next_change(&self, t: SimTime) -> Option<SimTime> {
        let week = Self::WEEK.as_micros();
        if self.periods.is_empty() || self.periods == [(SimTime::ZERO, Self::WEEK)] {
            return None;
        }
        let w = t.as_micros().rem_euclid(week);
        let base = t.as_micros() - w;
        let boundaries = self
            .periods
            .iter()
            .flat_map(|&(s, e)| [s.as_micros(), e.as_micros()]);
        // Periods don't touch, so every boundary is a real change (a period
        // ending at the week's end and one starting at 0 count as one).
        let wraps = self.periods.first().is_some_and(|p| p.0 == SimTime::ZERO)
            && self.periods.last().is_some_and(|p| p.1 == Self::WEEK);
        let real = |b: i64| !(wraps && (b == 0 || b == week));
        let next = boundaries
            .clone()
            .filter(|&b| b > w && real(b))
            .min()
            .map(|b| base + b)
            .or_else(|| {
                boundaries
                    .filter(|&b| real(b))
                    .min()
                    .map(|b| base + week + b)
            })?;
        Some(SimTime::from_micros(next))
    }
}

/// A capacity that changes with the time of day, the same every day.
#[derive(Debug, Clone, PartialEq)]
pub struct CapacityProfile {
    /// (start, end, capacity) as offsets from midnight: sorted, not
    /// overlapping, within one day. The capacity is zero outside them.
    pub periods: Vec<(SimTime, SimTime, u32)>,
}

impl CapacityProfile {
    pub const DAY: SimTime = SimTime::from_micros(24 * 3600 * 1_000_000);

    /// The capacity at `t`.
    pub fn at(&self, t: SimTime) -> u32 {
        let w = SimTime::from_micros(t.as_micros().rem_euclid(Self::DAY.as_micros()));
        self.periods
            .iter()
            .find(|&&(s, e, _)| s <= w && w < e)
            .map_or(0, |&(_, _, c)| c)
    }

    /// The most it ever is.
    pub fn max(&self) -> u32 {
        self.periods.iter().map(|p| p.2).max().unwrap_or(0)
    }

    /// The first time after `t` at which the capacity changes, if it ever does.
    pub fn next_change(&self, t: SimTime) -> Option<SimTime> {
        let day = Self::DAY.as_micros();
        let value = |b: i64| self.at(SimTime::from_micros(b));
        // Boundaries within the day where the value really changes.
        let mut changes: Vec<i64> = self
            .periods
            .iter()
            .flat_map(|&(s, e, _)| [s.as_micros(), e.as_micros() % day])
            .filter(|&b| value(b) != value(b - 1))
            .collect();
        changes.sort_unstable();
        changes.dedup();
        let w = t.as_micros().rem_euclid(day);
        let base = t.as_micros() - w;
        let next = match changes.iter().find(|&&b| b > w) {
            Some(&b) => base + b,
            None => base + day + *changes.first()?,
        };
        Some(SimTime::from_micros(next))
    }
}

/// A source, server or sink: anything a conveyor can start or end at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Node {
    Source(usize),
    Server(usize),
    Sink(usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub name: String,
    /// The part types it creates, as (index into [`Spec::entities`], share),
    /// shares summing to 1. One type has a share of 1.
    pub creates: Vec<(usize, f64)>,
    pub arrivals: Arrivals,
    /// Parts per arrival; `None` is one.
    pub group: Option<Count>,
    pub when_blocked: WhenBlocked,
    /// Indices into [`Spec::conveyors`], in file order.
    pub outputs: Vec<usize>,
    pub routing: Routing,
    /// Index into [`Spec::schedules`]: parts only arrive while it's on.
    pub schedule: Option<usize>,
    /// Attributes and variables set as each new part is created, in order.
    pub sets: Vec<(SetTarget, Expr)>,
    /// Signals sent as each part is created (indices into [`Spec::signals`]).
    pub signals: Vec<usize>,
    /// With replayed arrivals, what else each row of the file says, row by
    /// row like the times.
    pub replay: Option<Arc<ReplayRows>>,
}

/// The columns of a replayed arrivals file besides the times (#316). An
/// empty list means the file doesn't say it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayRows {
    /// Each row's part type (index into [`Spec::entities`]).
    pub types: Vec<usize>,
    /// Each row's number of parts.
    pub quantities: Vec<u32>,
    /// (attribute, each row's value) for the attributes the file sets.
    pub attributes: Vec<(usize, Vec<f64>)>,
}

/// Time to set a station up for another part type.
#[derive(Debug, Clone, PartialEq)]
pub enum Changeover {
    /// The same for any change of type.
    Any(Distribution),
    /// Indexed `[from][to]` by [`Spec::entities`]; `None` takes no time.
    Pairs(Vec<Vec<Option<Distribution>>>),
}

impl Changeover {
    /// The setup from one type to another, if it takes any.
    pub fn between(&self, from: usize, to: usize) -> Option<&Distribution> {
        if from == to {
            return None;
        }
        match self {
            Changeover::Any(d) => Some(d),
            Changeover::Pairs(pairs) => pairs[from][to].as_ref(),
        }
    }
}

/// A whole number of parts: always the same, drawn uniformly, or drawn from
/// values with their probabilities.
#[derive(Debug, Clone, PartialEq)]
pub enum Count {
    Fixed(u32),
    /// Each value from `min` to `max` (both included) equally likely.
    Uniform {
        min: u32,
        max: u32,
    },
    /// Values with their probabilities. `cumulative` rises to 1.
    Discrete {
        values: Arc<[u32]>,
        cumulative: Arc<[f64]>,
    },
}

impl Count {
    pub fn mean(&self) -> f64 {
        match *self {
            Count::Fixed(n) => f64::from(n),
            Count::Uniform { min, max } => (f64::from(min) + f64::from(max)) / 2.0,
            Count::Discrete {
                ref values,
                ref cumulative,
            } => {
                let mut before = 0.0;
                values
                    .iter()
                    .zip(cumulative.iter())
                    .map(|(v, c)| {
                        let p = c - before;
                        before = *c;
                        f64::from(*v) * p
                    })
                    .sum()
            }
        }
    }
}

/// When a source's parts arrive.
#[derive(Debug, Clone, PartialEq)]
pub enum Arrivals {
    /// A time between arrivals. The first part arrives at time 0, and at
    /// the start of each shift.
    Interarrival(Distribution),
    /// Ordered to keep a queue stocked (see [`Restock`]).
    Restock(Restock),
    /// A rate that changes with the time of day, the same every day, or
    /// with the time of the week (`weekly`, from a file of rates by weekday,
    /// #316): a Poisson process with this rate. Periods are (start, end,
    /// parts per second), in seconds from midnight (from Monday's midnight
    /// when weekly), sorted and not overlapping; the rate is zero outside them.
    ///
    /// `day_factor` multiplies the rate all day: a formula of the date and
    /// the variables' starting values, worked out at each midnight (#316).
    Profile {
        periods: Vec<(f64, f64, f64)>,
        weekly: bool,
        day_factor: Option<Expr>,
    },
    /// Arrival times replayed from data, in seconds from the start of the
    /// run (warm-up included), sorted. Every replication sees the same
    /// arrivals; there are none after the last.
    Trace(Arc<[f64]>),
}

/// A source that orders parts to keep a queue stocked. Its *stock
/// position* is what the queue holds, plus what the source has created that
/// hasn't got to the queue yet, plus what's on order. When the position is
/// at or below `reorder_point`, it orders: deliveries come after the lead
/// time, all at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Restock {
    /// Index into [`Spec::conveyors`]: the queue it keeps stocked.
    pub queue: usize,
    pub reorder_point: u32,
    pub quantity: OrderQuantity,
    pub lead_time: Distribution,
    /// Check every this long (from time 0) instead of after every part
    /// that leaves the queue.
    pub review_every: Option<SimTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderQuantity {
    /// Order this many, as often as needed to get above the reorder point.
    Fixed(u32),
    /// Order enough to bring the position up to this.
    UpTo(u32),
}

impl Arrivals {
    /// Arrivals a profile expects between two times, in seconds: its
    /// rate summed over the time.
    pub fn expected_between(periods: &[(f64, f64, f64)], weekly: bool, from: f64, to: f64) -> f64 {
        let cycle = if weekly { 7.0 } else { 1.0 } * 24.0 * 3600.0;
        let first = (from / cycle).floor() as i64;
        let last = (to / cycle).floor() as i64;
        let mut sum = 0.0;
        for k in first..=last {
            let base = k as f64 * cycle;
            for &(s, e, rate) in periods {
                let overlap = (base + e).min(to) - (base + s).max(from);
                if overlap > 0.0 {
                    sum += overlap * rate;
                }
            }
        }
        sum
    }

    /// Parts per second at `t`, for a profile.
    pub fn rate_at(periods: &[(f64, f64, f64)], weekly: bool, t: SimTime) -> f64 {
        let cycle = if weekly { 7.0 } else { 1.0 } * 24.0 * 3600.0;
        let clock = t.as_secs_f64().rem_euclid(cycle);
        periods
            .iter()
            .find(|&&(s, e, _)| s <= clock && clock < e)
            .map_or(0.0, |&(_, _, rate)| rate)
    }
}

/// What a source does with a new part when its output conveyor is full.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhenBlocked {
    /// The source stops until the conveyor has room.
    Wait,
    /// The part is discarded and counted as a lost arrival.
    Drop,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub name: String,
    /// Slots; with `capacity_by_time`, the most there are at any time.
    pub capacity: u32,
    /// Slots open by time of day; `None` is always `capacity`.
    pub capacity_by_time: Option<CapacityProfile>,
    pub process_time: PerType<Timing>,
    /// Resource units needed to process a part: (index into
    /// [`Spec::resources`], units), all taken at once.
    pub needs: Vec<(usize, u32)>,
    /// Resource units each part takes as it starts here and keeps until a
    /// server in `gives_back` is done with it: (index into
    /// [`Spec::resources`], units). Taken together with `needs`.
    pub takes: Vec<(usize, u32)>,
    /// Resources (indices into [`Spec::resources`]) whose units a part
    /// carries that it gives back when its processing here finishes.
    pub gives_back: Vec<usize>,
    /// Its processing adds value (Arena's VA time); otherwise it's
    /// processing that doesn't (NVA).
    pub value_added: bool,
    /// Index into [`Spec::schedules`]; `None` works all the time.
    pub schedule: Option<usize>,
    /// One part at a time, batches, or assembly.
    pub kind: ServerKind,
    /// A batch server's start with fewer parts than its batch: once the
    /// first part collected has waited this long.
    pub batch_wait: Option<BatchWait>,
    /// After processing, each part becomes this many parts of each type
    /// (an index into [`Spec::entities`]), in this order; they leave one by
    /// one, as one group (#321). Empty: no split. Only the first count is
    /// at least 1; the others may be 0.
    pub splits_into: Vec<(usize, Count)>,
    /// Setup time when a slot starts a part of another type than its last.
    pub changeover: Option<Changeover>,
    pub failures: Vec<Failure>,
    /// Indices into [`Spec::conveyors`]. In priority order for
    /// [`InputRule::Priority`], otherwise in file order.
    pub inputs: Vec<usize>,
    pub input_rule: InputRule,
    /// Indices into [`Spec::conveyors`], in file order.
    pub outputs: Vec<usize>,
    pub routing: Routing,
    /// Attributes and variables set when a part's processing finishes,
    /// before it picks its way out (and before a split, whose parts inherit
    /// them).
    pub sets: Vec<(SetTarget, Expr)>,
    /// Signals sent when a part's processing finishes, after `sets`.
    pub signals: Vec<usize>,
    /// Each part, as its processing starts, takes the parts waiting in a
    /// queue that ends here, up to a number, and carries them on (#223):
    /// a bus collecting riders. Not one of `inputs`.
    pub picks_up: Option<PickUp>,
    /// When a part's processing finishes, the parts it carries leave here by
    /// this queue (#223), not one of `outputs`; the part itself goes on.
    pub drops_off: Option<usize>,
}

impl Server {
    /// The resources it needs or takes, each once, in the model's order.
    pub fn resources_used(&self) -> Vec<usize> {
        let mut used: Vec<usize> = Vec::new();
        for &(r, _) in self.needs.iter().chain(&self.takes) {
            if !used.contains(&r) {
                used.push(r);
            }
        }
        used
    }
}

/// Where a server's parts pick up others, and how many each carries at most.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PickUp {
    /// A queue that ends at the server (an index into [`Spec::conveyors`]).
    pub from: usize,
    pub up_to: u32,
}

/// Which part types can get to each object (indexed by object, then by
/// [`Spec::entities`]): what sources create, followed through `by_type`
/// routes, `by_condition` routes that test the type (`type == loan`) and
/// assemblies (which send out what they make).
#[derive(Debug, Clone, PartialEq)]
pub struct TypesAt {
    pub sources: Vec<Vec<bool>>,
    pub servers: Vec<Vec<bool>>,
    pub sinks: Vec<Vec<bool>>,
    /// Which part types travel on each conveyor or queue.
    pub conveyors: Vec<Vec<bool>>,
}

impl Spec {
    /// Equal bins over the whole run, warm-up included, for following a
    /// value over time (the warm-up check, variables and `track` measures):
    /// their width in seconds and how many. 120 bins; with shifts, days,
    /// since the value then follows the week.
    pub fn path_bins(&self) -> (f64, usize) {
        const DAY: f64 = 86_400.0;
        let e = &self.experiment;
        let end = (e.warmup + e.run_length).as_secs_f64();
        if self.schedules.is_empty() {
            (end / 120.0, 120)
        } else {
            (DAY, (end / DAY).ceil().max(1.0) as usize)
        }
    }
}

impl Spec {
    /// A rate profile's `day_factor` on each day of the run, from day 0 (none
    /// without one), as the formula gives it: worked out at each midnight,
    /// with the variables' starting values.
    pub fn day_factors(&self, source: &Source) -> impl Iterator<Item = f64> {
        let factor = match &source.arrivals {
            Arrivals::Profile { day_factor, .. } => day_factor.as_ref(),
            _ => None,
        };
        let variables: Vec<f64> = self
            .variables
            .iter()
            .map(|v| v.initial)
            .chain(self.readings.iter().map(|_| 0.0))
            .collect();
        // The formula never draws (the model refuses it), so this stream is never used.
        let mut rng = Rng::stream(self.experiment.seed, 0, "unused");
        let end = self.experiment.warmup + self.experiment.run_length;
        let days = (end.as_secs_f64() / 86_400.0).ceil() as u64 + 1;
        factor.into_iter().flat_map(move |_| 0..days).map(move |d| {
            let midnight = SimTime::from_micros((d * 86_400_000_000) as i64);
            factor
                .expect("no days without one")
                .eval(&[], 0, midnight, &variables, &mut rng)
        })
    }

    /// Where a part of type `e` at `node` can go next: the type it leaves
    /// as (an assembly sends out what it makes, a split what it splits
    /// into) and the conveyors it may take, following `by_type` routes and
    /// `by_condition` routes that test the type. `None` at a sink.
    pub fn ways_out(&self, node: Node, e: usize) -> Option<Vec<(usize, Vec<usize>)>> {
        let (outputs, routing, out) = match node {
            Node::Source(i) => (&self.sources[i].outputs, &self.sources[i].routing, vec![e]),
            Node::Server(i) => {
                let s = &self.servers[i];
                let out = match (s.splits_into.as_slice(), &s.kind) {
                    ([], ServerKind::Assembly { makes, .. }) => vec![*makes],
                    ([], _) => vec![e],
                    (into, _) => into.iter().map(|&(t, _)| t).collect(),
                };
                (&s.outputs, &s.routing, out)
            }
            Node::Sink(_) => return None,
        };
        Some(
            out.into_iter()
                .map(|e| (e, next_ways(outputs, routing, e)))
                .collect(),
        )
    }
}

/// The conveyors a part of type `e` may take out of an object with these
/// outputs and routing.
fn next_ways(outputs: &[usize], routing: &Routing, e: usize) -> Vec<usize> {
    match routing {
        Routing::ByType(routes) => routes.get(e).copied().flatten().into_iter().collect(),
        Routing::ByCondition(routes) => routes_for_type(routes, e),
        // Every route open to the type: a type test that fails closes one.
        Routing::Among { routes, .. } => routes
            .iter()
            .filter(|(when, _)| {
                when.as_ref()
                    .is_none_or(|w| w.holds_for_type(e) != Some(false))
            })
            .map(|&(_, c)| c)
            .collect(),
        _ => outputs.to_vec(),
    }
}

impl Spec {
    pub fn types_at(&self) -> TypesAt {
        let n = self.entities.len();
        let mut at = TypesAt {
            sources: vec![vec![false; n]; self.sources.len()],
            servers: vec![vec![false; n]; self.servers.len()],
            sinks: vec![vec![false; n]; self.sinks.len()],
            conveyors: vec![vec![false; n]; self.conveyors.len()],
        };
        let mut stack: Vec<(Node, usize)> = Vec::new();
        for (i, s) in self.sources.iter().enumerate() {
            for &(e, _) in &s.creates {
                at.sources[i][e] = true;
                stack.push((Node::Source(i), e));
            }
        }
        while let Some((node, e)) = stack.pop() {
            for (e, next) in self.ways_out(node, e).into_iter().flatten() {
                // A part that gives up waiting in one queue may go on by its `on_give_up`.
                let mut next = next;
                let mut k = 0;
                while k < next.len() {
                    if let Some(g) = self.conveyors[next[k]].on_give_up
                        && !next.contains(&g)
                    {
                        next.push(g);
                    }
                    k += 1;
                }
                for c in next {
                    at.conveyors[c][e] = true;
                    // Parts picked up ride on, and leave by a drop-off (#223).
                    if self.picked_from(c) {
                        for d in self.servers.iter().filter_map(|s| s.drops_off) {
                            if !at.conveyors[d][e] {
                                at.conveyors[d][e] = true;
                                let seen = match self.conveyors[d].to {
                                    Node::Server(s) => &mut at.servers[s][e],
                                    Node::Sink(s) => &mut at.sinks[s][e],
                                    Node::Source(_) => continue,
                                };
                                if !*seen {
                                    *seen = true;
                                    stack.push((self.conveyors[d].to, e));
                                }
                            }
                        }
                        continue;
                    }
                    let seen = match self.conveyors[c].to {
                        Node::Server(s) => &mut at.servers[s][e],
                        Node::Sink(s) => &mut at.sinks[s][e],
                        Node::Source(_) => continue,
                    };
                    if !*seen {
                        *seen = true;
                        stack.push((self.conveyors[c].to, e));
                    }
                }
            }
        }
        at
    }
}

impl Spec {
    /// Whether a server picks up parts from this queue (#223).
    pub fn picked_from(&self, conveyor: usize) -> bool {
        self.servers
            .iter()
            .any(|s| s.picks_up.is_some_and(|p| p.from == conveyor))
    }
}

/// The routes of a `by_condition` routing a part of type `e` may take: in
/// order, up to the first whose condition surely holds for it. A condition
/// that only tests the type (`type == loan`) decides; one that tests
/// anything else might go either way, so its route is kept and the search
/// goes on.
fn routes_for_type(routes: &[(Option<Expr>, usize)], e: usize) -> Vec<usize> {
    let mut taken = Vec::new();
    for (condition, c) in routes {
        match condition
            .as_ref()
            .map_or(Some(true), |x| x.holds_for_type(e))
        {
            Some(false) => {}
            Some(true) => {
                taken.push(*c);
                break;
            }
            None => taken.push(*c),
        }
    }
    taken
}

impl Expr {
    /// The formulas directly inside this one.
    pub fn children(&self) -> Vec<&Expr> {
        match self {
            Expr::Value(_)
            | Expr::Seconds(_)
            | Expr::Attribute(_)
            | Expr::Variable(_)
            | Expr::Reading(_)
            | Expr::Now
            | Expr::Calendar { .. }
            | Expr::Draw { .. }
            | Expr::IsType(_)
            | Expr::Lookup { .. } => Vec::new(),
            Expr::Neg(x) | Expr::Not(x) | Expr::Floor(x) => vec![x],
            Expr::If(c, a, b) => vec![c, a, b],
            Expr::Binary(_, a, b) => vec![a, b],
        }
    }

    /// Whether `test` holds for this formula or any formula inside it.
    pub fn any(&self, test: &mut dyn FnMut(&Expr) -> bool) -> bool {
        test(self) || self.children().into_iter().any(|x| x.any(test))
    }

    /// The formula with each part `change` gives a replacement for replaced
    /// (looking inside only the parts it leaves alone).
    pub fn map(&self, change: &mut dyn FnMut(&Expr) -> Option<Expr>) -> Expr {
        if let Some(new) = change(self) {
            return new;
        }
        let mut inner = |x: &Expr| Box::new(x.map(change));
        match self {
            Expr::Neg(x) => Expr::Neg(inner(x)),
            Expr::Not(x) => Expr::Not(inner(x)),
            Expr::Floor(x) => Expr::Floor(inner(x)),
            Expr::If(c, a, b) => {
                let c = inner(c);
                let a = inner(a);
                Expr::If(c, a, inner(b))
            }
            Expr::Binary(op, a, b) => {
                let a = inner(a);
                Expr::Binary(*op, a, inner(b))
            }
            leaf => leaf.clone(),
        }
    }

    /// Whether a truth formula holds for every part of type `e` (`Some(true)`),
    /// for none (`Some(false)`), or depends on more than the type (`None`).
    fn holds_for_type(&self, e: usize) -> Option<bool> {
        match self {
            Expr::IsType(t) => Some(*t == e),
            Expr::Not(x) => x.holds_for_type(e).map(|b| !b),
            Expr::Binary(BinaryOp::And, a, b) => match (a.holds_for_type(e), b.holds_for_type(e)) {
                (Some(false), _) | (_, Some(false)) => Some(false),
                (Some(true), Some(true)) => Some(true),
                _ => None,
            },
            Expr::Binary(BinaryOp::Or, a, b) => match (a.holds_for_type(e), b.holds_for_type(e)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            },
            Expr::If(c, a, b) => match c.holds_for_type(e) {
                Some(true) => a.holds_for_type(e),
                Some(false) => b.holds_for_type(e),
                None => match (a.holds_for_type(e), b.holds_for_type(e)) {
                    (Some(x), Some(y)) if x == y => Some(x),
                    _ => None,
                },
            },
            _ => None,
        }
    }
}

/// What a server does with the parts it takes in.
#[derive(Debug, Clone, PartialEq)]
pub enum ServerKind {
    /// Each part is processed on its own in a slot.
    Single,
    /// Collects this many parts, then processes them together: one process
    /// time, one set of resource units, one slot per part.
    Batch(u32),
    /// Collects a kit, (part type, count) per component, then processes it
    /// as one new part of type `makes`.
    Assembly {
        recipe: Vec<(usize, KitCount)>,
        makes: usize,
        /// The component type whose arrival time the new part keeps (the
        /// earliest of that type); `None` keeps the earliest of all.
        clock_of: Option<usize>,
        /// The kit is a group, not the recipe (`assembles: group`, #321):
        /// every part one split made, back together, whatever their types
        /// and number. `recipe` is then empty.
        by_group: bool,
    },
}

/// How many of a component a kit takes.
#[derive(Debug, Clone, PartialEq)]
pub enum KitCount {
    Fixed(u32),
    /// Worked out from the kit's timed part (`clock_of`, which the kit takes
    /// one of) when it's collected: rounded, and 0 when below (#316).
    Formula(Expr),
}

impl KitCount {
    /// The count when it's fixed; a formula's isn't known before the kit's
    /// timed part is collected.
    pub fn fixed(&self) -> Option<u32> {
        match self {
            KitCount::Fixed(n) => Some(*n),
            KitCount::Formula(_) => None,
        }
    }
}

/// When a batch server starts a batch that isn't full.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatchWait {
    /// How long the first part collected waits, at most, for the rest.
    pub max_wait: SimTime,
    /// The fewest parts it starts with (at least 1).
    pub min: u32,
}

/// A time each part gets: drawn from a distribution, or worked out by a
/// formula over the part.
#[derive(Debug, Clone, PartialEq)]
pub enum Timing {
    Draw(Distribution),
    /// A formula that gives a time, in seconds: it reads the part (its
    /// attributes, type and table values), the clock, the variables and
    /// the objects' state, and may draw. Below zero counts as zero.
    Formula(Expr),
}

impl Timing {
    /// Its mean, when it's the same for every part: a distribution's.
    pub fn mean(&self) -> Option<f64> {
        match self {
            Timing::Draw(d) => Some(d.mean()),
            Timing::Formula(_) => None,
        }
    }
}

/// A value that may differ by part type.
#[derive(Debug, Clone, PartialEq)]
pub enum PerType<T> {
    /// The same for every part type.
    Same(T),
    /// Indexed by part type ([`Spec::entities`]). `None` for types that
    /// never get here (checked when the model is loaded).
    ByType(Vec<Option<T>>),
}

impl<T> PerType<T> {
    /// The value for a part type. Panics for a type the model doesn't
    /// define here, which validation rules out.
    pub fn get(&self, entity: usize) -> &T {
        match self {
            PerType::Same(v) => v,
            PerType::ByType(values) => values[entity]
                .as_ref()
                .expect("validated: every part type that gets here has a value"),
        }
    }
}

/// How a source or server picks among its outgoing conveyors.
#[derive(Debug, Clone, PartialEq)]
pub enum Routing {
    /// One outgoing conveyor.
    Single,
    /// Chosen at random when the part is ready to leave, with one weight per
    /// output (summing to 1). The part then waits for that conveyor.
    Probability(Vec<f64>),
    /// Outputs in turn. The part waits for its turn's conveyor.
    RoundRobin,
    /// The first output, in order, with room. If none has room, the part
    /// takes whichever gets room first.
    FirstAvailable,
    /// The output holding the fewest parts, among those with room; ties go to
    /// the output listed first. If none has room, the part takes whichever
    /// gets room first.
    ShortestQueue,
    /// By part type: indexed by [`Spec::entities`], the conveyor (an index
    /// into [`Spec::conveyors`]) each type takes. `None` for types that never
    /// get here. The part waits for its conveyor.
    ByType(Vec<Option<usize>>),
    /// The first route whose condition holds, in order; the last has no
    /// condition and takes every other part. Each is (condition, an index
    /// into [`Spec::conveyors`]). The part waits for its conveyor.
    ByCondition(Vec<(Option<Expr>, usize)>),
    /// `first_available` or `shortest_queue` among the routes open to the
    /// part: those whose condition holds (or that have none), checked when
    /// it's ready to leave and each time it tries again. Each is
    /// (condition, an index into [`Spec::conveyors`]); at least one has no
    /// condition. With `line`, a route's count also takes in the parts at
    /// the server it leads to (the line behind and the one in service).
    Among {
        routes: Vec<(Option<Expr>, usize)>,
        shortest: bool,
        line: bool,
    },
}

/// How a server picks among parts waiting at the ends of its incoming
/// conveyors when it can take one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputRule {
    /// One incoming conveyor.
    Single,
    /// The part that reached the end of its conveyor first. Ties go to the
    /// input listed first.
    FirstCome,
    /// The first input, in the server's `inputs` order, with a part waiting.
    Priority,
    /// Inputs in turn, skipping inputs with nothing waiting.
    RoundRobin,
    /// The waiting part with the lowest value of this attribute (an index
    /// into [`Spec::attributes`]); ties go to the one that reached the end first.
    Lowest(usize),
    /// The waiting part with the highest value of this attribute.
    Highest(usize),
}

/// Which part a queue lets go next.
#[derive(Debug, Clone, PartialEq)]
pub enum QueueOrder {
    /// First in, first out.
    FirstIn,
    /// Last in, first out.
    LastIn,
    /// Lowest value of an attribute (an index into [`Spec::attributes`])
    /// first; ties first in, first out.
    Lowest(usize),
    Highest(usize),
    /// By part type: indexed by [`Spec::entities`], each type's rank (lower
    /// goes first); ties first in, first out.
    ByType(Vec<usize>),
    /// Lowest (or highest) value of a formula of the part's attributes and
    /// the variables, worked out as the part joins (Arena's Search); a
    /// condition's highest puts the parts it holds for first. Never draws.
    LowestOf(Expr),
    HighestOf(Expr),
}

impl QueueOrder {
    /// The value a part is ordered by, for the orders that compare values.
    pub fn key(
        &self,
        part_attributes: &[f64],
        entity: usize,
        now: crate::SimTime,
        variables: &[f64],
    ) -> Option<f64> {
        match self {
            QueueOrder::Lowest(a) | QueueOrder::Highest(a) => Some(part_attributes[*a]),
            QueueOrder::LowestOf(e) | QueueOrder::HighestOf(e) => {
                // Validated: these formulas draw nothing, so any stream will do.
                Some(e.eval(
                    part_attributes,
                    entity,
                    now,
                    variables,
                    &mut crate::rng::Rng::from_seed(0),
                ))
            }
            _ => None,
        }
    }

    /// Whether lower values go first.
    pub fn lowest_first(&self) -> bool {
        matches!(self, QueueOrder::Lowest(_) | QueueOrder::LowestOf(_))
    }
}

/// Cost rates the engine charges to each part as it goes, so a part's cost
/// can be split by what it was doing: processing that adds value, other
/// processing, travel and waiting. Set only when a model has costs and a
/// server that adds value. All per second.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartCosts {
    /// A part processing at a server, per second of setup and processing: a
    /// slot's rate on shift and busy (a batch's, split among its parts).
    pub servers: Vec<f64>,
    /// Each unit of a resource a server holds while it processes the part.
    pub resources: Vec<f64>,
    /// Each vehicle, from being sent for the parts to unloading them, split
    /// among the parts of the trip.
    pub vehicles: Vec<f64>,
    /// A part on a queue or a conveyor, per second, indexed like
    /// [`Spec::conveyors`].
    pub queues: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub name: String,
    /// Time between failures, measured on [`Failure::clock`], or parts
    /// between them (with [`FailureClock::Parts`], and only then).
    pub uptime: Uptime,
    pub downtime: Distribution,
    pub clock: FailureClock,
    pub on_failure: OnFailure,
    /// Resource units (indices into [`Spec::resources`], units) the repair
    /// holds, like a technician. The server is down while it waits for them;
    /// a waiting repair goes before parts.
    pub needs: Vec<(usize, u32)>,
}

/// What counts toward the next failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureClock {
    /// Only time spent processing.
    BusyTime,
    /// All simulated time, whatever the server is doing.
    ClockTime,
    /// Parts processed (a batch or a kit counts once). The server stops once
    /// the part that reaches the count is done.
    Parts,
}

/// How long a server works between two failures of one kind.
#[derive(Debug, Clone, PartialEq)]
pub enum Uptime {
    /// A time, on a [`FailureClock::BusyTime`] or [`FailureClock::ClockTime`] clock.
    Time(Distribution),
    /// A number of parts processed ([`FailureClock::Parts`]).
    Parts(Count),
}

/// What happens to a part being processed when the server fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnFailure {
    /// Processing continues with the remaining time after repair.
    Resume,
    /// Processing starts over after repair.
    Restart,
    /// The parts in hand are scrapped: they leave the model, lost (failures
    /// only, not preemption).
    Scrap,
}

/// A connection between two objects: an accumulating conveyor (parts queue
/// up at the end when the next object can't take them), or a queue.
///
/// A queue is a conveyor with no length and no spacing: parts are at its end
/// as soon as they get on and leave first in, first out, so the conveyor
/// rules (blocking, merging) apply unchanged.
#[derive(Debug, Clone, PartialEq)]
pub struct Conveyor {
    pub name: String,
    pub kind: ConnectionKind,
    pub from: Node,
    pub to: Node,
    /// Meters.
    pub length: f64,
    /// Meters per second.
    pub speed: f64,
    /// Minimum distance between parts, in meters.
    pub spacing: f64,
    /// Parts queue up at the end when the next object can't take the head
    /// (true), or the whole belt stops until it can (false). Conveyors only.
    pub accumulating: bool,
    /// Maximum number of parts on the conveyor: `floor(length / spacing)`.
    /// For a queue, its capacity (`u32::MAX` when unlimited).
    pub capacity: u32,
    /// Queues only: the wait a service level is measured against, in seconds.
    pub target_wait: Option<f64>,
    /// Queues only: parts in it when the run starts, as (type, count).
    pub starts_with: Option<(usize, u32)>,
    /// Queues only: which part it lets go next.
    pub order: QueueOrder,
    /// Queues only: how long a part waits before it gives up and leaves.
    pub patience: Option<PerType<Timing>>,
    /// Queues with a patience: the connection (an index into
    /// [`Spec::conveyors`], from the same object) a part that gives up
    /// takes instead of leaving the model; lost if it has no room.
    pub on_give_up: Option<usize>,
    /// Queues only: what keeps parts in it until they may go on.
    pub hold: Option<Hold>,
    /// Queues only: a part getting on ahead (by `order`) of a part in
    /// service at the server it feeds, with no slot free, takes that part's
    /// slot; the part goes back in line and, when it starts again, resumes
    /// what was left or restarts.
    pub preempts: Option<OnFailure>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionKind {
    Conveyor,
    Queue,
    /// Carried `distance` meters by a vehicle of one of these `fleets`
    /// (indices into [`Spec::vehicles`], at least one).
    Transport {
        fleets: Vec<usize>,
        distance: f64,
    },
}

/// Stations (servers, in flow order, one part each) that move their parts
/// on together every `takt`; a station that isn't done stops the line until
/// it is.
#[derive(Debug, Clone, PartialEq)]
pub struct PacedLine {
    pub name: String,
    /// Indices into [`Spec::servers`].
    pub stations: Vec<usize>,
    pub takt: SimTime,
}

/// Vehicles that carry parts along transports, one at a time.
#[derive(Debug, Clone, PartialEq)]
pub struct Fleet {
    pub name: String,
    pub count: u32,
    /// Meters per second, carrying parts.
    pub speed: f64,
    /// Meters per second, empty (to a pickup, or to park).
    pub empty_speed: f64,
    /// Where an idle vehicle drives to wait, the nearest of these; empty:
    /// it waits where it unloaded.
    pub park_at: Vec<Node>,
    pub load_time: Distribution,
    pub unload_time: Distribution,
    /// Where the vehicles are when the run starts.
    pub home: Node,
    /// Parts one vehicle carries on a trip.
    pub carries: u32,
    /// The longest a vehicle that isn't full waits where it loads for more
    /// parts of the same transport (zero: it leaves with what's ready).
    pub waits: SimTime,
    /// Index into [`Spec::schedules`]; `None` works around the clock.
    pub schedule: Option<usize>,
    /// Counted in time only, per vehicle.
    pub failures: Vec<Failure>,
    /// Breaks taken in turn (#315): how many vehicles are on duty at each
    /// time of day. `None`: all of them.
    pub breaks: Option<CapacityProfile>,
}

impl Conveyor {
    /// A queue between two objects; `None` capacity is unlimited.
    pub fn queue(
        name: String,
        from: Node,
        to: Node,
        capacity: Option<u32>,
        target_wait: Option<f64>,
    ) -> Conveyor {
        Conveyor {
            name,
            kind: ConnectionKind::Queue,
            from,
            to,
            length: 0.0,
            speed: 1.0,
            spacing: 0.0,
            accumulating: true,
            capacity: capacity.unwrap_or(u32::MAX),
            target_wait,
            starts_with: None,
            order: QueueOrder::FirstIn,
            patience: None,
            on_give_up: None,
            hold: None,
            preempts: None,
        }
    }

    /// A transport between two objects, carried by a vehicle of one of `fleets`.
    pub fn transport(
        name: String,
        from: Node,
        to: Node,
        capacity: Option<u32>,
        fleets: Vec<usize>,
        distance: f64,
    ) -> Conveyor {
        Conveyor {
            kind: ConnectionKind::Transport { fleets, distance },
            ..Conveyor::queue(name, from, to, capacity, None)
        }
    }

    pub fn is_queue(&self) -> bool {
        self.kind == ConnectionKind::Queue
    }

    /// The fleets and distance of a transport.
    pub fn transport_by(&self) -> Option<(&[usize], f64)> {
        match &self.kind {
            ConnectionKind::Transport { fleets, distance } => Some((fleets, *distance)),
            _ => None,
        }
    }

    /// A conveyor: it has a length, and is drawn along a path in the layout.
    /// Queues and transports are drawn straight between their objects.
    pub fn is_belt(&self) -> bool {
        self.kind == ConnectionKind::Conveyor
    }
}

impl Conveyor {
    /// Seconds for a part to travel the whole conveyor when nothing blocks it.
    pub fn transit_time(&self) -> f64 {
        self.length / self.speed
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sink {
    pub name: String,
    /// Variables set as each part arrives, in order.
    pub sets: Vec<(SetTarget, Expr)>,
    /// Signals sent as each part arrives, after `sets`.
    pub signals: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Experiment {
    pub replications: u32,
    pub warmup: SimTime,
    /// Measured time after the warm-up.
    pub run_length: SimTime,
    pub seed: u64,
    /// How narrow the key results' confidence intervals should be, as a
    /// share of the mean (0.05 for ±5%). Only reported; the run doesn't use it.
    pub precision: Option<f64>,
    /// How many times to resample the observed data and run again, to tell
    /// how much the data's sample size adds to the results' uncertainty.
    /// The engine doesn't use it: the run does.
    pub input_resamples: Option<u32>,
}

/// A distribution of durations. All parameters are in seconds.
#[derive(Debug, Clone, PartialEq)]
pub enum Distribution {
    Constant(f64),
    Exponential {
        mean: f64,
    },
    Uniform {
        min: f64,
        max: f64,
    },
    Triangular {
        min: f64,
        mode: f64,
        max: f64,
    },
    /// A beta over the same three numbers as a triangular, with less weight at
    /// the ends: see [`pert_shapes`].
    Pert {
        min: f64,
        mode: f64,
        max: f64,
    },
    /// `alpha` and `beta` are plain numbers: with both above 1 it has one
    /// peak, at 1 it's uniform, below 1 the ends are the likeliest.
    Beta {
        alpha: f64,
        beta: f64,
        min: f64,
        max: f64,
    },
    /// A normal with this mean and standard deviation, truncated at zero: a
    /// negative draw is drawn again, so the actual mean is a little above
    /// `mean` (see [`Distribution::mean`]). `mean` is positive.
    Normal {
        mean: f64,
        sd: f64,
    },
    /// Parameterized by the mean and standard deviation of the
    /// distribution itself, not of the underlying normal.
    Lognormal {
        mean: f64,
        sd: f64,
    },
    /// `shape` is a plain number: below 1 failures get rarer with age, 1 is
    /// exponential, above 1 is wear-out. `scale` is the characteristic life
    /// (63.2% fail before it).
    Weibull {
        shape: f64,
        scale: f64,
    },
    /// `shape` is a plain number; the mean is `shape × scale`.
    Gamma {
        shape: f64,
        scale: f64,
    },
    /// Continuous, from observed values: piecewise linear between them once
    /// sorted, each of the n − 1 gaps equally likely (Law's empirical
    /// distribution). `points` is sorted, with at least two values.
    Empirical {
        points: Arc<[f64]>,
    },
    /// Values with their probabilities. `cumulative` rises to 1.
    Discrete {
        values: Arc<[f64]>,
        cumulative: Arc<[f64]>,
    },
    /// A fixed time plus a draw: `5 min + gamma(2, 1 min)` is never under
    /// 5 minutes. `fixed` is positive.
    Shifted {
        fixed: f64,
        drawn: Box<Distribution>,
    },
}

/// The beta's shapes for a PERT: the mode weighs four times as much as each
/// end, which makes the mean (min + 4 mode + max) / 6.
pub fn pert_shapes(min: f64, mode: f64, max: f64) -> (f64, f64) {
    let peak = (mode - min) / (max - min);
    (1.0 + 4.0 * peak, 1.0 + 4.0 * (1.0 - peak))
}

impl Distribution {
    pub fn mean(&self) -> f64 {
        match *self {
            Distribution::Constant(value) => value,
            Distribution::Exponential { mean } => mean,
            Distribution::Uniform { min, max } => (min + max) / 2.0,
            Distribution::Triangular { min, mode, max } => (min + mode + max) / 3.0,
            Distribution::Pert { min, mode, max } => (min + 4.0 * mode + max) / 6.0,
            Distribution::Beta {
                alpha,
                beta,
                min,
                max,
            } => min + (max - min) * (alpha / (alpha + beta)),
            Distribution::Normal { mean, sd } => {
                // Truncated at zero: μ + σ φ(α) / (1 − Φ(α)), with α = −μ/σ.
                let alpha = -mean / sd;
                let pdf = (-alpha * alpha / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
                mean + sd * pdf / (1.0 - normal_cdf(alpha))
            }
            Distribution::Lognormal { mean, .. } => mean,
            Distribution::Weibull { shape, scale } => scale * ln_gamma(1.0 + 1.0 / shape).exp(),
            Distribution::Gamma { shape, scale } => shape * scale,
            Distribution::Empirical { ref points } => {
                let gaps = (points.len() - 1) as f64;
                points.windows(2).map(|w| (w[0] + w[1]) / 2.0).sum::<f64>() / gaps
            }
            Distribution::Discrete {
                ref values,
                ref cumulative,
            } => {
                let mut before = 0.0;
                values
                    .iter()
                    .zip(cumulative.iter())
                    .map(|(v, c)| {
                        let p = c - before;
                        before = *c;
                        v * p
                    })
                    .sum()
            }
            Distribution::Shifted { fixed, ref drawn } => fixed + drawn.mean(),
        }
    }
}

#[cfg(test)]
mod calendar_tests {
    use super::*;

    #[test]
    fn dates_and_days_agree() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        // Every day from 1900 to 2100 goes there and back.
        let start = days_from_civil(1900, 1, 1);
        for d in start..start + 200 * 366 {
            let (y, m, day) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, day), d);
            assert!(day <= days_in_month(y, m));
        }
        assert_eq!(civil_from_days(days_from_civil(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        let first = days_from_civil(2027, 3, 1);
        let at = |days: i64| first + days;
        assert_eq!(CalendarField::DayOfMonth.of(at(30)), 31.0);
        assert_eq!(CalendarField::DayOfMonth.of(at(31)), 1.0);
        assert_eq!(CalendarField::Month.of(at(31)), 4.0);
        assert_eq!(CalendarField::DaysInMonth.of(at(31)), 30.0);
    }
}

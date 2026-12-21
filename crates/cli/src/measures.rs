//! The measures a run reports, one value per replication, in standard units.

use simulancer_engine::ReplicationResult;
use simulancer_engine::spec::{
    self, Arrivals, MeasureKind, OnFailure, PartFilter, Place, ServerKind, Spec, WhenBlocked,
};
use simulancer_model::{Costs, Outputs, SummaryItem, ThroughputPer, TimeCost};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Seconds,
    /// 0 to 1; shown as a percentage.
    Fraction,
    Parts,
    PartsPerHour,
    PartsPerDay,
    PartsPerWeek,
    /// Per hour of a schedule's working time (`outputs.throughput_per`).
    PartsPerWorkingHour,
    Count,
    /// An amount in the model's currency (`cost:` rates).
    Money,
    /// The same per period, like throughput (`outputs.throughput_per`).
    MoneyPerHour,
    MoneyPerDay,
    MoneyPerWeek,
    MoneyPerWorkingHour,
}

impl Unit {
    /// How the unit is written in result files.
    pub fn file_name(self) -> &'static str {
        match self {
            Unit::Seconds => "s",
            Unit::Fraction => "fraction",
            Unit::Parts => "parts",
            Unit::PartsPerHour => "parts/h",
            Unit::PartsPerDay => "parts/day",
            Unit::PartsPerWeek => "parts/week",
            Unit::PartsPerWorkingHour => "parts/working h",
            Unit::Count => "count",
            Unit::Money => "cost",
            Unit::MoneyPerHour => "cost/h",
            Unit::MoneyPerDay => "cost/day",
            Unit::MoneyPerWeek => "cost/week",
            Unit::MoneyPerWorkingHour => "cost/working h",
        }
    }
}

impl serde::Serialize for Unit {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.file_name())
    }
}

#[derive(Debug, Clone)]
pub struct Measure {
    pub object_type: &'static str,
    pub object: String,
    pub name: String,
    pub unit: Unit,
    /// One value per replication; NaN where undefined.
    pub values: Vec<f64>,
}

/// Seconds in a week, for "overtime per week".
const WEEK: f64 = 7.0 * 24.0 * 3600.0;

/// Extracts the measures selected in the model's `outputs.summary`, grouped
/// by object in the order sources, servers, resources, queues, conveyors,
/// sinks, then the model's own measures (`measures:`, always reported).
/// Throughputs are per `outputs.throughput_per`. With `cost:` rates, each
/// object's cost joins its other measures, and the model's total cost and
/// cost per part come last.
pub fn collect(spec: &Spec, outputs: &Outputs, results: &[ReplicationResult]) -> Vec<Measure> {
    let mut out = collect_selected(spec, outputs, results);
    if outputs.energy.any() {
        for m in energy(spec, outputs, results) {
            let at = out
                .iter()
                .rposition(|o| o.object_type == m.object_type && o.object == m.object)
                .map_or(out.len(), |i| i + 1);
            out.insert(at, m);
        }
    }
    if outputs.costs.any() || (outputs.energy.any() && outputs.energy.price.is_some()) {
        for m in costs(spec, outputs, results) {
            // After the object's last measure, or at the end.
            let at = out
                .iter()
                .rposition(|o| o.object_type == m.object_type && o.object == m.object)
                .map_or(out.len(), |i| i + 1);
            out.insert(at, m);
        }
    }
    out
}

/// Hours counted per period, and the units of a throughput and a cost
/// counted per it: an amount over the measured period, as a rate, is
/// `amount / measured × 3600 × hours`.
fn per_period(spec: &Spec, outputs: &Outputs) -> (f64, Unit, Unit) {
    let e = &spec.experiment;
    match outputs.throughput_per {
        ThroughputPer::Hour => (1.0, Unit::PartsPerHour, Unit::MoneyPerHour),
        ThroughputPer::Day => (24.0, Unit::PartsPerDay, Unit::MoneyPerDay),
        ThroughputPer::Week => (168.0, Unit::PartsPerWeek, Unit::MoneyPerWeek),
        ThroughputPer::WorkingHour(schedule) => {
            let on = spec.schedules[schedule]
                .on_time(e.warmup, e.warmup + e.run_length)
                .as_secs_f64();
            // Per working hour: the measured period's length over its working hours.
            (
                e.run_length.as_secs_f64() / on.max(f64::MIN_POSITIVE),
                Unit::PartsPerWorkingHour,
                Unit::MoneyPerWorkingHour,
            )
        }
    }
}

/// One replication's value of a measure.
type Of<'a> = Box<dyn Fn(&ReplicationResult) -> f64 + 'a>;

/// Whether a part type holds several units (`units: 12`), so results per
/// unit mean something (#318).
fn has_units(spec: &Spec) -> bool {
    spec.units.iter().any(|u| *u != 1)
}

/// Units in the parts that left through this sink.
fn units_out(spec: &Spec, sink: &simulancer_engine::results::SinkResult) -> f64 {
    sink.by_type
        .iter()
        .zip(&spec.units)
        .map(|(t, u)| t.exited as f64 * f64::from(*u))
        .sum()
}

/// Units in every part shipped.
fn units_shipped(spec: &Spec, r: &ReplicationResult) -> f64 {
    r.sinks.iter().map(|s| units_out(spec, s)).sum()
}

/// What each object with `cost:` rates cost, and the model's total and cost
/// per part shipped, over each replication's measured period.
/// Each server's and fleet's mean power (kW) from the share of time in each
/// state, the model's, and the energy per part shipped (kWh).
fn energy_parts(spec: &Spec, outputs: &Outputs) -> Vec<(&'static str, String, Of<'static>)> {
    let mut parts: Vec<(&'static str, String, Of)> = Vec::new();
    for (i, p) in outputs.energy.servers.iter().enumerate() {
        let Some(p) = *p else { continue };
        let s = &spec.servers[i];
        let units = match s.kind {
            ServerKind::Batch(n) => f64::from(s.capacity) / f64::from(n),
            _ => f64::from(s.capacity),
        };
        parts.push((
            "server",
            s.name.clone(),
            Box::new(move |r: &ReplicationResult| {
                let s = &r.servers[i];
                let on = 1.0 - s.off_shift;
                units
                    * (on
                        * (p.working * s.busy
                            + p.idle * (s.idle + s.blocked)
                            + p.failed * s.failed)
                        + p.off * s.off_shift)
            }),
        ));
    }
    for (i, p) in outputs.energy.vehicles.iter().enumerate() {
        let Some(p) = *p else { continue };
        let units = f64::from(spec.vehicles[i].count);
        parts.push((
            "vehicles",
            spec.vehicles[i].name.clone(),
            Box::new(move |r: &ReplicationResult| {
                let v = &r.vehicles[i];
                let on = 1.0 - v.off_shift;
                let idle = (1.0 - v.busy - v.failed).max(0.0);
                units
                    * (on * (p.working * v.busy + p.idle * idle + p.failed * v.failed)
                        + p.off * v.off_shift)
            }),
        ));
    }
    parts
}

fn energy(spec: &Spec, outputs: &Outputs, results: &[ReplicationResult]) -> Vec<Measure> {
    let parts = energy_parts(spec, outputs);
    let mut out: Vec<Measure> = parts
        .iter()
        .map(|(object_type, object, f)| Measure {
            object_type,
            object: object.clone(),
            name: "mean power (kW)".into(),
            unit: Unit::Count,
            values: results.iter().map(f).collect(),
        })
        .collect();
    let total = |r: &ReplicationResult| parts.iter().map(|(_, _, f)| f(r)).sum::<f64>();
    out.push(Measure {
        object_type: "model",
        object: "model".into(),
        name: "mean power (kW)".into(),
        unit: Unit::Count,
        values: results.iter().map(total).collect(),
    });
    out.push(Measure {
        object_type: "model",
        object: "model".into(),
        name: "energy per part (kWh)".into(),
        unit: Unit::Count,
        values: results
            .iter()
            .map(|r| {
                let shipped: u64 = r.sinks.iter().map(|s| s.exited).sum();
                total(r) * r.measured / 3600.0 / shipped as f64
            })
            .collect(),
    });
    if has_units(spec) {
        out.push(Measure {
            object_type: "model",
            object: "model".into(),
            name: "energy per unit (kWh)".into(),
            unit: Unit::Count,
            values: results
                .iter()
                .map(|r| total(r) * r.measured / 3600.0 / units_shipped(spec, r))
                .collect(),
        });
    }
    out
}

fn costs(spec: &Spec, outputs: &Outputs, results: &[ReplicationResult]) -> Vec<Measure> {
    let (period_hours, _, per_unit) = per_period(spec, outputs);
    let Costs {
        sources,
        servers,
        resources,
        vehicles,
        conveyors,
    } = &outputs.costs;
    // Units of capacity (the most there are, with a capacity by time of
    // day); the shares of their unit-time on duty (on shift or in overtime)
    // and on duty in overtime; the share of on-duty time busy; hours
    // measured. With a capacity by time of day, off shift counts the units
    // off duty, so each period is charged for the units it has.
    let time_cost = |c: &TimeCost, units: f64, on: f64, overtime: f64, busy: f64, hours: f64| {
        let regular = (on - overtime).max(0.0);
        units
            * hours
            * (c.per_hour * regular + c.overtime_per_hour * overtime + c.busy_per_hour * busy * on)
    };
    // Each object's cost over the measured period.
    let mut parts: Vec<(&'static str, &str, Of)> = Vec::new();
    for (i, c) in sources.iter().enumerate() {
        let Some(c) = *c else { continue };
        parts.push((
            "source",
            &spec.sources[i].name,
            Box::new(move |r: &ReplicationResult| {
                let s = &r.sources[i];
                c.per_part * (s.created - s.lost) as f64 + c.per_order * s.orders as f64
            }),
        ));
    }
    for (i, c) in servers.iter().enumerate() {
        let Some(c) = *c else { continue };
        let s = &spec.servers[i];
        // A batch server's unit is one batch.
        let units = match s.kind {
            ServerKind::Batch(n) => f64::from(s.capacity) / f64::from(n),
            _ => f64::from(s.capacity),
        };
        parts.push((
            "server",
            &s.name,
            Box::new(move |r: &ReplicationResult| {
                let s = &r.servers[i];
                let hours = r.measured / 3600.0;
                time_cost(
                    &c,
                    units,
                    1.0 - s.off_shift,
                    s.overtime_on_duty,
                    s.busy,
                    hours,
                )
            }),
        ));
    }
    for (i, c) in resources.iter().enumerate() {
        let Some(c) = *c else { continue };
        let units = f64::from(spec.resources[i].capacity);
        parts.push((
            "resource",
            &spec.resources[i].name,
            Box::new(move |r: &ReplicationResult| {
                let res = &r.resources[i];
                let hours = r.measured / 3600.0;
                time_cost(
                    &c,
                    units,
                    1.0 - res.off_shift,
                    res.overtime_on_duty,
                    res.busy,
                    hours,
                )
            }),
        ));
    }
    for (i, c) in conveyors.iter().enumerate() {
        let Some(c) = *c else { continue };
        parts.push((
            if spec.conveyors[i].is_queue() {
                "queue"
            } else {
                "conveyor"
            },
            &spec.conveyors[i].name,
            Box::new(move |r: &ReplicationResult| {
                (c.per_hour + c.per_part_hour * r.conveyors[i].mean_parts) * r.measured / 3600.0
            }),
        ));
    }
    for (i, c) in vehicles.iter().enumerate() {
        let Some(c) = *c else { continue };
        let units = f64::from(spec.vehicles[i].count);
        parts.push((
            "vehicles",
            &spec.vehicles[i].name,
            Box::new(move |r: &ReplicationResult| {
                let v = &r.vehicles[i];
                time_cost(
                    &c,
                    units,
                    1.0 - v.off_shift,
                    0.0,
                    v.busy,
                    r.measured / 3600.0,
                )
            }),
        ));
    }
    // Energy at its price: the kW of every object that has a power, over the hours measured.
    if let Some(price) = outputs.energy.price {
        let power = energy_parts(spec, outputs);
        if !power.is_empty() {
            parts.push((
                "energy",
                "energy",
                Box::new(move |r: &ReplicationResult| {
                    price * power.iter().map(|(_, _, f)| f(r)).sum::<f64>() * r.measured / 3600.0
                }),
            ));
        }
    }
    let rate = |amount: f64, r: &ReplicationResult| amount / r.measured * 3600.0 * period_hours;
    let mut out: Vec<Measure> = parts
        .iter()
        .map(|(object_type, object, f)| Measure {
            object_type,
            object: object.to_string(),
            name: "cost".into(),
            unit: per_unit,
            values: results.iter().map(|r| rate(f(r), r)).collect(),
        })
        .collect();
    let total = |r: &ReplicationResult| parts.iter().map(|(_, _, f)| f(r)).sum::<f64>();
    // With a server that adds value: what each part leaving at a sink cost,
    // split by what it was doing, and what no part was charged.
    if spec.part_costs.is_some() {
        for (i, sink) in spec.sinks.iter().enumerate() {
            for (k, name) in [
                "value-added cost",
                "other processing cost",
                "travel cost",
                "waiting cost",
            ]
            .into_iter()
            .enumerate()
            {
                out.push(Measure {
                    object_type: "sink",
                    object: sink.name.clone(),
                    name: name.into(),
                    unit: Unit::Money,
                    values: results
                        .iter()
                        .map(|r| {
                            let t = &r.sinks[i].cost[k];
                            if t.count > 0 { t.mean() } else { f64::NAN }
                        })
                        .collect(),
                });
            }
        }
        out.push(Measure {
            object_type: "model",
            object: "model".into(),
            name: "cost not on parts".into(),
            unit: per_unit,
            values: results
                .iter()
                .map(|r| rate((total(r) - r.charged_to_parts).max(0.0), r))
                .collect(),
        });
    }
    out.push(Measure {
        object_type: "model",
        object: "model".into(),
        name: "total cost".into(),
        unit: per_unit,
        values: results.iter().map(|r| rate(total(r), r)).collect(),
    });
    out.push(Measure {
        object_type: "model",
        object: "model".into(),
        name: "cost per part".into(),
        unit: Unit::Money,
        values: results
            .iter()
            .map(|r| {
                let shipped: u64 = r.sinks.iter().map(|s| s.exited).sum();
                total(r) / shipped as f64
            })
            .collect(),
    });
    if has_units(spec) {
        out.push(Measure {
            object_type: "model",
            object: "model".into(),
            name: "cost per unit".into(),
            unit: Unit::Money,
            values: results
                .iter()
                .map(|r| total(r) / units_shipped(spec, r))
                .collect(),
        });
    }
    out
}

fn collect_selected(spec: &Spec, outputs: &Outputs, results: &[ReplicationResult]) -> Vec<Measure> {
    let wants = |item| outputs.summary.contains(&item);
    // Parts counted over the measured period, as a rate.
    let (hours, per_unit, _) = per_period(spec, outputs);
    let rate = move |count: u64, r: &ReplicationResult| count as f64 / r.measured * 3600.0 * hours;
    let types_at = spec.types_at();
    let mut out = Vec::new();
    let mut add =
        |object_type, object: &str, name: &str, unit, f: &dyn Fn(&ReplicationResult) -> f64| {
            out.push(Measure {
                object_type,
                object: object.to_string(),
                name: name.to_string(),
                unit,
                values: results.iter().map(f).collect(),
            });
        };

    if wants(SummaryItem::SourceBlockedTime) {
        for (i, s) in spec.sources.iter().enumerate() {
            if matches!(s.arrivals, Arrivals::Restock(_)) {
                add("source", &s.name, "orders placed", Unit::Count, &|r| {
                    r.sources[i].orders as f64
                });
                add("source", &s.name, "on order", Unit::Parts, &|r| {
                    r.sources[i].on_order
                });
            }
            match s.when_blocked {
                WhenBlocked::Wait => {
                    add("source", &s.name, "blocked", Unit::Fraction, &|r| {
                        r.sources[i].blocked
                    });
                    // The arrivals that didn't happen while it waited, at its rate (#318).
                    if matches!(
                        s.arrivals,
                        Arrivals::Interarrival(_) | Arrivals::Profile { .. }
                    ) {
                        add("source", &s.name, "held back", Unit::Count, &|r| {
                            r.sources[i].held_back
                        });
                    }
                }
                WhenBlocked::Drop => add("source", &s.name, "lost", Unit::Fraction, &|r| {
                    r.sources[i].lost as f64 / r.sources[i].created as f64
                }),
            }
        }
    }
    if wants(SummaryItem::ServerStates) {
        for (i, s) in spec.servers.iter().enumerate() {
            add("server", &s.name, "idle", Unit::Fraction, &|r| {
                r.servers[i].idle
            });
            add("server", &s.name, "busy", Unit::Fraction, &|r| {
                r.servers[i].busy
            });
            add("server", &s.name, "blocked", Unit::Fraction, &|r| {
                r.servers[i].blocked
            });
            // Off shift, or closed by a capacity by time of day.
            if s.schedule.is_some() || s.capacity_by_time.is_some() {
                add("server", &s.name, "off shift", Unit::Fraction, &|r| {
                    r.servers[i].off_shift
                });
            }
            if s.schedule.is_some_and(|k| spec.schedules[k].finish_work) {
                add(
                    "server",
                    &s.name,
                    "overtime per week",
                    Unit::Seconds,
                    &|r| r.servers[i].overtime * WEEK,
                );
            }
            if !s.needs.is_empty() {
                add(
                    "server",
                    &s.name,
                    "waiting for resources",
                    Unit::Fraction,
                    &|r| r.servers[i].waiting_for_resources,
                );
                // Split by resource when it uses several (#318).
                let used = s.resources_used();
                if used.len() > 1 {
                    for (k, &r) in used.iter().enumerate() {
                        add(
                            "server",
                            &s.name,
                            &format!("waiting only for {}", spec.resources[r].name),
                            Unit::Fraction,
                            &|x| x.servers[i].waiting_for[k].1,
                        );
                    }
                    add(
                        "server",
                        &s.name,
                        "waiting for several at once",
                        Unit::Fraction,
                        &|x| x.servers[i].waiting_for_several,
                    );
                }
            }
            if s.changeover.is_some() {
                add("server", &s.name, "changeover", Unit::Fraction, &|r| {
                    r.servers[i].changeover
                });
                add("server", &s.name, "changeovers", Unit::Count, &|r| {
                    r.servers[i].changeovers as f64
                });
            }
            if !s.failures.is_empty() {
                add("server", &s.name, "failed", Unit::Fraction, &|r| {
                    r.servers[i].failed
                });
                add("server", &s.name, "failures", Unit::Count, &|r| {
                    r.servers[i].failures as f64
                });
                // Measured, with the wait for a technician: the model's
                // downtime is only the repair.
                add("server", &s.name, "mean stop", Unit::Seconds, &|r| {
                    r.servers[i].mean_stop.unwrap_or(f64::NAN)
                });
                if s.failures.iter().any(|f| f.on_failure == OnFailure::Scrap) {
                    add("server", &s.name, "scrapped", Unit::Count, &|r| {
                        r.servers[i].scrapped as f64
                    });
                }
            }
            // Fed by a queue whose urgent parts take it from others.
            if spec
                .conveyors
                .iter()
                .any(|c| c.preempts.is_some() && c.to == simulancer_engine::spec::Node::Server(i))
            {
                add("server", &s.name, "preempted", Unit::Count, &|r| {
                    r.servers[i].preempted as f64
                });
            }
        }
    }
    if wants(SummaryItem::ServerStates) {
        for (i, res) in spec.resources.iter().enumerate() {
            add("resource", &res.name, "busy", Unit::Fraction, &|r| {
                r.resources[i].busy
            });
            // Units that walk: the share of their time walking, and how far.
            if res.walks.is_some() {
                add("resource", &res.name, "walking", Unit::Fraction, &|r| {
                    r.resources[i].walking
                });
                add("resource", &res.name, "meters walked", Unit::Count, &|r| {
                    r.resources[i].walked
                });
            }
            if res.schedule.is_some() || res.capacity_by_time.is_some() {
                add("resource", &res.name, "off shift", Unit::Fraction, &|r| {
                    r.resources[i].off_shift
                });
                // Staff hours: every unit's time on duty (overtime included),
                // added up over the period measured.
                let units = f64::from(res.capacity);
                add(
                    "resource",
                    &res.name,
                    "hours on duty",
                    Unit::Seconds,
                    &move |r| units * (1.0 - r.resources[i].off_shift) * r.measured,
                );
            }
            if res.schedule.is_some_and(|k| spec.schedules[k].finish_work) {
                add(
                    "resource",
                    &res.name,
                    "overtime per week",
                    Unit::Seconds,
                    &|r| r.resources[i].overtime * WEEK,
                );
            }
        }
    }
    if wants(SummaryItem::ConveyorOccupancy) {
        for (i, c) in spec
            .conveyors
            .iter()
            .enumerate()
            .filter(|(_, c)| c.is_queue())
        {
            add("queue", &c.name, "mean parts", Unit::Parts, &|r| {
                r.conveyors[i].mean_parts
            });
            add("queue", &c.name, "max parts", Unit::Parts, &|r| {
                r.conveyors[i].max_parts as f64
            });
            add("queue", &c.name, "waiting time", Unit::Seconds, &|r| {
                r.conveyors[i].time.mean()
            });
            add(
                "queue",
                &c.name,
                "waiting time (90th percentile)",
                Unit::Seconds,
                &|r| {
                    r.conveyors[i]
                        .times
                        .as_ref()
                        .map_or(f64::NAN, |h| h.quantile(0.9))
                },
            );
            add("queue", &c.name, "longest wait", Unit::Seconds, &|r| {
                let t = &r.conveyors[i].time;
                if t.count == 0 { f64::NAN } else { t.max }
            });
            if c.target_wait.is_some() {
                add(
                    "queue",
                    &c.name,
                    "within target wait",
                    Unit::Fraction,
                    &|r| {
                        let c = &r.conveyors[i];
                        c.within_target as f64 / c.time.count as f64
                    },
                );
            }
            // With several part types waiting here, the wait of each.
            let waiting: Vec<usize> = (0..spec.entities.len())
                .filter(|&e| types_at.conveyors[i][e])
                .collect();
            if waiting.len() > 1 {
                for &e in &waiting {
                    let of = &spec.entities[e];
                    add(
                        "queue",
                        &c.name,
                        &format!("waiting time of {of}"),
                        Unit::Seconds,
                        &|r| r.conveyors[i].time_by_type[e].mean(),
                    );
                    if c.target_wait.is_some() {
                        add(
                            "queue",
                            &c.name,
                            &format!("within target wait of {of}"),
                            Unit::Fraction,
                            &|r| {
                                let c = &r.conveyors[i];
                                c.within_target_by_type[e] as f64 / c.time_by_type[e].count as f64
                            },
                        );
                    }
                    if c.patience.is_some() {
                        add(
                            "queue",
                            &c.name,
                            &format!("gave up of {of}"),
                            Unit::Fraction,
                            &|r| {
                                let c = &r.conveyors[i];
                                let gave_up = c.gave_up_by_type[e];
                                gave_up as f64 / (gave_up + c.time_by_type[e].count) as f64
                            },
                        );
                    }
                }
            }
            if c.capacity != u32::MAX {
                add("queue", &c.name, "full", Unit::Fraction, &|r| {
                    r.conveyors[i].full
                });
            }
            // Parts taken out of service wait here again: that wait apart.
            if c.preempts.is_some() {
                add(
                    "queue",
                    &c.name,
                    "wait after preemption",
                    Unit::Seconds,
                    &|r| {
                        let t = &r.conveyors[i].requeued;
                        if t.count > 0 { t.mean() } else { f64::NAN }
                    },
                );
            }
            // Of those that left the line, the share that gave up waiting.
            if c.patience.is_some() {
                add("queue", &c.name, "gave up", Unit::Fraction, &|r| {
                    let c = &r.conveyors[i];
                    c.gave_up as f64 / (c.gave_up + c.time.count) as f64
                });
            }
            // A stock: how often it ran out.
            let stocked = c.starts_with.is_some()
                || spec
                    .sources
                    .iter()
                    .any(|s| matches!(&s.arrivals, Arrivals::Restock(r) if r.queue == i));
            if stocked {
                add("queue", &c.name, "empty", Unit::Fraction, &|r| {
                    r.conveyors[i].empty
                });
            }
            add("queue", &c.name, "throughput", per_unit, &|r| {
                rate(r.conveyors[i].entered, r)
            });
        }
        for (i, c) in spec.conveyors.iter().enumerate() {
            if c.transport_by().is_none() {
                continue;
            }
            add("transport", &c.name, "mean parts", Unit::Parts, &|r| {
                r.conveyors[i].mean_parts
            });
            add(
                "transport",
                &c.name,
                "waiting for pickup",
                Unit::Seconds,
                &|r| r.conveyors[i].pickup_wait.mean(),
            );
            add(
                "transport",
                &c.name,
                "waiting for pickup (90th percentile)",
                Unit::Seconds,
                &|r| {
                    r.conveyors[i]
                        .times
                        .as_ref()
                        .map_or(f64::NAN, |h| h.quantile(0.9))
                },
            );
            add(
                "transport",
                &c.name,
                "longest wait for pickup",
                Unit::Seconds,
                &|r| {
                    let t = &r.conveyors[i].pickup_wait;
                    if t.count == 0 { f64::NAN } else { t.max }
                },
            );
            if c.target_wait.is_some() {
                add(
                    "transport",
                    &c.name,
                    "picked up within target wait",
                    Unit::Fraction,
                    &|r| {
                        let c = &r.conveyors[i];
                        c.within_target as f64 / c.pickup_wait.count as f64
                    },
                );
            }
            add("transport", &c.name, "throughput", per_unit, &|r| {
                rate(r.conveyors[i].entered, r)
            });
        }
        for (i, l) in spec.lines.iter().enumerate() {
            add("line", &l.name, "stopped", Unit::Fraction, &|r| {
                r.lines[i].stopped
            });
            add("line", &l.name, "stops", Unit::Count, &|r| {
                r.lines[i].stops as f64
            });
            add("line", &l.name, "moves", Unit::Count, &|r| {
                r.lines[i].moves as f64
            });
            for (k, &station) in l.stations.iter().enumerate() {
                add(
                    "line",
                    &l.name,
                    &format!("stops caused by {}", spec.servers[station].name),
                    Unit::Count,
                    &|r| r.lines[i].stopped_by[k] as f64,
                );
            }
        }
        for (i, f) in spec.vehicles.iter().enumerate() {
            add("vehicles", &f.name, "busy", Unit::Fraction, &|r| {
                r.vehicles[i].busy
            });
            add("vehicles", &f.name, "empty travel", Unit::Fraction, &|r| {
                r.vehicles[i].empty
            });
            add("vehicles", &f.name, "trips", Unit::Count, &|r| {
                r.vehicles[i].trips as f64
            });
            // Rows for what the fleet uses, so other models' results don't change.
            if f.carries > 1 {
                add("vehicles", &f.name, "parts per trip", Unit::Parts, &|r| {
                    let v = &r.vehicles[i];
                    v.delivered as f64 / v.trips as f64
                });
            }
            if !f.failures.is_empty() {
                add("vehicles", &f.name, "failed", Unit::Fraction, &|r| {
                    r.vehicles[i].failed
                });
                add("vehicles", &f.name, "failures", Unit::Count, &|r| {
                    r.vehicles[i].failures as f64
                });
            }
            if f.schedule.is_some() || f.breaks.is_some() {
                add("vehicles", &f.name, "off shift", Unit::Fraction, &|r| {
                    r.vehicles[i].off_shift
                });
            }
        }
        for (i, c) in spec
            .conveyors
            .iter()
            .enumerate()
            .filter(|(_, c)| c.is_belt())
        {
            add("conveyor", &c.name, "mean parts", Unit::Parts, &|r| {
                r.conveyors[i].mean_parts
            });
            add("conveyor", &c.name, "max parts", Unit::Parts, &|r| {
                r.conveyors[i].max_parts as f64
            });
            add("conveyor", &c.name, "full", Unit::Fraction, &|r| {
                r.conveyors[i].full
            });
            add("conveyor", &c.name, "throughput", per_unit, &|r| {
                rate(r.conveyors[i].entered, r)
            });
        }
    }
    for (i, s) in spec.sinks.iter().enumerate() {
        if wants(SummaryItem::Throughput) {
            add("sink", &s.name, "throughput", per_unit, &|r| {
                rate(r.sinks[i].exited, r)
            });
            // Parts that hold several units: the units too (#318).
            if has_units(spec) {
                add("sink", &s.name, "units throughput", per_unit, &|r| {
                    units_out(spec, &r.sinks[i]) / r.measured * 3600.0 * hours
                });
            }
        }
        if wants(SummaryItem::TimeInSystem) {
            add("sink", &s.name, "time in system", Unit::Seconds, &|r| {
                r.sinks[i].time_in_system.mean()
            });
        }
        // Where the time went (Arena's VA, NVA, transfer and wait times),
        // once a server is marked as adding value.
        if spec.servers.iter().any(|s| s.value_added) {
            let mean =
                |t: &simulancer_engine::results::Tally| if t.count > 0 { t.mean() } else { 0.0 };
            add("sink", &s.name, "value-added time", Unit::Seconds, &|r| {
                mean(&r.sinks[i].value_added)
            });
            add(
                "sink",
                &s.name,
                "other processing time",
                Unit::Seconds,
                &|r| mean(&r.sinks[i].other_processing),
            );
            add("sink", &s.name, "travel time", Unit::Seconds, &|r| {
                mean(&r.sinks[i].travel)
            });
            add("sink", &s.name, "waiting time", Unit::Seconds, &|r| {
                let k = &r.sinks[i];
                (mean(&k.time_in_system)
                    - mean(&k.value_added)
                    - mean(&k.other_processing)
                    - mean(&k.travel))
                .max(0.0)
            });
            add("sink", &s.name, "value-added share", Unit::Fraction, &|r| {
                let k = &r.sinks[i];
                let total = mean(&k.time_in_system);
                if total > 0.0 {
                    mean(&k.value_added) / total
                } else {
                    0.0
                }
            });
        }
        // With several part types arriving here, the same per type.
        let arriving: Vec<usize> = (0..spec.entities.len())
            .filter(|&e| types_at.sinks[i][e])
            .collect();
        if arriving.len() > 1 {
            for &e in &arriving {
                let entity = &spec.entities[e];
                if wants(SummaryItem::Throughput) {
                    add(
                        "sink",
                        &s.name,
                        &format!("throughput of {entity}"),
                        per_unit,
                        &|r| rate(r.sinks[i].by_type[e].exited, r),
                    );
                }
                if wants(SummaryItem::TimeInSystem) {
                    add(
                        "sink",
                        &s.name,
                        &format!("time in system of {entity}"),
                        Unit::Seconds,
                        &|r| r.sinks[i].by_type[e].time_in_system.mean(),
                    );
                }
            }
        }
    }
    // The model's own measures, always: the model asked for them.
    for (i, m) in spec.measures.iter().enumerate() {
        match m.kind {
            MeasureKind::Between { .. } => add("measure", &m.name, "time", Unit::Seconds, &|r| {
                r.measures[i].time.mean()
            }),
            MeasureKind::Count { .. } => add("measure", &m.name, "throughput", per_unit, &|r| {
                rate(r.measures[i].count, r)
            }),
            MeasureKind::Level { .. } => add("measure", &m.name, "mean parts", Unit::Parts, &|r| {
                r.measures[i].mean_parts
            }),
            // A formula's values: their mean, and the lowest and highest.
            MeasureKind::Record { time, .. } => {
                let unit = if time { Unit::Seconds } else { Unit::Count };
                let of =
                    |r: &ReplicationResult, f: fn(&simulancer_engine::results::Tally) -> f64| {
                        let t = &r.measures[i].time;
                        if t.count > 0 { f(t) } else { f64::NAN }
                    };
                add("measure", &m.name, "mean", unit, &|r| of(r, |t| t.mean()));
                add("measure", &m.name, "minimum", unit, &|r| of(r, |t| t.min));
                add("measure", &m.name, "maximum", unit, &|r| of(r, |t| t.max));
            }
            // A formula over time: its time-weighted mean, lowest and highest;
            // a condition's mean is the share of the time it holds.
            MeasureKind::Track { time, share, .. } => {
                let unit = if time {
                    Unit::Seconds
                } else if share {
                    Unit::Fraction
                } else {
                    Unit::Count
                };
                add("measure", &m.name, "mean", unit, &|r| {
                    r.measures[i].over_time.mean
                });
                add("measure", &m.name, "minimum", unit, &|r| {
                    r.measures[i].over_time.min
                });
                add("measure", &m.name, "maximum", unit, &|r| {
                    r.measures[i].over_time.max
                });
            }
        }
    }
    // The model's variables: their mean over time, and the highest.
    for (i, v) in spec.variables.iter().enumerate() {
        add("variable", &v.name, "mean", Unit::Count, &|r| {
            r.variables[i].mean
        });
        add("variable", &v.name, "maximum", Unit::Count, &|r| {
            r.variables[i].max
        });
    }
    out
}

/// What one of the model's own measures measures, for people: "from
/// entering c_a until leaving mill_a · only frame".
pub fn describe(spec: &Spec, m: &spec::Measure, many: &str) -> String {
    let name = |p: &Place| match *p {
        Place::Source(i) => spec.sources[i].name.as_str(),
        Place::Server(i) => spec.servers[i].name.as_str(),
        Place::Conveyor(i) => spec.conveyors[i].name.as_str(),
        Place::Sink(i) => spec.sinks[i].name.as_str(),
    };
    let leaving = |p: &Place| match p {
        Place::Sink(_) => format!("reaching {}", name(p)),
        _ => format!("leaving {}", name(p)),
    };
    let only = |f: &PartFilter| {
        let mut out = String::new();
        if !f.types.is_empty() {
            let types: Vec<&str> = f.types.iter().map(|&e| spec.entities[e].as_str()).collect();
            out += &format!(" · only {}", types.join(", "));
        }
        if f.when.is_some() {
            out += " · when its condition holds";
        }
        out
    };
    match &m.kind {
        MeasureKind::Between {
            from, to, filter, ..
        } => {
            let entering = match from {
                Place::Source(_) => format!("made at {}", name(from)),
                _ => format!("entering {}", name(from)),
            };
            let to: Vec<String> = to.iter().map(&leaving).collect();
            format!(
                "Time from {entering} until {}{}",
                to.join(" or "),
                only(filter)
            )
        }
        MeasureKind::Count { at, filter } => {
            let at: Vec<String> = at
                .iter()
                .map(|at| match at {
                    Place::Sink(_) => format!("reaching {}", name(at)),
                    _ => format!("leaving {}", name(at)),
                })
                .collect();
            format!("{} {}{}", capitalized(many), at.join(" or "), only(filter))
        }
        MeasureKind::Level { places } => {
            let names: Vec<&str> = places.iter().map(name).collect();
            format!("{} in {} together", capitalized(many), names.join(", "))
        }
        MeasureKind::Record {
            at,
            formula,
            filter,
            ..
        } => format!("`{formula}` on {}{}", leaving(at), only(filter)),
        MeasureKind::Track { formula, share, .. } => {
            if *share {
                format!("Share of the time `{formula}` holds")
            } else {
                format!("`{formula}` over time")
            }
        }
    }
}

fn capitalized(word: &str) -> String {
    let mut c = word.chars();
    c.next().map_or(String::new(), |f| {
        f.to_uppercase().collect::<String>() + c.as_str()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One part a minute, 30 s each on a two-slot machine: busy a quarter
    /// of the time, and nobody waits.
    const COSTED: &str = r#"
format: simulancer/0.1
name: costed
entities: { part: {} }
resources:
  operator: { capacity: 2, cost: { per_hour: 20 } }
sources:
  arrivals: { creates: part, interarrival: "1 min", cost: { per_part: 2 } }
servers:
  machine: { capacity: 2, process_time: "30 s", needs: { operator: 1 }, cost: { per_hour: 60, busy_per_hour: 30 } }
queues:
  q_in: { from: arrivals, to: machine, cost: { per_part_hour: 100 } }
  q_out: { from: machine, to: done }
sinks:
  done: {}
experiment: { replications: 1, warmup: "1 h", run_length: "10 h", seed: 1 }
"#;

    fn value(measures: &[Measure], object: &str, name: &str) -> f64 {
        measures
            .iter()
            .find(|m| m.object == object && m.name == name)
            .unwrap_or_else(|| panic!("no {object} {name}"))
            .values[0]
    }

    #[test]
    fn energy_from_the_time_in_each_state() {
        // Two slots busy a quarter of the time: 10 kW working, 2 kW idle.
        let yaml = COSTED.replace(
            "cost: { per_hour: 60, busy_per_hour: 30 } }",
            "cost: { per_hour: 60, busy_per_hour: 30 }, energy: { working: \"10 kW\", idle: \"2000 W\" } }",
        ) + "energy_price: 0.5\n";
        let model = simulancer_model::load_str(&yaml).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let busy = result.servers[0].busy;
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let kw = value(&measures, "machine", "mean power (kW)");
        assert!(
            (kw - 2.0 * (10.0 * busy + 2.0 * (1.0 - busy))).abs() < 1e-9,
            "{kw}"
        );
        assert!((busy - 0.25).abs() < 0.01);
        assert_eq!(value(&measures, "model", "mean power (kW)"), kw);
        let per_part = value(&measures, "model", "energy per part (kWh)");
        assert!((per_part - kw / 60.0).abs() < 0.01, "{per_part}");
        // At 0.5 a kWh, the energy costs 0.5 × kW an hour, in the total.
        let energy = value(&measures, "energy", "cost");
        assert!((energy - 0.5 * kw).abs() < 1e-9, "{energy}");
        let total = value(&measures, "model", "total cost");
        let machine = value(&measures, "machine", "cost");
        let operator = value(&measures, "operator", "cost");
        let arrivals = value(&measures, "arrivals", "cost");
        assert!(
            (total - (machine + operator + arrivals + energy)).abs() < 1e-6,
            "{total}"
        );
        // A power that isn't one is refused.
        let bad = COSTED.replace(
            "cost: { per_hour: 60, busy_per_hour: 30 } }",
            "cost: { per_hour: 60, busy_per_hour: 30 }, energy: { working: \"12 hp\" } }",
        );
        assert!(simulancer_model::load_str(&bad).is_err());
    }

    #[test]
    fn a_parts_cost_split_by_what_it_was_doing() {
        // The machine adds value: each part's 30 s there costs its slot's
        // 90 an hour and its operator's 20 an hour, 0.75 + 1/6.
        let yaml = COSTED.replace(
            "process_time: \"30 s\",",
            "process_time: \"30 s\", value_added: true,",
        );
        let model = simulancer_model::load_str(&yaml).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let va = value(&measures, "done", "value-added cost");
        assert!((va - (0.75 + 1.0 / 6.0)).abs() < 1e-9, "{va}");
        assert_eq!(value(&measures, "done", "other processing cost"), 0.0);
        assert_eq!(value(&measures, "done", "travel cost"), 0.0);
        // Nothing waits: a part a minute, two slots.
        assert_eq!(value(&measures, "done", "waiting cost"), 0.0);
        // The rest: the machine's and operators' idle time (90 + 30) and the
        // parts bought (120), per hour.
        let rest = value(&measures, "model", "cost not on parts");
        assert!((rest - 240.0).abs() < 0.5, "{rest}");
        let total = value(&measures, "model", "total cost");
        assert!((total - rest - 60.0 * va).abs() < 0.5, "{total}");
        // The rows sit with the sink's, the totals last.
        let n = measures.len();
        assert_eq!(measures[n - 3].name, "cost not on parts");
        let at = measures
            .iter()
            .position(|m| m.name == "value-added cost")
            .unwrap();
        assert_eq!(measures[at - 1].object, "done");

        // A queue's waiting cost: 100 an hour per part waiting.
        let waiting = COSTED
            .replace(
                "process_time: \"30 s\",",
                "process_time: \"75 s\", value_added: true,",
            )
            .replace("capacity: 2, process_time", "capacity: 1, process_time")
            .replace(
                "interarrival: \"1 min\"",
                "interarrival: \"exponential(100 s)\"",
            );
        let model = simulancer_model::load_str(&waiting).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let wait = result.conveyors[0].time.mean();
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let cost = value(&measures, "done", "waiting cost");
        assert!(wait > 60.0, "{wait}");
        assert!(
            (cost / (wait * 100.0 / 3600.0) - 1.0).abs() < 0.02,
            "{cost} for {wait} s"
        );
    }

    #[test]
    fn results_per_unit() {
        // Half the arrivals are cases of 12, half single bottles (#318).
        let yaml = COSTED
            .replace(
                "entities: { part: {} }",
                "entities: { part: {}, case: { units: 12 } }",
            )
            .replace("creates: part,", "creates: [part, case],");
        let model = simulancer_model::load_str(&yaml).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let by_type = &result.sinks[0].by_type;
        let parts = (by_type[0].exited + by_type[1].exited) as f64;
        let units = by_type[0].exited as f64 + 12.0 * by_type[1].exited as f64;
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let per_part = value(&measures, "model", "cost per part");
        let per_unit = value(&measures, "model", "cost per unit");
        assert!(
            (per_unit - per_part * parts / units).abs() < 1e-9,
            "{per_unit} vs {per_part}"
        );
        // About 60 parts an hour, 6.5 units each.
        let throughput = value(&measures, "done", "units throughput");
        assert!((throughput - 6.5 * 60.0).abs() < 40.0, "{throughput}");
        // Without units, no results per unit.
        let plain = simulancer_model::load_str(COSTED).unwrap();
        let names = collect(&plain.spec, &plain.outputs, &[]);
        assert!(names.iter().all(|m| !m.name.contains("unit")));
        let e = simulancer_model::load_str(&COSTED.replace("part: {}", "part: { units: 0 }"))
            .map(|_| ())
            .unwrap_err();
        assert!(e.diagnostics()[0].message.contains("1 or more"));
    }

    #[test]
    fn costs_per_hour_and_per_part() {
        let model = simulancer_model::load_str(COSTED).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6 * b.max(1.0);
        // Two units, each 60 an hour plus 30 for the quarter of it busy.
        let machine = value(&measures, "machine", "cost");
        assert!(close(machine, 2.0 * (60.0 + 30.0 * 0.25)), "{machine}");
        assert!(close(value(&measures, "operator", "cost"), 40.0));
        let arrivals = value(&measures, "arrivals", "cost");
        assert!((arrivals - 120.0).abs() <= 0.2, "{arrivals}");
        assert_eq!(value(&measures, "q_in", "cost"), 0.0);
        let total = value(&measures, "model", "total cost");
        assert!(close(total, machine + 40.0 + arrivals), "{total}");
        let per_part = value(&measures, "model", "cost per part");
        assert!((per_part - total / 60.0).abs() < 0.01, "{per_part}");

        // Each object's cost is its last measure; the totals come last.
        let cost_at = measures
            .iter()
            .position(|m| m.object == "machine" && m.name == "cost")
            .unwrap();
        assert_eq!(measures[cost_at - 1].object, "machine");
        assert_ne!(measures[cost_at + 1].object, "machine");
        let n = measures.len();
        assert_eq!(
            (measures[n - 2].name.as_str(), measures[n - 2].unit),
            ("total cost", Unit::MoneyPerHour)
        );
        assert_eq!(
            (measures[n - 1].name.as_str(), measures[n - 1].unit),
            ("cost per part", Unit::Money)
        );

        // Without rates, no cost measures.
        let plain =
            simulancer_model::load_str(include_str!("../../../examples/two-cells.yaml")).unwrap();
        assert!(!plain.outputs.costs.any());
        let names = collect(&plain.spec, &plain.outputs, &[]);
        assert!(names.iter().all(|m| !m.name.contains("cost")));
    }

    #[test]
    fn a_conveyor_costs_by_the_hour_and_by_the_part() {
        // A part a minute on a belt that takes 2 min: two on it on average.
        let yaml = r#"
format: simulancer/0.1
name: belt
entities: { part: {} }
sources:
  arrivals: { creates: part, interarrival: "1 min" }
conveyors:
  belt: { from: arrivals, to: done, travel_time: "2 min", cost: { per_hour: 10, per_part_hour: 100 } }
sinks:
  done: {}
experiment: { replications: 1, run_length: "10 h", seed: 1 }
"#;
        let model = simulancer_model::load_str(yaml).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let parts = result.conveyors[0].mean_parts;
        assert!((parts - 2.0).abs() < 0.01, "{parts}");
        let measures = collect(&model.spec, &model.outputs, &[result]);
        let cost = value(&measures, "belt", "cost");
        assert!((cost - (10.0 + 100.0 * parts)).abs() < 1e-6, "{cost}");
        // Queues only take the rate per part.
        let queue = yaml
            .replace("conveyors:", "queues:")
            .replace(r#"travel_time: "2 min", "#, "");
        let error = match simulancer_model::load_str(&queue) {
            Ok(_) => panic!("expected an error"),
            Err(e) => e.diagnostics()[0].message.clone(),
        };
        assert!(
            error.contains("queue `belt` has no `per_hour` cost"),
            "{error}"
        );
    }

    #[test]
    fn a_queue_by_part_type_and_served_without_waiting() {
        // M/M/1 at 80%: a part finds the clerk free 20% of the time, whatever its type.
        let yaml = |queue: &str| {
            format!(
                r#"
format: simulancer/0.1
name: desk
entities: {{ a: {{}}, b: {{}} }}
sources:
  arrivals: {{ creates: {{ a: 0.5, b: 0.5 }}, interarrival: "exponential(75 s)" }}
servers:
  clerk: {{ process_time: "exponential(1 min)" }}
queues:
  line: {{ from: arrivals, to: clerk, {queue} }}
  out: {{ from: clerk, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "2000 h", seed: 1 }}
"#
            )
        };
        let rows = |yaml: &str| {
            let model = simulancer_model::load_str(yaml).unwrap();
            let result =
                simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
            collect(&model.spec, &model.outputs, &[result])
        };
        let m = rows(&yaml(r#"target_wait: "0 s""#));
        for name in [
            "within target wait",
            "within target wait of a",
            "within target wait of b",
        ] {
            let share = value(&m, "line", name);
            assert!((share - 0.2).abs() < 0.01, "{name}: {share}");
        }
        // With patience, the share of each type that gave up, and all of them.
        let m = rows(&yaml(r#"patience: "exponential(5 min)""#));
        let (all, a, b) = (
            value(&m, "line", "gave up"),
            value(&m, "line", "gave up of a"),
            value(&m, "line", "gave up of b"),
        );
        assert!(
            all > 0.05 && (a - all).abs() < 0.02 && (b - all).abs() < 0.02,
            "{all} {a} {b}"
        );
    }

    #[test]
    fn costs_follow_a_capacity_by_time_of_day() {
        // Three operators 08:00-12:00 and one 12:00-16:00, on weekdays,
        // finishing the work in hand. Nothing needs them, so there's no
        // overtime: 16 unit-hours a day, 5 days, at 10 an hour.
        let yaml = |extra: &str| {
            format!(
                r#"
format: simulancer/0.1
name: staffed
schedules:
  day: {{ shifts: ["08:00-16:00"], days: [mon, tue, wed, thu, fri], finish_work: true }}
entities: {{ part: {{}} }}
resources:
  operator:
    capacity: {{ "08:00-12:00": 3, "12:00-16:00": 1 }}
    schedule: day
    cost: {{ per_hour: 10, overtime_per_hour: 100 }}
sources:
  arrivals: {{ creates: part, interarrival: "1 h"{extra} }}
servers:
  machine: {{ process_time: "50 min"{extra} }}
queues:
  q_in: {{ from: arrivals, to: machine }}
  q_out: {{ from: machine, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "7 d", seed: 1 }}
outputs: {{ throughput_per: week }}
"#
            )
        };
        let run = |yaml: &str| {
            let model = simulancer_model::load_str(yaml).unwrap();
            let result =
                simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
            let measures = collect(&model.spec, &model.outputs, std::slice::from_ref(&result));
            (value(&measures, "operator", "cost"), result)
        };
        let (cost, _) = run(&yaml(""));
        assert!((cost - 10.0 * 16.0 * 5.0).abs() < 1e-6, "{cost}");
        // The same 80 unit-hours as staff hours.
        let model = simulancer_model::load_str(&yaml("")).unwrap();
        let result = simulancer_engine::simulate(&model.spec, 1, &mut simulancer_engine::NoTrace);
        let hours = value(
            &collect(&model.spec, &model.outputs, &[result]),
            "operator",
            "hours on duty",
        );
        assert!((hours - 80.0 * 3600.0).abs() < 1e-3, "{hours}");

        // Now the machine needs one for 70 min, so the day's last part runs
        // past 16:00 with one unit on duty (the shift ended with one), and
        // overtime is charged for that unit, not for three.
        let busy = yaml("").replace(
            "machine: { process_time: \"50 min\" }",
            "machine: { process_time: \"70 min\", needs: { operator: 1 }, schedule: day }",
        );
        let (cost, result) = run(&busy);
        let r = &result.resources[0];
        assert!(r.overtime > 0.0, "no overtime");
        assert!(
            (r.overtime_on_duty - r.overtime / 3.0).abs() < 1e-12,
            "{} vs {}",
            r.overtime_on_duty,
            r.overtime
        );
        let week_hours = 168.0;
        let regular = 10.0 * 16.0 * 5.0;
        let overtime = 100.0 * r.overtime * week_hours;
        assert!(
            (cost - regular - overtime).abs() < 1e-6,
            "{cost} vs {regular} + {overtime}"
        );
    }
}

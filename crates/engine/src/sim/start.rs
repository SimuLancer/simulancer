//! A replication before its first event: every object's state, and its random
//! streams.

use std::collections::VecDeque;

use crate::SimTime;
use crate::events::EventList;
use crate::limits::Limits;
use crate::measuring::Tracker;
use crate::results::{FloatAverage, Histogram, Path, Tally, TimeAverage, Totals, Tracked};
use crate::rng::Rng;
use crate::spec::{Arrivals, Expr, Hold, MAX_ATTRIBUTES, MeasureKind, Spec, Uptime};
use crate::trace::Observer;

use super::failures::draw_uptime;
use super::holds::live_condition;
use super::{
    ConveyorState, Counting, Dirty, FailureState, FleetState, Gate, LineState, Marks, Phase,
    ResourceState, ServerState, Sim, Slots, SourceState, VehicleFailure, VehicleState, WalkingUnit,
    run_end,
};

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn new(
        spec: &'a Spec,
        replication: u32,
        observer: &'a mut O,
        limits: &Limits<'a>,
    ) -> Self {
        let seed = spec.experiment.seed;
        let stream = |name: String| Rng::stream(seed, replication, &name);
        let sources = spec
            .sources
            .iter()
            .map(|s| SourceState {
                rng: stream(format!("source/{}/interarrival", s.name)),
                routing_rng: stream(format!("source/{}/routing", s.name)),
                type_rng: stream(format!("source/{}/type", s.name)),
                thinning_rng: stream(format!("source/{}/thinning", s.name)),
                // Below zero counts as zero.
                day_factors: spec.day_factors(s).map(|f| f.max(0.0)).collect(),
                group_rng: stream(format!("source/{}/group", s.name)),
                sets_rng: stream(format!("source/{}/sets", s.name)),
                next_output: 0,
                held: VecDeque::new(),
                off_shift: false,
                arrival_generation: 0,
                trace_next: 0,
                replay_row: None,
                trace_due: None,
                created: 0,
                created_total: 0,
                lost: 0,
                blocked: TimeAverage::default(),
                held_back: 0.0,
                holding: false,
                held_since: SimTime::ZERO,
                on_order: 0,
                on_order_avg: TimeAverage::default(),
                orders: 0,
                lead_rng: stream(format!("source/{}/lead_time", s.name)),
                pending: VecDeque::new(),
            })
            .collect();
        let servers = spec
            .servers
            .iter()
            .map(|s| {
                let failures = s
                    .failures
                    .iter()
                    .map(|f| {
                        let mut uptime_rng =
                            stream(format!("server/{}/failure/{}/uptime", s.name, f.name));
                        let (remaining, parts_left) = draw_uptime(&mut uptime_rng, &f.uptime);
                        FailureState {
                            by_parts: matches!(f.uptime, Uptime::Parts(_)),
                            parts_left,
                            uptime_rng,
                            downtime_rng: stream(format!(
                                "server/{}/failure/{}/downtime",
                                s.name, f.name
                            )),
                            remaining,
                            running_since: None,
                            generation: 0,
                        }
                    })
                    .collect();
                ServerState {
                    rng: stream(format!("server/{}/process", s.name)),
                    routing_rng: stream(format!("server/{}/routing", s.name)),
                    next_output: 0,
                    next_input: 0,
                    pull_pending: false,
                    slots: Slots::default(),
                    capacity: s.capacity as usize,
                    slot_generation: Vec::new(),
                    not_times: 0,
                    blocked_order: VecDeque::new(),
                    split_rest: Vec::new(),
                    set_up_for: Vec::new(),
                    changeover_rng: stream(format!("server/{}/changeover", s.name)),
                    changeovers: 0,
                    setup_time: 0.0,
                    split_rng: stream(format!("server/{}/split", s.name)),
                    sets_rng: stream(format!("server/{}/sets", s.name)),
                    waiting_for_resources: false,
                    waiting_on: s
                        .resources_used()
                        .into_iter()
                        .map(|r| (r, TimeAverage::default()))
                        .collect(),
                    waiting_on_several: TimeAverage::default(),
                    staging: Vec::new(),
                    staged_at: None,
                    kit_group: None,
                    kit_counts: None,
                    kit_rng: stream(format!("server/{}/kit", s.name)),
                    batch_due: false,
                    waiting: TimeAverage::default(),
                    parts: TimeAverage::default(),
                    failures,
                    down_for: None,
                    off_shift: false,
                    closing: false,
                    open: s
                        .capacity_by_time
                        .as_ref()
                        .map_or(s.capacity, |p| p.at(SimTime::ZERO))
                        as usize,
                    overtime: TimeAverage::default(),
                    overtime_units: TimeAverage::default(),
                    off: TimeAverage::default(),
                    processed: 0,
                    failure_count: 0,
                    preempted: 0,
                    scrapped: 0,
                    down_since: SimTime::ZERO,
                    stops: Tally::default(),
                    busy: TimeAverage::default(),
                    blocked: TimeAverage::default(),
                    failed: TimeAverage::default(),
                }
            })
            .collect();
        let conveyors = spec
            .conveyors
            .iter()
            .map(|c| ConveyorState {
                belt: VecDeque::new(),
                generation: 0,
                upstream_waiting: false,
                head_arrived: None,
                entered: 0,
                time: Tally::default(),
                time_by_type: vec![Tally::default(); spec.entities.len()],
                // Queues: the waits; transports: the waits for pickup.
                times: (c.is_queue() || c.transport_by().is_some()).then(Histogram::default),
                within_target: 0,
                gave_up: 0,
                within_target_by_type: vec![0; spec.entities.len()],
                gave_up_by_type: vec![0; spec.entities.len()],
                patience_rng: stream(format!("queue/{}/patience", c.name)),
                not_times: 0,
                departed_total: 0,
                pickup: VecDeque::new(),
                in_transit: 0,
                pickup_wait: Tally::default(),
                requeued: Tally::default(),
                parts: TimeAverage::default(),
                full: TimeAverage::default(),
                empty: TimeAverage::default(),
                stopped_at: None,
                clock_check_due: false,
                gate: match &c.hold {
                    None => Gate::Open,
                    Some(Hold::Signal { .. }) => Gate::Signal { released: 0 },
                    Some(Hold::Match(_)) => Gate::Match { released: 0 },
                    Some(Hold::Condition(e)) if live_condition(e) => Gate::Live,
                    // Set from the variables' starting values in `run`.
                    Some(Hold::Condition(_)) => Gate::Condition { open: false },
                },
            })
            .collect();
        let experiment = &spec.experiment;
        Sim {
            spec,
            replication,
            observer: Counting {
                inner: observer,
                parts: 0,
            },
            most_parts: limits.parts,
            cancel: limits.cancel,
            ordered_too_many: false,
            now: SimTime::ZERO,
            end: experiment.warmup + experiment.run_length,
            events: EventList::default(),
            next_part: 0,
            riders: std::collections::HashMap::new(),
            carried: {
                let taken = |r: usize| {
                    spec.servers
                        .iter()
                        .any(|s| s.takes.iter().any(|t| t.0 == r))
                };
                let mut next = 0;
                (0..spec.resources.len())
                    .map(|r| {
                        taken(r).then(|| {
                            next += 1;
                            next - 1
                        })
                    })
                    .collect()
            },
            default_attributes: {
                let mut values = [0.0; MAX_ATTRIBUTES];
                for (v, a) in values.iter_mut().zip(&spec.attributes) {
                    *v = a.default;
                }
                values
            },
            sources,
            servers,
            conveyors,
            resources: spec
                .resources
                .iter()
                .map(|r| ResourceState {
                    in_use: 0,
                    capacity: r
                        .capacity_by_time
                        .as_ref()
                        .map_or(r.capacity, |p| p.at(SimTime::ZERO)),
                    off_shift: false,
                    closing: false,
                    overtime: TimeAverage::default(),
                    overtime_units: TimeAverage::default(),
                    busy: TimeAverage::default(),
                    off: TimeAverage::default(),
                    units: r.walks.as_ref().map_or(Vec::new(), |w| {
                        vec![
                            WalkingUnit {
                                at: w.home,
                                free: true,
                                until: SimTime::ZERO,
                            };
                            r.capacity as usize
                        ]
                    }),
                    walked: 0.0,
                    walking: TimeAverage::default(),
                })
                .collect(),
            walkers: vec![Vec::new(); spec.servers.len()],
            resource_queue: VecDeque::new(),
            repair_queue: VecDeque::new(),
            rerouting: false,
            closing: false,
            lines: spec
                .lines
                .iter()
                .map(|l| LineState {
                    generation: 0,
                    waiting_since: None,
                    moving: false,
                    moves: 0,
                    stops: 0,
                    stopped: TimeAverage::default(),
                    on: TimeAverage::default(),
                    stopped_by: vec![0; l.stations.len()],
                })
                .collect(),
            line_of: (0..spec.servers.len())
                .map(|s| spec.lines.iter().position(|l| l.stations.contains(&s)))
                .collect(),
            fleets: spec
                .vehicles
                .iter()
                .map(|f| FleetState {
                    vehicles: (0..f.count)
                        .map(|v| VehicleState {
                            at: f.home,
                            phase: Phase::Idle,
                            job: None,
                            failures: f
                                .failures
                                .iter()
                                .map(|failure| {
                                    let stream_of = |what: &str| {
                                        stream(format!(
                                            "vehicles/{}/{v}/failure/{}/{what}",
                                            f.name, failure.name
                                        ))
                                    };
                                    let mut uptime_rng = stream_of("uptime");
                                    let (remaining, _) =
                                        draw_uptime(&mut uptime_rng, &failure.uptime);
                                    VehicleFailure {
                                        uptime_rng,
                                        downtime_rng: stream_of("downtime"),
                                        remaining,
                                        running_since: None,
                                        generation: 0,
                                    }
                                })
                                .collect(),
                            due: None,
                            wait_generation: 0,
                        })
                        .collect(),
                    handling_rng: stream(format!("vehicles/{}/handling", f.name)),
                    trips: 0,
                    delivered: 0,
                    failure_count: 0,
                    off_shift: false,
                    closing: None,
                    on_duty: f.breaks.as_ref().map_or(f.count, |p| p.at(SimTime::ZERO)) as usize,
                    on_break: TimeAverage::default(),
                    busy: TimeAverage::default(),
                    empty: TimeAverage::default(),
                    failed: TimeAverage::default(),
                    off: TimeAverage::default(),
                })
                .collect(),
            restockers: (0..spec.conveyors.len())
                .map(|c| {
                    (0..spec.sources.len())
                        .filter(|&s| {
                            matches!(&spec.sources[s].arrivals,
                                Arrivals::Restock(r) if r.queue == c && r.review_every.is_none())
                        })
                        .collect()
                })
                .collect(),
            sink_exited: vec![0; spec.sinks.len()],
            sink_times: vec![Tally::default(); spec.sinks.len()],
            sink_by_type: vec![vec![(0, Tally::default()); spec.entities.len()]; spec.sinks.len()],
            sink_spent: vec![Default::default(); spec.sinks.len()],
            charged: 0.0,
            totals: Totals::default(),
            measuring: Tracker::new(spec, stream("measures".to_string())),
            // The variables, then what formulas read of the objects' state.
            variables: spec
                .variables
                .iter()
                .map(|v| v.initial)
                .chain(spec.readings.iter().map(|_| 0.0))
                .collect(),
            variable_averages: spec
                .variables
                .iter()
                .map(|v| FloatAverage::new(v.initial))
                .collect(),
            variable_paths: spec
                .variables
                .iter()
                .map(|v| Path::new(spec.path_bins(), run_end(spec), v.initial))
                .collect(),
            track_paths: spec
                .measures
                .iter()
                .filter(|m| matches!(m.kind, MeasureKind::Track { .. }))
                .map(|_| Path::new(spec.path_bins(), run_end(spec), 0.0))
                .collect(),
            tracks: spec
                .measures
                .iter()
                .enumerate()
                .filter(|(_, m)| matches!(m.kind, MeasureKind::Track { .. }))
                .map(|(i, _)| (i, Tracked::default()))
                .collect(),
            reading_gates: spec
                .conveyors
                .iter()
                .enumerate()
                .filter(|(_, c)| match &c.hold {
                    Some(Hold::Condition(e)) => e.any(&mut |x| matches!(x, Expr::Reading(_))),
                    _ => false,
                })
                .map(|(i, _)| i)
                .collect(),
            hold_rng: stream("holds".to_string()),
            clock_gates: spec
                .conveyors
                .iter()
                .map(|c| match &c.hold {
                    Some(Hold::Condition(e)) => {
                        e.any(&mut |x| matches!(x, Expr::Now | Expr::Calendar { .. }))
                    }
                    _ => false,
                })
                .collect(),
            dirty: Dirty {
                all: true,
                sources: Marks::new(spec.sources.len()),
                servers: Marks::new(spec.servers.len()),
                waits: Marks::new(spec.servers.len()),
                conveyors: Marks::new(spec.conveyors.len()),
                fleets: Marks::new(spec.vehicles.len()),
                resources: Marks::new(spec.resources.len()),
            },
        }
    }
}

//! What a replication measures: samples of each object's state over time, and
//! the results at the end.

use std::collections::VecDeque;

use crate::results::{
    ConveyorResult, FleetResult, Histogram, LineResult, ReplicationResult, ResourceResult,
    ServerResult, SinkResult, SourceResult, Tally, Totals, TypeResult, VariableResult,
};
use crate::spec::MeasureKind;
use crate::trace::Observer;

use super::sources::expected_arrivals;
use super::{Dirty, Marks, Phase, Sim, Slot};

/// The share of time something with this much time off shift could work,
/// to turn shares of all time into shares of working time. Never zero, so
/// something always off shift reports 0 rather than NaN.
fn working_share(off_shift: f64) -> f64 {
    (1.0 - off_shift).max(1e-12)
}

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn mark_server(&mut self, server: usize) {
        self.dirty.servers.mark(server);
    }

    pub(super) fn mark_conveyor(&mut self, conveyor: usize) {
        self.dirty.conveyors.mark(conveyor);
    }

    /// What a server's time averages should hold now: off, busy, blocked,
    /// failed, waiting for resources, overtime, slots on duty in overtime,
    /// parts.
    fn server_sample(&self, server: usize) -> [u64; 8] {
        let s = &self.servers[server];
        // Slots whose part waits for units walking there: not busy yet.
        let walkers = self.walkers[server].iter().any(|w| !w.is_empty());
        let walking = if s.is_up() && walkers {
            s.slots
                .iter()
                .filter(|x| matches!(x, Slot::Busy { finish, total, .. } if *finish - *total > self.now))
                .count() as u64
        } else {
            0
        };
        let capacity = u64::from(self.spec.servers[server].capacity);
        // Slots it could work with: none off shift; with a capacity by time
        // of day, those open now, or more while closed ones finish a part.
        let available = if s.off_shift {
            0
        } else if self.spec.servers[server].capacity_by_time.is_some() {
            s.open.max(s.slots.in_use()) as u64
        } else {
            capacity
        };
        let off = capacity - available;
        let (busy, blocked, failed) = if s.off_shift {
            (0, 0, 0)
        } else if s.is_up() {
            (s.slots.busy as u64 - walking, s.slots.blocked as u64, 0)
        } else {
            (0, 0, available)
        };
        let split = if self.spec.servers[server].splits_into.is_empty() {
            0
        } else {
            s.split_rest.iter().map(VecDeque::len).sum::<usize>()
        };
        [
            off,
            busy,
            blocked,
            failed,
            u64::from(s.waiting_for_resources || walking > 0),
            u64::from(s.closing),
            if s.closing { available } else { 0 },
            (s.slots.in_use() + s.staging.len() + split) as u64,
        ]
    }

    /// What a conveyor's time averages should hold now: parts, empty, full.
    fn conveyor_sample(&self, conveyor: usize) -> [u64; 3] {
        let n = self.conveyors[conveyor].occupancy() as u64;
        let capacity = u64::from(self.spec.conveyors[conveyor].capacity);
        [n, u64::from(n == 0), u64::from(n >= capacity)]
    }

    fn sample_server(&mut self, server: usize) {
        let now = self.now;
        let [
            off,
            busy,
            blocked,
            failed,
            waiting,
            overtime,
            overtime_units,
            parts,
        ] = self.server_sample(server);
        let s = &mut self.servers[server];
        s.off.set(now, off);
        s.busy.set(now, busy);
        s.blocked.set(now, blocked);
        s.failed.set(now, failed);
        s.waiting.set(now, waiting);
        s.overtime.set(now, overtime);
        s.overtime_units.set(now, overtime_units);
        s.parts.set(now, parts);
    }

    fn sample_conveyor(&mut self, conveyor: usize) {
        let now = self.now;
        let [n, empty, full] = self.conveyor_sample(conveyor);
        let c = &mut self.conveyors[conveyor];
        c.parts.set(now, n);
        c.empty.set(now, empty);
        c.full.set(now, full);
    }

    /// What a resource's time averages should hold now: busy, walking, off
    /// duty, overtime, units on duty in overtime.
    fn resource_sample(&self, r: usize) -> [u64; 5] {
        let (res, spec) = (&self.resources[r], &self.spec.resources[r]);
        // Units held off shift (a part paused on the bench overnight)
        // count as off shift, not busy.
        let busy = if res.off_shift { 0 } else { res.in_use };
        let walking = res.units.iter().filter(|u| u.until > self.now).count();
        // With a capacity by time of day: units off duty, of the most
        // there are (units finishing a part count as on duty).
        let working = res.capacity.max(res.in_use).min(spec.capacity);
        let (off, on_duty) = match spec.capacity_by_time {
            Some(_) if res.off_shift => (spec.capacity, working),
            Some(_) => (spec.capacity - working, working),
            None => (u32::from(res.off_shift), spec.capacity),
        };
        [
            u64::from(busy),
            walking as u64,
            u64::from(off),
            u64::from(res.closing),
            if res.closing { u64::from(on_duty) } else { 0 },
        ]
    }

    /// What a fleet's time averages should hold now: vehicles busy, driving
    /// empty and failed, the fleet off shift, vehicles on break.
    fn fleet_sample(&self, fleet: usize) -> [u64; 5] {
        let f = &self.fleets[fleet];
        let (mut busy, mut empty, mut failed) = (0, 0, 0);
        for v in &f.vehicles {
            busy += usize::from(v.busy());
            empty += u64::from(matches!(v.phase, Phase::ToPickup | Phase::Parking));
            failed += u64::from(v.phase == Phase::Down);
        }
        // On break: those not on duty, less those finishing a trip.
        let on_break = if f.off_shift {
            0
        } else {
            f.vehicles.len() - f.on_duty.max(busy).min(f.vehicles.len())
        };
        [
            busy as u64,
            empty,
            failed,
            u64::from(f.off_shift),
            on_break as u64,
        ]
    }

    /// Whether to look at the source again after the next event: while it
    /// holds a part, what it would have received adds up.
    fn sample_source(&mut self, source: usize) -> bool {
        let now = self.now;
        let s = &mut self.sources[source];
        s.blocked.set(now, u64::from(!s.held.is_empty()));
        s.on_order_avg.set(now, s.on_order);
        if s.holding && now > s.held_since {
            let spec = &self.spec.sources[source];
            s.held_back += expected_arrivals(spec, &s.day_factors, s.held_since, now);
        }
        s.holding = !s.held.is_empty() && !s.off_shift;
        s.held_since = now;
        s.holding
    }

    /// Whether to look at the resource again after the next event: units get
    /// where they're walking to with no change here.
    fn sample_resource(&mut self, resource: usize) -> bool {
        let now = self.now;
        let [busy, walking, off, overtime, overtime_units] = self.resource_sample(resource);
        let r = &mut self.resources[resource];
        r.busy.set(now, busy);
        r.walking.set(now, walking);
        r.off.set(now, off);
        r.overtime.set(now, overtime);
        r.overtime_units.set(now, overtime_units);
        walking > 0
    }

    fn sample_fleet(&mut self, fleet: usize) {
        let now = self.now;
        let [busy, empty, failed, off, on_break] = self.fleet_sample(fleet);
        let f = &mut self.fleets[fleet];
        f.busy.set(now, busy);
        f.empty.set(now, empty);
        f.failed.set(now, failed);
        f.off.set(now, off);
        f.on_break.set(now, on_break);
    }

    /// Samples the marked objects of a kind. Those `sample` says true for
    /// stay marked for the next event.
    fn sample_marked(
        &mut self,
        kind: impl Fn(&mut Dirty) -> &mut Marks,
        sample: impl Fn(&mut Self, usize) -> bool,
    ) {
        if kind(&mut self.dirty).list.is_empty() {
            return;
        }
        let mut marks = std::mem::take(kind(&mut self.dirty));
        marks.list.retain(|&object| {
            let again = sample(self, object);
            marks.marked[object] = again;
            again
        });
        *kind(&mut self.dirty) = marks;
    }

    /// Brings the time averages up to now. Called after every event, so
    /// they're exact, but only for what's marked (its state may have
    /// changed) and the paced lines, few in any model. A time average whose
    /// value didn't change gives the same exact (integer) area whether it's
    /// set again or not.
    pub(super) fn sample_state(&mut self) {
        let now = self.now;
        if std::mem::take(&mut self.dirty.all) {
            self.dirty.sources.mark_all();
            self.dirty.servers.mark_all();
            self.dirty.conveyors.mark_all();
            self.dirty.fleets.mark_all();
            self.dirty.resources.mark_all();
        }
        #[cfg(debug_assertions)]
        self.check_unmarked();
        self.sample_marked(|d| &mut d.sources, Self::sample_source);
        self.sample_marked(
            |d| &mut d.servers,
            |sim, server| {
                sim.sample_server(server);
                if !sim.servers[server].waiting_on.is_empty() {
                    sim.dirty.waits.mark(server);
                }
                false
            },
        );
        self.sample_marked(
            |d| &mut d.conveyors,
            |sim, conveyor| {
                sim.sample_conveyor(conveyor);
                false
            },
        );
        for (i, spec) in self.spec.lines.iter().enumerate() {
            // Waiting for a station counts as stopped only while on shift.
            let off = spec.stations.iter().any(|&s| self.servers[s].off_shift);
            let l = &mut self.lines[i];
            l.stopped
                .set(now, u64::from(l.waiting_since.is_some() && !off));
            l.on.set(now, u64::from(!off));
        }
        self.sample_marked(|d| &mut d.waits, Self::sample_waiting_on);
        self.sample_tracks();
        self.sample_marked(
            |d| &mut d.fleets,
            |sim, fleet| {
                sim.sample_fleet(fleet);
                false
            },
        );
        self.sample_marked(|d| &mut d.resources, Self::sample_resource);
    }

    /// Whether units are on their way to the server for a part in it.
    fn units_walking_to(&self, server: usize) -> bool {
        self.servers[server].is_up() && self.walkers[server].iter().any(|w| !w.is_empty())
    }

    /// A server's waiting for each resource it uses (#318): for one alone,
    /// or for several at once. Whether to look again after the next event:
    /// while it waits, another server taking units can make one short
    /// without touching this one.
    fn sample_waiting_on(&mut self, server: usize) -> bool {
        let now = self.now;
        let walking = self.units_walking_to(server);
        let s = &self.servers[server];
        // The resources holding it up: short, or walking there.
        let holds = |k: usize| {
            let r = s.waiting_on[k].0;
            let walks_here = walking
                && self.walkers[server]
                    .iter()
                    .flatten()
                    .any(|&(x, i)| x == r && self.resources[r].units[i].until > now);
            walks_here || (s.waiting_for_resources && self.short_of(server, r))
        };
        let mut count = 0;
        let mut alone = None;
        for k in 0..s.waiting_on.len() {
            if holds(k) {
                count += 1;
                alone = Some(k);
            }
        }
        let s = &mut self.servers[server];
        for (k, (_, w)) in s.waiting_on.iter_mut().enumerate() {
            w.set(now, u64::from(count == 1 && alone == Some(k)));
        }
        s.waiting_on_several.set(now, u64::from(count > 1));
        walking || s.waiting_for_resources
    }

    /// In debug builds (every test): what wasn't marked must still hold the
    /// values it was last sampled with, or a change somewhere forgot to mark
    /// it.
    #[cfg(debug_assertions)]
    fn check_unmarked(&self) {
        for server in 0..self.servers.len() {
            if self.dirty.servers.marked[server] {
                continue;
            }
            let s = &self.servers[server];
            let held = [
                s.off.current(),
                s.busy.current(),
                s.blocked.current(),
                s.failed.current(),
                s.waiting.current(),
                s.overtime.current(),
                s.overtime_units.current(),
                s.parts.current(),
            ];
            assert_eq!(
                held,
                self.server_sample(server),
                "server {server} changed at {:?} without being marked",
                self.now
            );
            assert!(
                self.dirty.waits.marked[server]
                    || s.waiting_on.is_empty()
                    || !(s.waiting_for_resources || self.units_walking_to(server)),
                "server {server} waits for resources at {:?} without being marked",
                self.now
            );
        }
        for conveyor in 0..self.conveyors.len() {
            if self.dirty.conveyors.marked[conveyor] {
                continue;
            }
            let c = &self.conveyors[conveyor];
            let held = [c.parts.current(), c.empty.current(), c.full.current()];
            assert_eq!(
                held,
                self.conveyor_sample(conveyor),
                "conveyor {conveyor} changed at {:?} without being marked",
                self.now
            );
        }
        for source in (0..self.sources.len()).filter(|&s| !self.dirty.sources.marked[s]) {
            let s = &self.sources[source];
            assert!(
                s.blocked.current() == u64::from(!s.held.is_empty())
                    && s.on_order_avg.current() == s.on_order
                    && (s.held.is_empty() || s.off_shift),
                "source {source} changed at {:?} without being marked",
                self.now
            );
        }
        for r in (0..self.resources.len()).filter(|&r| !self.dirty.resources.marked[r]) {
            let x = &self.resources[r];
            let held = [
                x.busy.current(),
                x.walking.current(),
                x.off.current(),
                x.overtime.current(),
                x.overtime_units.current(),
            ];
            assert_eq!(
                held,
                self.resource_sample(r),
                "resource {r} changed at {:?} without being marked",
                self.now
            );
        }
        for fleet in (0..self.fleets.len()).filter(|&f| !self.dirty.fleets.marked[f]) {
            let f = &self.fleets[fleet];
            let held = [
                f.busy.current(),
                f.empty.current(),
                f.failed.current(),
                f.off.current(),
                f.on_break.current(),
            ];
            assert_eq!(
                held,
                self.fleet_sample(fleet),
                "fleet {fleet} changed at {:?} without being marked",
                self.now
            );
        }
    }

    pub(super) fn reset_statistics(&mut self) {
        self.sample_state();
        let now = self.now;
        for s in &mut self.sources {
            s.created = 0;
            s.lost = 0;
            s.orders = 0;
            s.held_back = 0.0;
            s.blocked.reset(now);
            s.on_order_avg.reset(now);
        }
        for s in &mut self.servers {
            s.processed = 0;
            s.failure_count = 0;
            s.preempted = 0;
            s.scrapped = 0;
            s.stops = Tally::default();
            s.changeovers = 0;
            s.setup_time = 0.0;
            s.busy.reset(now);
            s.blocked.reset(now);
            s.failed.reset(now);
            s.waiting.reset(now);
            for (_, w) in &mut s.waiting_on {
                w.reset(now);
            }
            s.waiting_on_several.reset(now);
            s.off.reset(now);
            s.overtime.reset(now);
            s.overtime_units.reset(now);
            s.parts.reset(now);
        }
        for l in &mut self.lines {
            l.moves = 0;
            l.stops = 0;
            l.stopped.reset(now);
            l.on.reset(now);
            l.stopped_by.iter_mut().for_each(|n| *n = 0);
        }
        for f in &mut self.fleets {
            f.trips = 0;
            f.delivered = 0;
            f.failure_count = 0;
            f.busy.reset(now);
            f.empty.reset(now);
            f.failed.reset(now);
            f.off.reset(now);
            f.on_break.reset(now);
        }
        for r in &mut self.resources {
            r.busy.reset(now);
            r.walked = 0.0;
            r.walking.reset(now);
            r.off.reset(now);
            r.overtime.reset(now);
            r.overtime_units.reset(now);
        }
        for c in &mut self.conveyors {
            c.entered = 0;
            c.time = Tally::default();
            c.time_by_type
                .iter_mut()
                .for_each(|t| *t = Tally::default());
            if let Some(times) = &mut c.times {
                *times = Histogram::default();
            }
            c.within_target = 0;
            c.gave_up = 0;
            c.within_target_by_type.iter_mut().for_each(|n| *n = 0);
            c.gave_up_by_type.iter_mut().for_each(|n| *n = 0);
            c.pickup_wait = Tally::default();
            c.requeued = Tally::default();
            c.parts.reset(now);
            c.full.reset(now);
            c.empty.reset(now);
        }
        self.sink_exited.iter_mut().for_each(|n| *n = 0);
        self.sink_times
            .iter_mut()
            .for_each(|t| *t = Tally::default());
        self.sink_spent
            .iter_mut()
            .for_each(|s| *s = Default::default());
        self.charged = 0.0;
        for types in &mut self.sink_by_type {
            types.iter_mut().for_each(|t| *t = (0, Tally::default()));
        }
        self.measuring.reset();
        let now = self.now;
        self.variable_averages.iter_mut().for_each(|v| v.reset(now));
        self.tracks.iter_mut().for_each(|(_, t)| t.reset(now));
    }

    /// The formulas followed over time, after the event that may have
    /// changed what they read (the parts in places, the variables).
    fn sample_tracks(&mut self) {
        if self.tracks.is_empty() {
            return;
        }
        self.refresh_readings();
        for k in 0..self.tracks.len() {
            let MeasureKind::Track { value, .. } = &self.spec.measures[self.tracks[k].0].kind
            else {
                unreachable!("tracks are track measures");
            };
            let v = value.eval(&[], 0, self.now, &self.variables, &mut self.hold_rng);
            self.tracks[k].1.set(self.now, v);
            self.track_paths[k].set(self.now, v);
        }
    }

    pub(super) fn result(&self) -> ReplicationResult {
        let in_system = self.sources.iter().map(|s| s.held.len()).sum::<usize>()
            + self
                .servers
                .iter()
                .flat_map(|s| &s.split_rest)
                .map(VecDeque::len)
                .sum::<usize>()
            + self.servers.iter().map(|s| s.staging.len()).sum::<usize>()
            + self.servers.iter().map(|s| s.slots.in_use()).sum::<usize>()
            + self.conveyors.iter().map(|c| c.occupancy()).sum::<usize>()
            + self.riders.values().map(Vec::len).sum::<usize>();
        ReplicationResult {
            replication: self.replication,
            measured: self.spec.experiment.run_length.as_secs_f64(),
            sources: self
                .sources
                .iter()
                .map(|s| SourceResult {
                    created: s.created,
                    lost: s.lost,
                    blocked: s.blocked.mean(),
                    held_back: s.held_back,
                    orders: s.orders,
                    on_order: s.on_order_avg.mean(),
                })
                .collect(),
            servers: self
                .servers
                .iter()
                .zip(&self.spec.servers)
                .map(|(s, spec)| {
                    let capacity = f64::from(spec.capacity);
                    let off_shift = s.off.mean() / capacity;
                    // States are shares of the time the server could work:
                    // all of it, or its shifts if it has a schedule.
                    let on = working_share(off_shift);
                    let busy = s.busy.mean() / capacity / on;
                    let blocked = s.blocked.mean() / capacity / on;
                    let failed = s.failed.mean() / capacity / on;
                    ServerResult {
                        idle: (1.0 - busy - blocked - failed).max(0.0),
                        off_shift,
                        busy,
                        blocked,
                        failed,
                        processed: s.processed,
                        failures: s.failure_count,
                        preempted: s.preempted,
                        scrapped: s.scrapped,
                        mean_stop: (s.stops.count > 0).then(|| s.stops.mean()),
                        waiting_for_resources: s.waiting.mean() / on,
                        waiting_for: s
                            .waiting_on
                            .iter()
                            .map(|(r, w)| (*r, w.mean() / on))
                            .collect(),
                        waiting_for_several: s.waiting_on_several.mean() / on,
                        overtime: s.overtime.mean(),
                        overtime_on_duty: s.overtime_units.mean() / capacity,
                        changeovers: s.changeovers,
                        not_times: s.not_times,
                        changeover: s.setup_time
                            / (capacity * self.spec.experiment.run_length.as_secs_f64() * on),
                    }
                })
                .collect(),
            conveyors: self
                .conveyors
                .iter()
                .map(|c| ConveyorResult {
                    mean_parts: c.parts.mean(),
                    max_parts: c.parts.max(),
                    full: c.full.mean(),
                    entered: c.entered,
                    time: c.time.clone(),
                    time_by_type: c.time_by_type.clone(),
                    times: c.times.clone(),
                    within_target: c.within_target,
                    gave_up: c.gave_up,
                    within_target_by_type: c.within_target_by_type.clone(),
                    gave_up_by_type: c.gave_up_by_type.clone(),
                    empty: c.empty.mean(),
                    pickup_wait: c.pickup_wait.clone(),
                    requeued: c.requeued.clone(),
                    not_times: c.not_times,
                })
                .collect(),
            resources: self
                .resources
                .iter()
                .zip(&self.spec.resources)
                .map(|(r, spec)| {
                    // With a capacity by time of day, off shift is the share
                    // of units off duty, so busy is of the units on duty.
                    let off_shift = match spec.capacity_by_time {
                        Some(_) => r.off.mean() / f64::from(spec.capacity),
                        None => r.off.mean(),
                    };
                    ResourceResult {
                        // Of the time it's on shift (all the time without a schedule).
                        busy: r.busy.mean() / f64::from(spec.capacity) / working_share(off_shift),
                        walking: r.walking.mean()
                            / f64::from(spec.capacity)
                            / working_share(off_shift),
                        walked: r.walked,
                        off_shift,
                        overtime: r.overtime.mean(),
                        overtime_on_duty: r.overtime_units.mean() / f64::from(spec.capacity),
                    }
                })
                .collect(),
            sinks: self
                .sink_exited
                .iter()
                .zip(&self.sink_times)
                .zip(&self.sink_by_type)
                .zip(&self.sink_spent)
                .map(|(((&exited, times), by_type), spent)| SinkResult {
                    exited,
                    time_in_system: times.clone(),
                    by_type: by_type
                        .iter()
                        .map(|(exited, times)| TypeResult {
                            exited: *exited,
                            time_in_system: times.clone(),
                        })
                        .collect(),
                    value_added: spent[0].clone(),
                    other_processing: spent[1].clone(),
                    travel: spent[2].clone(),
                    cost: [
                        spent[3].clone(),
                        spent[4].clone(),
                        spent[5].clone(),
                        spent[6].clone(),
                    ],
                })
                .collect(),
            lines: self
                .lines
                .iter()
                .map(|l| LineResult {
                    moves: l.moves,
                    stops: l.stops,
                    stopped: l.stopped.mean() / working_share(1.0 - l.on.mean()),
                    stopped_by: l.stopped_by.clone(),
                })
                .collect(),
            vehicles: self
                .fleets
                .iter()
                .map(|f| {
                    let n = f.vehicles.len().max(1) as f64;
                    // Shares of the time on shift (all of it without a schedule).
                    // Breaks count as off shift.
                    let off_shift = f.off.mean() + f.on_break.mean() / n;
                    let on = working_share(off_shift);
                    FleetResult {
                        busy: f.busy.mean() / n / on,
                        empty: f.empty.mean() / n / on,
                        failed: f.failed.mean() / n / on,
                        off_shift,
                        trips: f.trips,
                        delivered: f.delivered,
                        failures: f.failure_count,
                    }
                })
                .collect(),
            measures: {
                let mut measures = self.measuring.results(
                    &self
                        .servers
                        .iter()
                        .map(|s| s.parts.mean())
                        .collect::<Vec<_>>(),
                    &self
                        .conveyors
                        .iter()
                        .map(|c| c.parts.mean())
                        .collect::<Vec<_>>(),
                );
                for ((i, t), path) in self.tracks.iter().zip(&self.track_paths) {
                    measures[*i].over_time = t.result(self.now);
                    measures[*i].path = path.means(self.now);
                }
                measures
            },
            variables: self
                .variable_averages
                .iter()
                .zip(&self.variable_paths)
                .map(|(v, path)| VariableResult {
                    path: path.means(self.now),
                    ..v.result(self.now)
                })
                .collect(),
            totals: Totals {
                in_system: in_system as u64,
                ..self.totals.clone()
            },
            charged_to_parts: self.charged,
        }
    }
}

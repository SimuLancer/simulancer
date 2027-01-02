//! Vehicles: trips on transports, parking, failures and shifts.

use crate::SimTime;
use crate::events::Event;
use crate::spec::{FailureClock, Node};
use crate::trace::{Observer, TraceEvent};

use super::failures::draw_uptime;
use super::{Job, OnBelt, Phase, Sim, TRAVEL, duration};

impl<'a, O: Observer> Sim<'a, O> {
    /// How far apart two objects are for a vehicle: along a transport
    /// between them (either way), or `fallback` if there's none.
    fn distance(&self, a: Node, b: Node, fallback: f64) -> f64 {
        if a == b {
            return 0.0;
        }
        self.spec
            .conveyors
            .iter()
            .find_map(|c| {
                let (_, d) = c.transport_by()?;
                ((c.from == a && c.to == b) || (c.from == b && c.to == a)).then_some(d)
            })
            .unwrap_or(fallback)
    }

    /// Calls a vehicle for a part that just came to a transport. With several
    /// fleets, one waiting there to fill up takes it, or else the vehicle
    /// that gets there first; the fleet listed first on a tie. With none
    /// free, the part waits for whichever fleet comes back first.
    pub(super) fn call_vehicle(&mut self, conveyor: usize) {
        let spec = self.spec;
        let c = &spec.conveyors[conveyor];
        let (fleets, distance) = c.transport_by().expect("a transport");
        if let &[only] = fleets {
            return self.dispatch(only);
        }
        let mut first: Option<(f64, usize)> = None;
        for &fleet in fleets {
            let fs = &self.fleets[fleet];
            if fs.off_shift || !self.in_hand(fleet, self.now) {
                continue;
            }
            let filling = fs.vehicles.iter().any(|v| {
                v.phase == Phase::Waiting && v.job.as_ref().is_some_and(|j| j.conveyor == conveyor)
            });
            let on_break = fs.vehicles.iter().filter(|v| v.busy()).count() >= fs.on_duty;
            let away = if filling {
                Some(-1.0)
            } else if on_break {
                None
            } else {
                fs.vehicles
                    .iter()
                    .filter(|v| v.phase == Phase::Idle)
                    .map(|v| {
                        self.distance(v.at, c.from, distance) / spec.vehicles[fleet].empty_speed
                    })
                    .min_by(f64::total_cmp)
            };
            if let Some(away) = away
                && first.is_none_or(|(best, _)| away < best)
            {
                first = Some((away, fleet));
            }
        }
        if let Some((_, fleet)) = first {
            self.dispatch(fleet);
        }
    }

    /// Sends idle vehicles to the parts that have waited longest, each to
    /// the nearest idle vehicle, which claims as many more waiting at the
    /// same transport as it carries. Vehicles waiting for more parts get
    /// them first.
    pub(super) fn dispatch(&mut self, fleet: usize) {
        let spec = self.spec;
        if self.fleets[fleet].off_shift {
            return;
        }
        for vehicle in 0..self.fleets[fleet].vehicles.len() {
            if self.fleets[fleet].vehicles[vehicle].phase == Phase::Waiting
                && self.claim(fleet, vehicle) > 0
            {
                self.load_next(fleet, vehicle);
            }
        }
        // Parts no vehicle is coming for yet, oldest first.
        let mut pending: Vec<(SimTime, usize, usize)> = Vec::new();
        for (i, c) in spec.conveyors.iter().enumerate() {
            if c.transport_by().is_some_and(|(f, _)| f.contains(&fleet)) {
                for (k, &(_, since, assigned)) in self.conveyors[i].pickup.iter().enumerate() {
                    if !assigned && self.in_hand(fleet, since) {
                        pending.push((since, i, k));
                    }
                }
            }
        }
        pending.sort_by_key(|&(since, i, k)| (since, i, k));
        for (_, conveyor, k) in pending {
            if self.conveyors[conveyor].pickup[k].2 {
                continue; // claimed along with an older part
            }
            let c = &spec.conveyors[conveyor];
            let (_, distance) = c.transport_by().expect("a transport");
            let nearest = self.fleets[fleet]
                .vehicles
                .iter()
                .enumerate()
                .filter(|(_, v)| v.phase == Phase::Idle)
                .map(|(i, v)| (i, self.distance(v.at, c.from, distance)))
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((vehicle, empty)) = nearest else {
                return; // all busy: the next one free comes back here
            };
            // The rest are on break.
            let f = &self.fleets[fleet];
            if f.vehicles.iter().filter(|v| v.busy()).count() >= f.on_duty {
                return;
            }
            let speed = spec.vehicles[fleet].empty_speed;
            let until = self.now + duration(empty / speed);
            let v = &mut self.fleets[fleet].vehicles[vehicle];
            let from = v.at;
            v.phase = Phase::ToPickup;
            self.dirty.fleets.mark(fleet);
            v.at = c.from;
            v.job = Some(Job {
                conveyor,
                started: self.now,
                parts: Vec::new(),
                loaded: 0,
                unloaded: 0,
                wait_until: None,
            });
            self.claim(fleet, vehicle);
            self.observer.record(
                self.now,
                TraceEvent::VehicleTrip {
                    fleet,
                    vehicle,
                    from,
                    to: c.from,
                    until,
                    part: None,
                },
            );
            self.events
                .schedule(until, Event::Vehicle { fleet, vehicle });
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    /// Whether a part waiting since then is for the fleet to carry now: any
    /// part on shift; after a shift with `finish_work`, those that were
    /// already waiting when it ended.
    fn in_hand(&self, fleet: usize, since: SimTime) -> bool {
        self.fleets[fleet].closing.is_none_or(|end| since <= end)
    }

    /// Claims parts waiting at the vehicle's transport, oldest first, while
    /// it has room; returns how many.
    fn claim(&mut self, fleet: usize, vehicle: usize) -> usize {
        let carries = self.spec.vehicles[fleet].carries as usize;
        let closing = self.fleets[fleet].closing;
        let job = self.fleets[fleet].vehicles[vehicle]
            .job
            .as_mut()
            .expect("a vehicle claiming parts has a job");
        let conveyor = job.conveyor;
        let mut claimed = 0;
        for (part, since, assigned) in self.conveyors[conveyor].pickup.iter_mut() {
            if job.parts.len() >= carries {
                break;
            }
            if !*assigned && closing.is_none_or(|end| *since <= end) {
                *assigned = true;
                job.parts.push((*part, *since));
                claimed += 1;
            }
        }
        // Another fleet finishing its shift's work may have waited for these.
        let (fleets, _) = self.spec.conveyors[conveyor]
            .transport_by()
            .expect("a transport");
        if claimed > 0 {
            for &other in fleets.iter().filter(|&&f| f != fleet) {
                self.close_fleet(other);
            }
        }
        claimed
    }

    /// Loads the next part it claimed: the part leaves where it waited.
    fn load_next(&mut self, fleet: usize, vehicle: usize) {
        let job = self.fleets[fleet].vehicles[vehicle]
            .job
            .as_ref()
            .expect("a loading vehicle has a job");
        let (conveyor, (part, since)) = (job.conveyor, job.parts[job.loaded]);
        self.mark_conveyor(conveyor);
        let state = &mut self.conveyors[conveyor];
        let k = state
            .pickup
            .iter()
            .position(|(p, _, _)| p.id == part.id)
            .expect("the part waits for this vehicle");
        state.pickup.remove(k);
        state.in_transit += 1;
        let wait = (self.now - since).as_secs_f64();
        state.pickup_wait.add(wait);
        if let Some(times) = &mut state.times {
            times.add(wait);
        }
        if self.spec.conveyors[conveyor]
            .target_wait
            .is_some_and(|target| wait <= target + 1e-9)
        {
            state.within_target += 1;
        }
        self.observer.record(
            self.now,
            TraceEvent::Loaded {
                part: part.id,
                fleet,
                vehicle,
            },
        );
        let load = duration(
            self.fleets[fleet]
                .handling_rng
                .sample(&self.spec.vehicles[fleet].load_time),
        );
        self.fleets[fleet].vehicles[vehicle].phase = Phase::Loading;
        self.dirty.fleets.mark(fleet);
        self.events
            .schedule(self.now + load, Event::Vehicle { fleet, vehicle });
    }

    /// Sets off with what it loaded.
    pub(super) fn depart(&mut self, fleet: usize, vehicle: usize) {
        let spec = self.spec;
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.wait_generation += 1;
        let job = v.job.as_ref().expect("a departing vehicle has a job");
        let c = &spec.conveyors[job.conveyor];
        let (_, distance) = c.transport_by().expect("a transport");
        let first = job.parts[0].0.id;
        let until = self.now + duration(distance / spec.vehicles[fleet].speed);
        // The trip's cost so far and the drive, shared by the parts on board.
        if let Some(pc) = &spec.part_costs {
            let job = v.job.as_mut().expect("a departing vehicle has a job");
            let share =
                pc.vehicles[fleet] * (until - job.started).as_secs_f64() / job.parts.len() as f64;
            for (part, _) in &mut job.parts {
                part.spent.cost[TRAVEL] += share;
            }
            self.charged += share * job.parts.len() as f64;
        }
        v.phase = Phase::Carrying;
        self.dirty.fleets.mark(fleet);
        v.at = c.to;
        self.observer.record(
            self.now,
            TraceEvent::VehicleTrip {
                fleet,
                vehicle,
                from: c.from,
                to: c.to,
                until,
                part: Some(first),
            },
        );
        self.events
            .schedule(until, Event::Vehicle { fleet, vehicle });
    }

    /// A vehicle finished a step: arrived to pick up, loaded a part, arrived
    /// to deliver, or unloaded a part.
    pub(super) fn vehicle_step(&mut self, fleet: usize, vehicle: usize) {
        let f = &self.spec.vehicles[fleet];
        match self.fleets[fleet].vehicles[vehicle].phase {
            Phase::ToPickup => {
                // More may have come while it drove there.
                self.claim(fleet, vehicle);
                self.load_next(fleet, vehicle);
            }
            Phase::Loading => {
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("a loading vehicle has a job");
                job.loaded += 1;
                let more = job.loaded < job.parts.len();
                if more || self.claim(fleet, vehicle) > 0 {
                    return self.load_next(fleet, vehicle);
                }
                // Loaded what was there: leave when full, or wait for more
                // (at most `waits` from now) while on shift.
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("a loading vehicle has a job");
                let full = job.parts.len() >= f.carries as usize;
                let until = *job.wait_until.get_or_insert(self.now + f.waits);
                let working = !self.fleets[fleet].off_shift && self.fleets[fleet].closing.is_none();
                if full || self.now >= until || !working {
                    self.depart(fleet, vehicle);
                } else {
                    let v = &mut self.fleets[fleet].vehicles[vehicle];
                    v.phase = Phase::Waiting;
                    self.dirty.fleets.mark(fleet);
                    v.wait_generation += 1;
                    let generation = v.wait_generation;
                    self.events.schedule(
                        until,
                        Event::VehicleWait {
                            fleet,
                            vehicle,
                            generation,
                        },
                    );
                }
            }
            Phase::Carrying => self.unload_next(fleet, vehicle),
            Phase::Parking => {
                // Parked: free for the next job, or it fails now if a failure came on the way.
                let v = &mut self.fleets[fleet].vehicles[vehicle];
                v.phase = Phase::Idle;
                self.dirty.fleets.mark(fleet);
                if let Some(mode) = v.due.take() {
                    self.fail_vehicle(fleet, vehicle, mode);
                } else {
                    self.update_vehicle_clocks(fleet, vehicle);
                    self.dispatch(fleet);
                }
                self.close_fleet(fleet);
            }
            Phase::Unloading => {
                // Delivered: at the transport's end, for the next object.
                let job = self.fleets[fleet].vehicles[vehicle]
                    .job
                    .as_mut()
                    .expect("an unloading vehicle has a job");
                let conveyor = job.conveyor;
                let (part, since) = job.parts[job.unloaded];
                job.unloaded += 1;
                let more = job.unloaded < job.parts.len();
                self.mark_conveyor(conveyor);
                let state = &mut self.conveyors[conveyor];
                state.in_transit -= 1;
                state.belt.push_back(OnBelt {
                    part,
                    pos: 0.0,
                    since: self.now,
                    entered: since,
                    fleet,
                });
                self.observer.record(
                    self.now,
                    TraceEvent::Delivered {
                        part: part.id,
                        conveyor,
                    },
                );
                if self.conveyors[conveyor].belt.len() == 1 {
                    self.schedule_reach_end(conveyor);
                }
                self.fleets[fleet].delivered += 1;
                if more {
                    self.unload_next(fleet, vehicle);
                } else {
                    self.finish_job(fleet, vehicle);
                }
            }
            Phase::Idle | Phase::Waiting | Phase::Down => {
                unreachable!("no pending step while idle, waiting or down")
            }
        }
    }

    fn unload_next(&mut self, fleet: usize, vehicle: usize) {
        let unload = duration(
            self.fleets[fleet]
                .handling_rng
                .sample(&self.spec.vehicles[fleet].unload_time),
        );
        // Unloading a part is that part's cost.
        if let Some(pc) = &self.spec.part_costs {
            let cost = pc.vehicles[fleet] * unload.as_secs_f64();
            let job = self.fleets[fleet].vehicles[vehicle]
                .job
                .as_mut()
                .expect("an unloading vehicle has a job");
            job.parts[job.unloaded].0.spent.cost[TRAVEL] += cost;
            self.charged += cost;
        }
        self.fleets[fleet].vehicles[vehicle].phase = Phase::Unloading;
        self.dirty.fleets.mark(fleet);
        self.events
            .schedule(self.now + unload, Event::Vehicle { fleet, vehicle });
    }

    /// Everything delivered: the vehicle is free, or fails if a failure came
    /// during the trip.
    fn finish_job(&mut self, fleet: usize, vehicle: usize) {
        let fs = &mut self.fleets[fleet];
        fs.trips += 1;
        let v = &mut fs.vehicles[vehicle];
        let from = v.job.take().map(|j| j.conveyor);
        v.phase = Phase::Idle;
        self.dirty.fleets.mark(fleet);
        if let Some(mode) = v.due.take() {
            self.fail_vehicle(fleet, vehicle, mode);
        } else {
            self.update_vehicle_clocks(fleet, vehicle);
        }
        self.dispatch(fleet);
        self.park(fleet, vehicle, from);
        self.close_fleet(fleet);
    }

    /// An idle vehicle with nothing to fetch drives to the nearest of its
    /// fleet's `park_at` places, unless it's at one. Distances come from the
    /// transports between two places; with none, the trip it just made
    /// (`last`), as for a pickup.
    fn park(&mut self, fleet: usize, vehicle: usize, last: Option<usize>) {
        let spec = self.spec;
        let f = &spec.vehicles[fleet];
        let v = &self.fleets[fleet].vehicles[vehicle];
        if f.park_at.is_empty() || v.phase != Phase::Idle || f.park_at.contains(&v.at) {
            return;
        }
        let fallback = last
            .and_then(|c| spec.conveyors[c].transport_by())
            .map_or(0.0, |(_, d)| d);
        let at = v.at;
        let (to, meters) = f
            .park_at
            .iter()
            .map(|&p| (p, self.distance(at, p, fallback)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("park_at isn't empty");
        let until = self.now + duration(meters / f.empty_speed);
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.phase = Phase::Parking;
        self.dirty.fleets.mark(fleet);
        v.at = to;
        self.observer.record(
            self.now,
            TraceEvent::VehicleTrip {
                fleet,
                vehicle,
                from: at,
                to,
                until,
                part: None,
            },
        );
        self.events
            .schedule(until, Event::Vehicle { fleet, vehicle });
        self.update_vehicle_clocks(fleet, vehicle);
    }

    /// After a shift with `finish_work`, the fleet stops once it has carried
    /// the parts that waited for it when the shift ended, and no vehicle is
    /// on a trip.
    pub(super) fn close_fleet(&mut self, fleet: usize) {
        let Some(end) = self.fleets[fleet].closing else {
            return;
        };
        if self.fleets[fleet].vehicles.iter().any(|v| v.busy()) {
            return;
        }
        let waiting = self.spec.conveyors.iter().enumerate().any(|(i, c)| {
            c.transport_by().is_some_and(|(f, _)| f.contains(&fleet))
                && self.conveyors[i]
                    .pickup
                    .iter()
                    // One claimed is another fleet's: this one has no vehicle out.
                    .any(|&(_, since, claimed)| !claimed && since <= end)
        });
        if waiting {
            return;
        }
        let fs = &mut self.fleets[fleet];
        fs.closing = None;
        fs.off_shift = true;
        self.dirty.fleets.mark(fleet);
        for vehicle in 0..self.fleets[fleet].vehicles.len() {
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    /// Runs or pauses a vehicle's failure clocks: they run while it's up and
    /// on shift (and on a trip, for `busy_time`), and pause while a failure
    /// is due.
    pub(super) fn update_vehicle_clocks(&mut self, fleet: usize, vehicle: usize) {
        let working = !self.fleets[fleet].off_shift;
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        let busy = v.busy();
        let up = v.phase != Phase::Down && v.due.is_none();
        for (mode, f) in self.spec.vehicles[fleet].failures.iter().enumerate() {
            let should_run = up
                && working
                && match f.clock {
                    FailureClock::ClockTime => true,
                    FailureClock::BusyTime => busy,
                    FailureClock::Parts => unreachable!("validated: vehicles count time"),
                };
            let state = &mut v.failures[mode];
            match (state.running_since, should_run) {
                (Some(since), false) => {
                    state.remaining = state.remaining - (self.now - since);
                    state.running_since = None;
                    state.generation += 1;
                }
                (None, true) => {
                    state.running_since = Some(self.now);
                    state.generation += 1;
                    self.events.schedule(
                        self.now + state.remaining,
                        Event::VehicleFailure {
                            fleet,
                            vehicle,
                            mode,
                            generation: state.generation,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    /// A vehicle's uptime ran out: it fails now if it's free, or once it has
    /// delivered what it's on its way to fetch or carrying.
    pub(super) fn vehicle_failure_due(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        let state = &mut v.failures[mode];
        state.remaining = SimTime::ZERO;
        state.running_since = None;
        state.generation += 1;
        if v.phase == Phase::Idle {
            self.fail_vehicle(fleet, vehicle, mode);
        } else {
            v.due = Some(mode);
            self.update_vehicle_clocks(fleet, vehicle);
        }
    }

    fn fail_vehicle(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let fs = &mut self.fleets[fleet];
        fs.failure_count += 1;
        let v = &mut fs.vehicles[vehicle];
        v.phase = Phase::Down;
        self.dirty.fleets.mark(fleet);
        let downtime = v.failures[mode]
            .downtime_rng
            .sample(&self.spec.vehicles[fleet].failures[mode].downtime);
        self.events.schedule(
            self.now + duration(downtime),
            Event::VehicleRepair {
                fleet,
                vehicle,
                mode,
            },
        );
        self.observer.record(
            self.now,
            TraceEvent::VehicleFailed {
                fleet,
                vehicle,
                failure: mode,
            },
        );
        self.update_vehicle_clocks(fleet, vehicle);
    }

    pub(super) fn repair_vehicle(&mut self, fleet: usize, vehicle: usize, mode: usize) {
        let v = &mut self.fleets[fleet].vehicles[vehicle];
        v.phase = Phase::Idle;
        self.dirty.fleets.mark(fleet);
        let state = &mut v.failures[mode];
        (state.remaining, _) = draw_uptime(
            &mut state.uptime_rng,
            &self.spec.vehicles[fleet].failures[mode].uptime,
        );
        self.observer.record(
            self.now,
            TraceEvent::VehicleRepaired {
                fleet,
                vehicle,
                failure: mode,
            },
        );
        self.update_vehicle_clocks(fleet, vehicle);
        self.dispatch(fleet);
        self.park(fleet, vehicle, None);
        self.close_fleet(fleet);
    }
}

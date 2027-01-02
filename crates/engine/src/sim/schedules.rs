//! Shifts and capacity by time of day: what stops, goes on and finishes.

use crate::SimTime;
use crate::events::Event;
use crate::spec::{Arrivals, CapacityProfile, Node, OnFailure};
use crate::trace::{Observer, TraceEvent};

use super::sources::factor_on;
use super::{Phase, ServerState, Sim, Slot};

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn schedule_change(&mut self, schedule: usize) {
        let spec = self.spec;
        let on = spec.schedules[schedule].is_on(self.now);
        if let Some(at) = spec.schedules[schedule].next_change(self.now) {
            self.events.schedule(at, Event::ScheduleChange { schedule });
        }
        for source in 0..spec.sources.len() {
            if spec.sources[source].schedule != Some(schedule) {
                continue;
            }
            let s = &mut self.sources[source];
            s.off_shift = !on;
            if on {
                // The first arrival of the shift comes at its start (or, with
                // a rate profile, when the rate brings it); waiting
                // deliveries come now.
                if s.held.is_empty()
                    || matches!(spec.sources[source].arrivals, Arrivals::Restock(_))
                {
                    self.first_arrival(source);
                }
            } else {
                s.arrival_generation += 1;
            }
        }
        for server in 0..spec.servers.len() {
            if spec.servers[server].schedule != Some(schedule) {
                continue;
            }
            if on {
                if self.servers[server].closing {
                    // Still finishing the last shift's work: it never stopped.
                    self.servers[server].closing = false;
                    self.refresh_server_capacity(server);
                    continue;
                }
                self.refresh_server_capacity(server);
                self.observer
                    .record(self.now, TraceEvent::ShiftStarted { server });
                self.servers[server].off_shift = false;
                if self.servers[server].down_for.is_none() {
                    self.resume_slots(server);
                }
                self.update_failure_clocks(server);
                self.release_blocked(server);
            } else if spec.schedules[schedule].finish_work {
                self.servers[server].closing = true; // stops when the work in hand is done
                self.closing = true;
                if let Some(profile) = &spec.servers[server].capacity_by_time {
                    // The capacity may already have dropped for the night.
                    let open = self.capacity_before_now(profile) as usize;
                    let rose = open > self.servers[server].open;
                    self.servers[server].open = open;
                    self.mark_server(server);
                    if rose {
                        self.request_pull(server);
                    }
                }
            } else {
                self.stop_server(server);
            }
        }
        let mut freed = false;
        for r in 0..spec.resources.len() {
            if spec.resources[r].schedule == Some(schedule) {
                if on {
                    let res = &mut self.resources[r];
                    freed |= res.off_shift;
                    res.off_shift = false;
                    res.closing = false;
                    freed |= self.refresh_resource_capacity(r);
                } else if spec.schedules[schedule].finish_work {
                    if let Some(profile) = &spec.resources[r].capacity_by_time {
                        let before = self.capacity_before_now(profile);
                        freed |= before > self.resources[r].capacity;
                        self.resources[r].capacity = before;
                    }
                    self.resources[r].closing = true;
                    self.closing = true;
                } else {
                    self.resources[r].off_shift = true;
                }
            }
        }
        if freed {
            self.serve_resource_queue();
        }
        for fleet in 0..spec.vehicles.len() {
            if spec.vehicles[fleet].schedule != Some(schedule) {
                continue;
            }
            let fs = &mut self.fleets[fleet];
            if on {
                fs.off_shift = false;
                fs.closing = None;
            } else if spec.schedules[schedule].finish_work {
                fs.closing = Some(self.now);
            } else {
                fs.off_shift = true;
            }
            // Vehicles waiting for more parts leave with what they have.
            for vehicle in 0..self.fleets[fleet].vehicles.len() {
                if !on && self.fleets[fleet].vehicles[vehicle].phase == Phase::Waiting {
                    self.depart(fleet, vehicle);
                }
                self.update_vehicle_clocks(fleet, vehicle);
            }
            if on {
                self.dispatch(fleet);
            } else {
                self.close_fleet(fleet);
            }
        }
    }

    /// Opens or closes a server's slots to its capacity at this time of
    /// day. Closing never stops a part: a slot in use finishes it, and no new
    /// part starts until fewer are in use than are open. While finishing
    /// the work after a shift, it keeps the capacity it had at the shift's end.
    pub(super) fn refresh_server_capacity(&mut self, server: usize) {
        let Some(profile) = &self.spec.servers[server].capacity_by_time else {
            return;
        };
        if self.servers[server].closing {
            return;
        }
        let open = profile.at(self.now) as usize;
        let rose = open > self.servers[server].open;
        self.servers[server].open = open;
        self.mark_server(server);
        if rose {
            self.request_pull(server);
        }
    }

    /// Puts a resource's units on duty to its capacity at this time of day
    /// (units in use beyond it finish their part first). Whether more are
    /// on duty than before.
    pub(super) fn refresh_resource_capacity(&mut self, r: usize) -> bool {
        let Some(profile) = &self.spec.resources[r].capacity_by_time else {
            return false;
        };
        if self.resources[r].closing {
            return false;
        }
        let capacity = profile.at(self.now);
        let rose = capacity > self.resources[r].capacity;
        self.resources[r].capacity = capacity;
        self.dirty.resources.mark(r);
        rose
    }

    /// The capacity just before now, for something that keeps working after
    /// its shift: the shift's last capacity, not the night's.
    fn capacity_before_now(&self, profile: &CapacityProfile) -> u32 {
        profile.at(SimTime::from_micros(self.now.as_micros() - 1))
    }

    /// A server's shift ends: what it's processing pauses until the next one.
    fn stop_server(&mut self, server: usize) {
        self.mark_server(server);
        self.observer
            .record(self.now, TraceEvent::ShiftEnded { server });
        self.suspend_slots(server, OnFailure::Resume);
        let s = &mut self.servers[server];
        s.off_shift = true;
        s.closing = false;
        self.update_failure_clocks(server);
    }

    /// Servers and resources finishing their work after a shift stop once
    /// there's none left for them. Called after every event.
    pub(super) fn finish_overtime(&mut self) {
        for server in 0..self.servers.len() {
            if self.servers[server].closing && !self.has_work(server) {
                self.stop_server(server);
            }
        }
        for r in 0..self.resources.len() {
            if self.resources[r].closing && self.resources[r].in_use == 0 {
                let needed = (0..self.spec.servers.len()).any(|s| {
                    self.spec.servers[s].needs.iter().any(|&(x, _)| x == r) && self.has_work(s)
                });
                if !needed {
                    let res = &mut self.resources[r];
                    res.closing = false;
                    res.off_shift = true;
                    self.dirty.resources.mark(r);
                }
            }
        }
    }

    /// Whether a server has work in hand: parts in it, or parts that can
    /// still come to it (on its way in, in an upstream object that's still
    /// working, or from a source still on shift).
    fn has_work(&self, server: usize) -> bool {
        let busy = |s: &ServerState| !s.staging.is_empty() || s.slots.in_use() > 0;
        if busy(&self.servers[server]) {
            return true;
        }
        let mut seen = vec![server];
        let mut stack = vec![server];
        while let Some(s) = stack.pop() {
            for &c in &self.spec.servers[s].inputs {
                if !self.conveyors[c].belt.is_empty() {
                    return true;
                }
                match self.spec.conveyors[c].from {
                    Node::Source(src) => {
                        let source = &self.sources[src];
                        // A source replaying arrival times has no shift: it
                        // counts as still sending only for a part due now,
                        // so its next arrival (after hours, or none left)
                        // doesn't keep the server working. A rate by time
                        // of day sends only while the rate is above zero.
                        let sending = match &self.spec.sources[src].arrivals {
                            Arrivals::Trace(_) => source.trace_due.is_some_and(|t| t <= self.now),
                            Arrivals::Profile {
                                periods, weekly, ..
                            } => {
                                !source.off_shift
                                    && Arrivals::rate_at(periods, *weekly, self.now)
                                        * factor_on(&source.day_factors, self.now)
                                        > 0.0
                            }
                            _ => !source.off_shift,
                        };
                        if sending || !source.held.is_empty() {
                            return true;
                        }
                    }
                    Node::Server(up) if !seen.contains(&up) => {
                        let state = &self.servers[up];
                        if !state.off_shift && busy(state) {
                            return true;
                        }
                        seen.push(up);
                        stack.push(up);
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// Pauses every part being processed (a failure, or the end of a shift).
    pub(super) fn suspend_slots(&mut self, server: usize, how: OnFailure) {
        self.mark_server(server);
        let now = self.now;
        let s = &mut self.servers[server];
        for slot in 0..s.slots.len() {
            if let Slot::Busy {
                part,
                finish,
                total,
                holds,
            } = s.slots[slot]
            {
                let remaining = match how {
                    OnFailure::Resume => finish - now,
                    OnFailure::Restart => total,
                    OnFailure::Scrap => unreachable!("scrapped before suspending"),
                };
                s.slots.set(
                    slot,
                    Slot::Suspended {
                        part,
                        remaining,
                        total,
                        holds,
                    },
                );
                s.slot_generation[slot] += 1; // cancel the scheduled ProcessDone
            }
        }
    }

    /// Continues every paused part (after a repair, or at a shift's start).
    pub(super) fn resume_slots(&mut self, server: usize) {
        self.mark_server(server);
        for slot in 0..self.servers[server].slots.len() {
            if let Slot::Suspended {
                part,
                remaining,
                total,
                holds,
            } = self.servers[server].slots[slot]
            {
                let finish = self.now + remaining;
                self.servers[server].slots.set(
                    slot,
                    Slot::Busy {
                        part,
                        finish,
                        total,
                        holds,
                    },
                );
                self.schedule_process_done(server, slot, finish);
            }
        }
    }
}

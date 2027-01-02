//! Servers' failures: their clocks, stops and repairs.

use crate::SimTime;
use crate::events::Event;
use crate::rng::Rng;
use crate::spec::{FailureClock, OnFailure, Uptime};
use crate::trace::{Observer, TraceEvent};

use super::{Sim, Slot, duration};

/// The uptime until a failure's next occurrence: a time, or a number of parts.
pub(super) fn draw_uptime(rng: &mut Rng, uptime: &Uptime) -> (SimTime, u32) {
    match uptime {
        Uptime::Time(d) => (duration(rng.sample(d)), 0),
        Uptime::Parts(c) => (SimTime::ZERO, rng.count(c)),
    }
}

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn update_failure_clocks(&mut self, server: usize) {
        let s = &mut self.servers[server];
        let up = s.is_up();
        let busy = s.any_busy();
        for (mode, f) in self.spec.servers[server].failures.iter().enumerate() {
            let state = &mut s.failures[mode];
            if state.by_parts {
                // Due once the count is reached, and happens at once (after
                // the events already scheduled for now, like the other parts
                // of a batch finishing) while the server is up.
                match (state.running_since.is_some(), up && state.parts_left == 0) {
                    (true, false) => {
                        state.running_since = None;
                        state.generation += 1;
                    }
                    (false, true) => {
                        state.running_since = Some(self.now);
                        state.generation += 1;
                        self.events.schedule(
                            self.now,
                            Event::Failure {
                                server,
                                mode,
                                generation: state.generation,
                            },
                        );
                    }
                    _ => {}
                }
                continue;
            }
            let should_run = up
                && match f.clock {
                    FailureClock::ClockTime => true,
                    FailureClock::BusyTime => busy,
                    FailureClock::Parts => unreachable!("handled above"),
                };
            match (state.running_since, should_run) {
                (Some(since), false) => {
                    state.remaining = state.remaining - (self.now - since);
                    state.running_since = None;
                    state.generation += 1; // cancel the scheduled failure
                }
                (None, true) => {
                    state.running_since = Some(self.now);
                    state.generation += 1;
                    self.events.schedule(
                        self.now + state.remaining,
                        Event::Failure {
                            server,
                            mode,
                            generation: state.generation,
                        },
                    );
                }
                _ => {}
            }
        }
    }

    pub(super) fn fail(&mut self, server: usize, mode: usize) {
        self.mark_server(server);
        let now = self.now;
        let on_failure = self.spec.servers[server].failures[mode].on_failure;
        let s = &mut self.servers[server];
        let state = &mut s.failures[mode];
        state.remaining = SimTime::ZERO;
        state.running_since = None;
        state.generation += 1;
        s.down_for = Some(mode);
        s.down_since = now;
        s.failure_count += 1;
        self.observer.record(
            now,
            TraceEvent::Failed {
                server,
                failure: mode,
            },
        );
        if on_failure == OnFailure::Scrap {
            self.scrap_in_hand(server);
        } else {
            self.suspend_slots(server, on_failure);
        }
        if !self.start_repair(server, mode) {
            self.repair_queue.push_back((server, mode));
        }
        self.update_failure_clocks(server);
    }

    /// Starts a failure's repair if the units it needs are free (it holds
    /// them until it's done); false if it has to wait for them.
    pub(super) fn start_repair(&mut self, server: usize, mode: usize) -> bool {
        let needs = &self.spec.servers[server].failures[mode].needs;
        if !needs.iter().all(|&(r, units)| {
            !self.resources[r].off_shift
                && self.resources[r].in_use + units <= self.resources[r].capacity
        }) {
            return false;
        }
        for &(r, units) in needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
        }
        let s = &mut self.servers[server];
        let downtime = s.failures[mode]
            .downtime_rng
            .sample(&self.spec.servers[server].failures[mode].downtime);
        self.events.schedule(
            self.now + duration(downtime),
            Event::Repair { server, mode },
        );
        true
    }

    /// A failure scraps the parts in hand: each leaves the model, lost, and
    /// gives back the units it held or carried.
    fn scrap_in_hand(&mut self, server: usize) {
        let spec = &self.spec.servers[server];
        let mut freed = false;
        for slot in 0..self.servers[server].slots.len() {
            let (mut part, holds) = match self.servers[server].slots[slot] {
                Slot::Busy { part, holds, .. } | Slot::Suspended { part, holds, .. } => {
                    (part, holds)
                }
                _ => continue,
            };
            if holds {
                self.return_needs(server, slot, part.id);
                freed |= !spec.needs.is_empty();
            }
            let st = &mut self.servers[server];
            st.slots.set(slot, Slot::Idle);
            st.slot_generation[slot] += 1; // cancel its ProcessDone
            st.scrapped += 1;
            self.totals.lost += 1;
            self.lose_riders(part.id);
            self.observer.record(
                self.now,
                TraceEvent::Scrapped {
                    part: part.id,
                    server,
                },
            );
            // What it carried comes back too (waiting servers try again).
            self.give_back(&mut part, None);
        }
        if freed {
            self.serve_resource_queue();
        }
    }

    pub(super) fn repair(&mut self, server: usize, mode: usize) {
        self.mark_server(server);
        let needs = &self.spec.servers[server].failures[mode].needs;
        for &(r, units) in needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use -= units;
        }
        let s = &mut self.servers[server];
        s.down_for = None;
        let stop = (self.now - s.down_since).as_secs_f64();
        s.stops.add(stop);
        let state = &mut s.failures[mode];
        (state.remaining, state.parts_left) = draw_uptime(
            &mut state.uptime_rng,
            &self.spec.servers[server].failures[mode].uptime,
        );
        self.observer.record(
            self.now,
            TraceEvent::Repaired {
                server,
                failure: mode,
            },
        );
        // Off shift, paused parts wait for the next shift.
        if !self.servers[server].off_shift {
            self.resume_slots(server);
        }
        self.update_failure_clocks(server);
        self.release_blocked(server);
        if !needs.is_empty() {
            self.serve_resource_queue();
        }
    }
}

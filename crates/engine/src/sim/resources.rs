//! Shared resources: units taken and given back, those parts carry, and those
//! that walk.

use crate::SimTime;
use crate::events::Event;
use crate::spec::ServerKind;
use crate::trace::{Observer, PartId, TraceEvent};

use super::{Part, Sim, duration};

impl<'a, O: Observer> Sim<'a, O> {
    /// Sends the units `server` needs of resources that walk, for the part in
    /// `slot`: the nearest free ones (on duty first). Returns how long until
    /// the last gets there.
    pub(super) fn walk_to(&mut self, server: usize, slot: usize) -> SimTime {
        let spec = self.spec;
        let mut longest = SimTime::ZERO;
        for &(r, n) in &spec.servers[server].needs {
            let Some(w) = &spec.resources[r].walks else {
                continue;
            };
            self.dirty.resources.mark(r);
            for _ in 0..n {
                let res = &mut self.resources[r];
                let on_duty = res.capacity as usize;
                let nearest = |duty_only: bool| {
                    res.units
                        .iter()
                        .enumerate()
                        .filter(|(i, u)| u.free && (!duty_only || *i < on_duty))
                        .min_by(|a, b| {
                            w.distances[a.1.at][server].total_cmp(&w.distances[b.1.at][server])
                        })
                        .map(|(i, _)| i)
                };
                let Some(i) = nearest(true).or_else(|| nearest(false)) else {
                    break;
                };
                let unit = &mut res.units[i];
                let meters = w.distances[unit.at][server];
                let time = duration(meters / w.speed);
                unit.free = false;
                unit.at = server;
                unit.until = self.now + time;
                res.walked += meters;
                longest = longest.max(time);
                let slots = &mut self.walkers[server];
                if slots.len() <= slot {
                    slots.resize_with(slot + 1, Vec::new);
                }
                slots[slot].push((r, i));
            }
        }
        if longest > SimTime::ZERO {
            self.events
                .schedule(self.now + longest, Event::Walked { server });
        }
        longest
    }

    /// The walking units a slot held, no longer its own.
    fn take_walkers(&mut self, server: usize, slot: usize) -> Vec<(usize, usize)> {
        self.walkers[server]
            .get_mut(slot)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Whether every unit a start needs is free: `needs`, plus `takes` for
    /// each part it starts (a whole batch).
    pub(super) fn resources_available(&self, server: usize) -> bool {
        let s = &self.spec.servers[server];
        s.needs
            .iter()
            .chain(&s.takes)
            .all(|&(r, _)| !self.short_of(server, r))
    }

    /// Whether resource `r` lacks the units a start at `server` needs of it:
    /// off shift, kept for a waiting repair, or too few free.
    pub(super) fn short_of(&self, server: usize, r: usize) -> bool {
        let s = &self.spec.servers[server];
        let per_start = if let ServerKind::Batch(n) = s.kind {
            // The batch about to start: a partial one, after its longest wait, takes less.
            match self.servers[server].staging.len() {
                0 => n,
                staged => staged as u32,
            }
        } else {
            1
        };
        let needs: u32 = s.needs.iter().filter(|x| x.0 == r).map(|x| x.1).sum();
        let takes: u32 = s.takes.iter().filter(|x| x.0 == r).map(|x| x.1).sum();
        let units = needs + takes * per_start;
        // A repair waiting for a resource goes first: parts don't take it meanwhile.
        let repair_waits = self.repair_queue.iter().any(|&(server, mode)| {
            self.spec.servers[server].failures[mode]
                .needs
                .iter()
                .any(|&(x, _)| x == r)
        });
        self.resources[r].off_shift
            || repair_waits
            || self.resources[r].in_use + units > self.resources[r].capacity
    }

    /// A part starting at `server` takes the units in its `takes`, and carries them.
    pub(super) fn take_carried(&mut self, server: usize, part: &mut Part) {
        for &(r, units) in &self.spec.servers[server].takes {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
            part.carrying[self.carried[r].expect("taken resources are carried")] += units;
        }
    }

    /// Gives back what a part carries of `resources` (all it carries, with
    /// `None`); waiting servers then try again.
    pub(super) fn give_back(&mut self, part: &mut Part, resources: Option<&[usize]>) {
        let mut any = false;
        for r in 0..self.carried.len() {
            let Some(slot) = self.carried[r] else {
                continue;
            };
            if resources.is_some_and(|list| !list.contains(&r)) || part.carrying[slot] == 0 {
                continue;
            }
            self.dirty.resources.mark(r);
            self.resources[r].in_use -= part.carrying[slot];
            part.carrying[slot] = 0;
            any = true;
        }
        if any {
            self.serve_resource_queue();
        }
    }

    /// The units `server` holds for the part in `slot` go back, walking ones
    /// too. Waiting servers don't try again yet: that's the caller's.
    pub(super) fn return_needs(&mut self, server: usize, slot: usize, part: PartId) {
        for (r, unit) in self.take_walkers(server, slot) {
            self.resources[r].units[unit].free = true;
        }
        for &(r, units) in &self.spec.servers[server].needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use -= units;
            self.observer.record(
                self.now,
                TraceEvent::ResourceReturned {
                    resource: r,
                    units,
                    server,
                    part,
                },
            );
        }
    }

    /// Units came back: waiting servers try again, in the order they
    /// started waiting. Those that still can't start queue up again, in the
    /// same order.
    pub(super) fn serve_resource_queue(&mut self) {
        // Repairs first, in the order they started waiting.
        if !self.repair_queue.is_empty() {
            let repairs = std::mem::take(&mut self.repair_queue);
            for (server, mode) in repairs {
                if !self.start_repair(server, mode) {
                    self.repair_queue.push_back((server, mode));
                }
            }
        }
        let mut waiting = std::mem::take(&mut self.resource_queue);
        if self.spec.resources.iter().any(|r| !r.order.is_empty()) {
            let spec = self.spec;
            // Stable: servers no `order` lists keep the order they started waiting.
            let rank = |server: usize| {
                spec.servers[server]
                    .needs
                    .iter()
                    .filter_map(|&(r, _)| spec.resources[r].order.iter().position(|&s| s == server))
                    .min()
                    .unwrap_or(usize::MAX)
            };
            waiting.make_contiguous().sort_by_key(|&s| rank(s));
        }
        for server in waiting {
            self.mark_server(server);
            self.servers[server].waiting_for_resources = false;
            self.pull(server);
        }
    }
}

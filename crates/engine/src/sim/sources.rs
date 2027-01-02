//! Sources: arrivals, restocking and the parts they make.

use std::sync::atomic::Ordering;

use crate::SimTime;
use crate::events::Event;
use crate::measuring::NO_STARTS;
use crate::spec::{Arrivals, Distribution, MAX_CARRIED, Node, OrderQuantity, Place, WhenBlocked};
use crate::trace::{Observer, TraceEvent};

use super::routing::pick_output;
use super::{OnBelt, Part, Sim, Spent, duration};

/// The factor on the day of `t`: 1 without a `day_factor`.
pub(super) fn factor_on(factors: &[f64], t: SimTime) -> f64 {
    if factors.is_empty() {
        return 1.0;
    }
    let day = (t.as_secs_f64() / 86_400.0).floor() as usize;
    factors[day.min(factors.len() - 1)]
}

/// Parts a source would be expected to send between two times at its rate,
/// with nothing in its way: the mean time between arrivals, or the rate
/// by time of day times the day's `day_factor`, times the mean group. None
/// for restocking and replayed times (a replayed arrival comes late, it
/// isn't lost).
pub(super) fn expected_arrivals(
    source: &crate::spec::Source,
    factors: &[f64],
    from: SimTime,
    to: SimTime,
) -> f64 {
    if factors.is_empty() {
        return expected_at_rate(source, from, to);
    }
    // Day by day, each at its own factor.
    const DAY: i64 = 86_400_000_000;
    let mut total = 0.0;
    let mut t = from;
    while t < to {
        let midnight = SimTime::from_micros((t.as_micros().div_euclid(DAY) + 1) * DAY);
        let until = midnight.min(to);
        total += expected_at_rate(source, t, until) * factor_on(factors, t);
        t = until;
    }
    total
}

/// [`expected_arrivals`] without a `day_factor`.
fn expected_at_rate(source: &crate::spec::Source, from: SimTime, to: SimTime) -> f64 {
    let (from, to) = (from.as_secs_f64(), to.as_secs_f64());
    let arrivals = match &source.arrivals {
        Arrivals::Interarrival(d) => {
            let mean = d.mean();
            if mean > 0.0 { (to - from) / mean } else { 0.0 }
        }
        Arrivals::Profile {
            periods, weekly, ..
        } => Arrivals::expected_between(periods, *weekly, from, to),
        Arrivals::Restock(_) | Arrivals::Trace(_) => 0.0,
    };
    arrivals * source.group.as_ref().map_or(1.0, |g| g.mean())
}

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn arrival(&mut self, source: usize) {
        let spec = &self.spec.sources[source];
        // A replayed row (#316): the one just due, scheduled last.
        let row = spec
            .replay
            .as_ref()
            .map(|_| self.sources[source].trace_next - 1);
        let n = match (&spec.replay, row, &spec.group) {
            (Some(r), Some(row), _) if !r.quantities.is_empty() => r.quantities[row],
            (_, _, None) => 1,
            (_, _, Some(count)) => self.sources[source].group_rng.count(count),
        };
        self.sources[source].replay_row = row;
        self.deliver(source, n);
    }

    /// `n` new parts at a source get on in order; once one has to wait, the
    /// rest wait behind it (or, with `drop`, each that can't is lost). The
    /// next arrival time starts when the last has got on.
    fn deliver(&mut self, source: usize, n: u32) {
        let spec = self.spec;
        let source_spec = &spec.sources[source];
        for _ in 0..n {
            if self.too_many_parts() {
                return; // the run stops at the next event
            }
            let part = self.create_part(source);
            self.refresh_readings();
            let state = &mut self.sources[source];
            let target = pick_output(
                &source_spec.routing,
                &source_spec.outputs,
                &part,
                self.now,
                &self.variables,
                &mut state.routing_rng,
                &mut state.next_output,
            );
            if self.sources[source].held.is_empty()
                && self.try_send(part, target, &source_spec.outputs, &source_spec.routing)
            {
                continue;
            }
            match source_spec.when_blocked {
                WhenBlocked::Wait => {
                    self.dirty.sources.mark(source);
                    self.sources[source].held.push_back((part, target));
                }
                WhenBlocked::Drop => {
                    self.sources[source].lost += 1;
                    self.totals.lost += 1;
                    self.observer.record(
                        self.now,
                        TraceEvent::Lost {
                            part: part.id,
                            source,
                        },
                    );
                }
            }
        }
        match self.sources[source].held.front() {
            None => self.schedule_arrival(source),
            Some(&(_, target)) => self.wait_for(target, &source_spec.outputs),
        }
    }

    /// Parts a queue starts with, at time 0.
    pub(super) fn stock_queues(&mut self) {
        for conveyor in 0..self.spec.conveyors.len() {
            let Some((entity, n)) = self.spec.conveyors[conveyor].starts_with else {
                continue;
            };
            for _ in 0..n {
                if self.too_many_parts() {
                    return; // the run stops at its first event
                }
                let mut part = Part {
                    id: self.next_part,
                    created: self.now,
                    entity,
                    attributes: self.default_attributes,
                    carrying: [0; MAX_CARRIED],
                    starts: NO_STARTS,
                    spent: Spent::default(),
                    left: None,
                    group: None,
                };
                self.next_part += 1;
                self.totals.created += 1;
                self.passed(&mut part, None, Some(Place::Conveyor(conveyor)));
                self.observer.record(
                    self.now,
                    TraceEvent::Stocked {
                        part: part.id,
                        conveyor,
                        entity,
                    },
                );
                self.conveyors[conveyor].belt.push_back(OnBelt {
                    part,
                    pos: 0.0,
                    since: self.now,
                    entered: self.now,
                    fleet: 0,
                });
                self.conveyors[conveyor].entered += 1;
            }
            if n > 0 {
                self.schedule_reach_end(conveyor);
            }
        }
    }

    /// A restocking source checks its stock position and orders if it's at
    /// or below the reorder point.
    pub(super) fn review(&mut self, source: usize) {
        let Arrivals::Restock(r) = &self.spec.sources[source].arrivals else {
            return;
        };
        let q = r.queue;
        let initial = self.spec.conveyors[q]
            .starts_with
            .map_or(0, |(_, n)| u64::from(n));
        let s = &self.sources[source];
        let mut position = (initial + s.created_total + s.on_order) as i64
            - self.conveyors[q].departed_total as i64;
        let reorder_point = i64::from(r.reorder_point);
        while position <= reorder_point {
            if self.sources[source].on_order > self.most_parts {
                self.ordered_too_many = true;
                return; // the run stops at the next event
            }
            let quantity = match r.quantity {
                OrderQuantity::Fixed(q) => i64::from(q),
                OrderQuantity::UpTo(level) => i64::from(level) - position,
            };
            if quantity <= 0 {
                return; // validated: up-to levels are above the reorder point
            }
            let s = &mut self.sources[source];
            self.dirty.sources.mark(source);
            s.on_order += quantity as u64;
            s.orders += 1;
            let lead = duration(s.lead_rng.sample(&r.lead_time));
            self.events.schedule(
                self.now + lead,
                Event::Delivery {
                    source,
                    parts: quantity as u32,
                },
            );
            position += quantity;
        }
    }

    /// An order arrives: delivered now, or at the next shift if off shift.
    pub(super) fn delivery(&mut self, source: usize, parts: u32) {
        let s = &mut self.sources[source];
        self.dirty.sources.mark(source);
        s.on_order -= u64::from(parts);
        if s.off_shift {
            s.pending.push_back(parts);
        } else {
            self.deliver(source, parts);
        }
    }

    /// A new part at a source, its type drawn from the source's mix.
    fn create_part(&mut self, source: usize) -> Part {
        let creates = &self.spec.sources[source].creates;
        let replay = self.spec.sources[source]
            .replay
            .as_deref()
            .zip(self.sources[source].replay_row);
        let entity = if let Some((r, row)) = replay.filter(|(r, _)| !r.types.is_empty()) {
            r.types[row]
        } else if creates.len() == 1 {
            creates[0].0
        } else {
            // Drawn from the source's own stream, so adding a type elsewhere
            // doesn't change these draws.
            let u = 1.0 - self.sources[source].type_rng.open01(); // [0, 1)
            let mut cumulative = 0.0;
            creates
                .iter()
                .find(|(_, share)| {
                    cumulative += share;
                    u < cumulative
                })
                .unwrap_or(creates.last().expect("validated: at least one type"))
                .0
        };
        let mut part = Part {
            id: self.next_part,
            created: self.now,
            entity,
            attributes: self.default_attributes,
            carrying: [0; MAX_CARRIED],
            starts: NO_STARTS,
            spent: Spent::default(),
            left: None,
            group: None,
        };
        self.next_part += 1;
        self.sources[source].created += 1;
        self.sources[source].created_total += 1;
        self.totals.created += 1;
        self.observer.record(
            self.now,
            TraceEvent::Created {
                part: part.id,
                source,
                entity,
            },
        );
        // The file's attributes first, so the source's `sets` can read them.
        if let Some((r, row)) = replay {
            for (attribute, values) in &r.attributes {
                part.attributes[*attribute] = values[row];
            }
        }
        self.passed(&mut part, None, Some(Place::Source(source)));
        self.set_attributes(&mut part, Node::Source(source));
        part
    }

    /// The first arrival of the run or of a shift: at once with a time
    /// between arrivals, drawn from the rate with a profile.
    pub(super) fn first_arrival(&mut self, source: usize) {
        match self.spec.sources[source].arrivals {
            Arrivals::Interarrival(_) => {
                let generation = self.sources[source].arrival_generation;
                self.events
                    .schedule(self.now, Event::Arrival { source, generation });
            }
            Arrivals::Profile { .. } | Arrivals::Trace(_) => self.schedule_arrival(source),
            // Deliveries that waited for the shift come now.
            Arrivals::Restock(_) => {
                while let Some(parts) = self.sources[source].pending.pop_front() {
                    self.deliver(source, parts);
                }
            }
        }
    }

    fn schedule_arrival(&mut self, source: usize) {
        if self.sources[source].off_shift {
            return; // the next shift's start brings the next arrival
        }
        let at = match &self.spec.sources[source].arrivals {
            Arrivals::Restock(_) => return, // orders bring parts, not a clock
            Arrivals::Interarrival(d) => self.now + duration(self.sources[source].rng.sample(d)),
            // The next time in the data; one that went by while the source
            // was blocked comes at once, so none is lost.
            Arrivals::Trace(times) => {
                let s = &mut self.sources[source];
                let Some(&t) = times.get(s.trace_next) else {
                    s.trace_due = None;
                    return;
                };
                s.trace_next += 1;
                let at = duration(t).max(self.now);
                s.trace_due = Some(at);
                at
            }
            Arrivals::Profile {
                periods, weekly, ..
            } => {
                // Thinning: candidates at the highest rate, each kept with
                // probability rate(t) / highest rate.
                let s = &mut self.sources[source];
                let busiest = if s.day_factors.is_empty() {
                    1.0
                } else {
                    s.day_factors.iter().copied().fold(0.0, f64::max)
                };
                let max = periods.iter().map(|p| p.2).fold(0.0, f64::max) * busiest;
                if max <= 0.0 {
                    return; // never any arrivals
                }
                let candidate = Distribution::Exponential { mean: 1.0 / max };
                let mut t = self.now;
                let cancel = self.cancel;
                loop {
                    if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
                        return; // the run stops at the next event
                    }
                    t += duration(s.rng.sample(&candidate));
                    if t >= self.end {
                        return;
                    }
                    let u = 1.0 - s.thinning_rng.open01(); // [0, 1)
                    if u * max
                        < Arrivals::rate_at(periods, *weekly, t) * factor_on(&s.day_factors, t)
                    {
                        break t;
                    }
                }
            }
        };
        let generation = self.sources[source].arrival_generation;
        self.events
            .schedule(at, Event::Arrival { source, generation });
    }

    /// A conveyor the source was waiting for has room: held parts get on in
    /// order, and the next interarrival time starts when the last is on.
    pub(super) fn release_held(&mut self, source: usize) {
        if self.sources[source].held.is_empty() {
            return; // already left by another conveyor (`first_available`)
        }
        let spec = &self.spec.sources[source];
        let outputs = &spec.outputs;
        while let Some(&(part, target)) = self.sources[source].held.front() {
            if !self.try_send(part, target, outputs, &spec.routing) {
                self.wait_for(target, outputs);
                return;
            }
            self.dirty.sources.mark(source);
            self.sources[source].held.pop_front();
        }
        self.schedule_arrival(source);
    }
}

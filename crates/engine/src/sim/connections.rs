//! Conveyors, queues and transports: getting on, waiting, matching, giving up
//! and leaving.

use crate::events::Event;
use crate::spec::{Hold, Node, Place, QueueOrder, ServerKind};
use crate::trace::{Observer, PartId, TraceEvent};

use super::{
    EPS, Gate, OnBelt, Part, Sim, TRAVEL, WAITING, after, duration, no_length, place, time_for,
};

impl<'a, O: Observer> Sim<'a, O> {
    pub(super) fn try_enter(&mut self, conveyor: usize, mut part: Part) -> bool {
        self.mark_conveyor(conveyor);
        let c = &self.spec.conveyors[conveyor];
        if !self.conveyors[conveyor].can_enter(c, self.now) {
            return false;
        }
        let left = (!self.rerouting).then(|| place(c.from));
        self.passed(&mut part, left, Some(Place::Conveyor(conveyor)));
        let state = &mut self.conveyors[conveyor];
        if c.transport_by().is_some() {
            // Waits where it is for a vehicle.
            state.pickup.push_back((part, self.now, false));
            state.entered += 1;
            self.observer.record(
                self.now,
                TraceEvent::EnteredConveyor {
                    part: part.id,
                    conveyor,
                },
            );
            self.call_vehicle(conveyor);
            return true;
        }
        // Where it goes in line: at the back, unless a queue's order puts it ahead.
        let belt = &state.belt;
        let (now, variables) = (self.now, &self.variables);
        let ahead_of = |behind: &dyn Fn(&Part) -> bool| belt.iter().position(|p| behind(&p.part));
        let key = |p: &Part| {
            c.order
                .key(&p.attributes, p.entity, now, variables)
                .unwrap_or(0.0)
        };
        let at = match &c.order {
            QueueOrder::FirstIn => None,
            QueueOrder::LastIn => Some(0),
            QueueOrder::ByType(rank) => ahead_of(&|p| rank[p.entity] > rank[part.entity]),
            order => {
                let mine = key(&part);
                if order.lowest_first() {
                    ahead_of(&|p| key(p) > mine)
                } else {
                    ahead_of(&|p| key(p) < mine)
                }
            }
        }
        .unwrap_or(belt.len());
        // Never ahead of the parts a signal or a match already let go.
        let at = match state.gate {
            Gate::Signal { released } | Gate::Match { released } => at.max(released),
            Gate::Open | Gate::Condition { .. } | Gate::Live => at,
        };
        state.belt.insert(
            at,
            OnBelt {
                part,
                pos: 0.0,
                since: self.now,
                entered: self.now,
                fleet: 0,
            },
        );
        state.entered += 1;
        self.observer.record(
            self.now,
            TraceEvent::EnteredConveyor {
                part: part.id,
                conveyor,
            },
        );
        // A new front part reaches the end (of a queue: at once).
        if at == 0 {
            self.schedule_reach_end(conveyor);
            if c.preempts.is_some() {
                self.preempt(conveyor);
            }
        } else if let Node::Server(server) = c.to
            && let ServerKind::Assembly { by_group: true, .. } = self.spec.servers[server].kind
            && self.servers[server].kit_group.is_none()
        {
            // A group kit looks at every part waiting: this one may complete one.
            self.request_pull(server);
        }
        if let Some(patience) = &c.patience {
            self.refresh_readings();
            let state = &mut self.conveyors[conveyor];
            let wait = duration(time_for(
                patience.get(part.entity),
                &part,
                self.now,
                &self.variables,
                &mut state.patience_rng,
                &mut state.not_times,
            ));
            self.events.schedule(
                self.now + wait,
                Event::GiveUp {
                    conveyor,
                    part: part.id,
                },
            );
        }
        if let Some(Hold::Match(m)) = c.hold {
            self.try_match(m);
        }
        true
    }

    /// A match lets go a part from each of its queues, as many times as each
    /// has one waiting (with the same value of its attribute, when it has
    /// one), and the queues' fronts move on.
    fn try_match(&mut self, m: usize) {
        let spec = self.spec;
        let group = &spec.matches[m];
        let mut matched = false;
        loop {
            let unreleased = |sim: &Self, q: usize| {
                let state = &sim.conveyors[q];
                let Gate::Match { released } = state.gate else {
                    unreachable!("a matched queue has a match gate");
                };
                (released, state.belt.len())
            };
            match group.by {
                None => {
                    if !group.queues.iter().all(|&q| {
                        let (released, waiting) = unreleased(self, q);
                        waiting > released
                    }) {
                        break;
                    }
                }
                Some(attribute) => {
                    // The first value, in the first queue's order, that every
                    // queue has waiting; each queue's first part with it moves
                    // up to just behind the parts already let go.
                    let first = group.queues[0];
                    let (released, _) = unreleased(self, first);
                    let value = self.conveyors[first]
                        .belt
                        .iter()
                        .skip(released)
                        .map(|p| p.part.attributes[attribute])
                        .find(|v| {
                            group.queues[1..].iter().all(|&q| {
                                let (r, _) = unreleased(self, q);
                                self.conveyors[q]
                                    .belt
                                    .iter()
                                    .skip(r)
                                    .any(|p| p.part.attributes[attribute] == *v)
                            })
                        });
                    let Some(value) = value else {
                        break;
                    };
                    for &q in &group.queues {
                        let (r, _) = unreleased(self, q);
                        let belt = &mut self.conveyors[q].belt;
                        let at = r + belt
                            .iter()
                            .skip(r)
                            .position(|p| p.part.attributes[attribute] == value)
                            .expect("checked");
                        if at != r {
                            let part = belt.remove(at).expect("found");
                            belt.insert(r, part);
                            if r == 0 {
                                // A new front part: when it gets to the end.
                                self.schedule_reach_end(q);
                            }
                        }
                    }
                }
            }
            for &q in &group.queues {
                self.mark_conveyor(q);
                if let Gate::Match { released } = &mut self.conveyors[q].gate {
                    *released += 1;
                }
            }
            matched = true;
        }
        if matched {
            for &q in &group.queues {
                self.kick(q);
            }
        }
    }

    /// A part's patience ran out: if it's still waiting in the queue, it
    /// leaves and is lost, and there's room for another.
    pub(super) fn give_up(&mut self, conveyor: usize, part: PartId) {
        self.mark_conveyor(conveyor);
        let state = &mut self.conveyors[conveyor];
        let Some(at) = state.belt.iter().position(|p| p.part.id == part) else {
            return; // already taken
        };
        // A part taken out of service and put back has been served: it waits
        // for the rest and doesn't give up.
        if state.belt[at].part.left.is_some() {
            return;
        }
        let mut gone = state.belt.remove(at).expect("found").part;
        if let Some(released) = state.gate.released()
            && at < *released
        {
            *released -= 1;
        }
        state.gave_up += 1;
        state.gave_up_by_type[gone.entity] += 1;
        state.departed_total += 1;
        // It goes on by `on_give_up` if that has room; otherwise it's lost.
        let to = self.spec.conveyors[conveyor]
            .on_give_up
            .filter(|&g| self.conveyors[g].can_enter(&self.spec.conveyors[g], self.now));
        self.observer
            .record(self.now, TraceEvent::GaveUp { part, conveyor, to });
        match to {
            Some(g) => {
                self.rerouting = true;
                let entered = self.try_enter(g, gone);
                self.rerouting = false;
                debug_assert!(entered, "checked for room");
            }
            None => {
                self.totals.lost += 1;
                self.give_back(&mut gone, None);
                self.lose_riders(gone.id);
            }
        }
        if at == 0 {
            self.schedule_reach_end(conveyor);
        }
        for i in 0..self.restockers[conveyor].len() {
            self.review(self.restockers[conveyor][i]);
        }
        self.after_departure(conveyor);
    }

    pub(super) fn schedule_reach_end(&mut self, conveyor: usize) {
        let c = &self.spec.conveyors[conveyor];
        let state = &mut self.conveyors[conveyor];
        state.generation += 1;
        state.head_arrived = None;
        let Some(head) = state.positions(c, self.now).next() else {
            return;
        };
        let at = after(self.now, c.length - head, c.speed);
        self.events.schedule(
            at,
            Event::ReachEnd {
                conveyor,
                generation: state.generation,
            },
        );
    }

    /// The head part reached the end: sinks take it at once; servers decide.
    pub(super) fn head_at_end(&mut self, conveyor: usize) {
        if matches!(self.conveyors[conveyor].gate, Gate::Live) && !self.head_may_go(conveyor) {
            self.check_clock_gate_later(conveyor);
        }
        match self.spec.conveyors[conveyor].to {
            // Held: a signal or the condition opening calls back.
            Node::Sink(_) if !self.head_may_go(conveyor) => {}
            Node::Sink(sink) => {
                let part = self.take_head(conveyor);
                self.exit(sink, part);
                self.after_departure(conveyor);
            }
            Node::Server(server) => self.request_pull(server),
            Node::Source(_) => unreachable!("validated: conveyors don't end at sources"),
        }
    }

    /// Removes the head part, which must be at the end.
    pub(super) fn take_head(&mut self, conveyor: usize) -> Part {
        self.mark_conveyor(conveyor);
        let c = &self.spec.conveyors[conveyor];
        debug_assert!(self.head_may_go(conveyor));
        // Everyone stopped behind the head starts moving again: record
        // real positions as the new free-movement baseline. Same arithmetic
        // as `positions`, done in place.
        let now = self.now;
        let state = &mut self.conveyors[conveyor];
        // Without a length, everyone is at the end already: nothing to move.
        if !no_length(c) {
            let positions: Vec<f64> = state.positions(c, now).collect();
            for (p, pos) in state.belt.iter_mut().zip(positions) {
                p.pos = pos;
                p.since = now;
            }
        }
        // A non-accumulating belt moves again.
        state.stopped_at = None;
        if let Some(released) = state.gate.released() {
            *released -= 1;
        }
        let mut head = state.belt.pop_front().expect("head exists");
        state.departed_total += 1;
        let time = (now - head.entered).as_secs_f64();
        // Traveling: the belt's length at its speed, or a vehicle's trip; the
        // rest of the time on it (stopped, queued) is waiting.
        let travel = match c.transport_by() {
            Some((_, distance)) => distance / self.spec.vehicles[head.fleet].speed,
            None if c.is_queue() => 0.0,
            None => (c.length / c.speed).min(time),
        };
        head.part.spent.travel += travel;
        // Time on a queue or a conveyor costs what it says, per part and
        // hour: a conveyor's split like its time, traveling and waiting.
        if let Some(rate) = self
            .spec
            .part_costs
            .as_ref()
            .and_then(|pc| pc.queues.get(conveyor))
        {
            let moving = if c.transport_by().is_some() {
                0.0
            } else {
                travel
            };
            head.part.spent.cost[TRAVEL] += rate * moving;
            head.part.spent.cost[WAITING] += rate * (time - moving);
            self.charged += rate * time;
        }
        // A part put back after being taken out of service: its second wait
        // apart, so the queue's wait stays the wait before service.
        if head.part.left.is_some() {
            state.requeued.add(time);
        } else {
            state.time.add(time);
            state.time_by_type[head.part.entity].add(time);
            // A transport counts its waits for pickup instead, as it loads them.
            if c.is_queue() {
                if let Some(times) = &mut state.times {
                    times.add(time);
                }
                if c.target_wait.is_some_and(|target| time <= target + 1e-9) {
                    state.within_target += 1;
                    state.within_target_by_type[head.part.entity] += 1;
                }
            }
        }
        self.schedule_reach_end(conveyor);
        // Restocking sources watching this queue check their stock.
        for i in 0..self.restockers[conveyor].len() {
            self.review(self.restockers[conveyor][i]);
        }
        // Out of the conveyor, into a server, or at a sink: its end.
        let next = place(c.to);
        self.passed(&mut head.part, Some(Place::Conveyor(conveyor)), None);
        match next {
            Place::Sink(_) => self.passed(&mut head.part, Some(next), None),
            _ => self.passed(&mut head.part, None, Some(next)),
        }
        head.part
    }

    /// A part left the conveyor: the object feeding it may now have room.
    pub(super) fn after_departure(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].upstream_waiting {
            self.wait_for_room(conveyor);
        }
    }

    /// The object feeding `conveyor` has a part that can't get on. Notify it
    /// now if there's room, or arrange to check again when there may be.
    pub(super) fn wait_for_room(&mut self, conveyor: usize) {
        let c = &self.spec.conveyors[conveyor];
        let state = &mut self.conveyors[conveyor];
        state.upstream_waiting = true;
        if state.can_enter(c, self.now) {
            self.notify_upstream(conveyor);
            return;
        }
        if state.occupancy() >= c.capacity as usize {
            return; // the next departure calls back
        }
        // Room depends on the last part moving one spacing from the entrance.
        let last = *state.belt.back().expect("not empty, or we could enter");
        let real = state.positions(c, self.now).last().expect("not empty");
        let free = last.pos + c.speed * (self.now - last.since).as_secs_f64();
        if real >= free - EPS {
            // Moving: check when it should be one spacing in. It may get
            // stopped before that; the check then waits for a departure.
            let at = after(self.now, c.spacing - real, c.speed);
            self.events.schedule(at, Event::EntryCheck { conveyor });
        }
        // Otherwise it's stopped behind a queue; the next departure calls back.
    }

    pub(super) fn entry_check(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].upstream_waiting {
            self.wait_for_room(conveyor);
        }
    }

    fn notify_upstream(&mut self, conveyor: usize) {
        self.conveyors[conveyor].upstream_waiting = false;
        match self.spec.conveyors[conveyor].from {
            Node::Source(source) => self.release_held(source),
            Node::Server(server) => self.release_blocked(server),
            Node::Sink(_) => unreachable!("validated: conveyors don't start at sinks"),
        }
    }
}

//! Servers: taking parts, batches and kits, processing, and letting parts go.

use std::collections::VecDeque;

use crate::SimTime;
use crate::events::Event;
use crate::spec::{InputRule, KitCount, MAX_CARRIED, Node, ServerKind};
use crate::trace::{Observer, PartId, TraceEvent};

use super::routing::pick_output;
use super::{OTHER_PROCESSING, Part, Sim, Slot, Spent, VALUE_ADDED, duration, group_of, time_for};

impl<'a, O: Observer> Sim<'a, O> {
    /// The server may be able to take a part. With one input it takes it
    /// now; with several, a `Pull` event decides after everything due now.
    pub(super) fn request_pull(&mut self, server: usize) {
        if self.spec.servers[server].inputs.len() == 1 {
            self.pull(server);
        } else if !self.servers[server].pull_pending {
            self.servers[server].pull_pending = true;
            self.events.schedule(self.now, Event::Pull { server });
        }
    }

    /// Takes waiting parts into free slots, choosing inputs by the server's rule.
    pub(super) fn pull(&mut self, server: usize) {
        self.mark_server(server);
        self.servers[server].pull_pending = false;
        if self.servers[server].stop_due() {
            return; // the stop comes first; repair pulls again
        }
        if self.spec.servers[server].kind != ServerKind::Single {
            return self.pull_collecting(server);
        }
        loop {
            let s = &self.servers[server];
            if !s.is_up() || s.free_slots() == 0 {
                return;
            }
            if !self.resources_available(server) {
                if self.any_input_waiting(server) && !self.servers[server].waiting_for_resources {
                    self.servers[server].waiting_for_resources = true;
                    self.resource_queue.push_back(server);
                }
                return;
            }
            let Some(conveyor) = self.choose_input(server, |_| true) else {
                return;
            };
            let part = self.take_head(conveyor);
            self.start_process(server, part, true);
            self.after_departure(conveyor);
        }
    }

    /// `assembles: group` (#321): the group to collect next, the complete
    /// one (every part its split made waiting in the inputs) that arrived
    /// first, its parts moved to the front of their queues. `None` if no
    /// group is complete.
    fn next_group(&mut self, server: usize) -> Option<(PartId, u32)> {
        let inputs = &self.spec.servers[server].inputs;
        // Group -> (size, parts waiting, arrival).
        let mut seen: std::collections::HashMap<PartId, (u32, u32, SimTime)> =
            std::collections::HashMap::new();
        for &c in inputs {
            for p in &self.conveyors[c].belt {
                let (key, size) = group_of(&p.part);
                seen.entry(key).or_insert((size, 0, p.part.created)).1 += 1;
            }
        }
        let (key, size) = seen
            .iter()
            .filter(|(_, (size, waiting, _))| waiting >= size)
            .min_by_key(|(key, (_, _, created))| (*created, **key))
            .map(|(key, (size, ..))| (*key, *size))?;
        for &c in inputs {
            let belt = &mut self.conveyors[c].belt;
            let mut front = 0;
            let mut new_head = false;
            for i in 0..belt.len() {
                if group_of(&belt[i].part).0 == key {
                    if i != front {
                        let part = belt.remove(i).expect("in range");
                        belt.insert(front, part);
                        new_head |= front == 0;
                    }
                    front += 1;
                }
            }
            if front > 0 {
                self.mark_conveyor(c);
            }
            if new_head {
                // A new front part: when it gets to the end.
                self.schedule_reach_end(c);
            }
        }
        Some((key, size))
    }

    /// A kit whose counts come from a formula works them out from its timed
    /// part, when that part is collected (#316).
    fn count_kit(&mut self, server: usize, part: &Part) {
        let ServerKind::Assembly {
            recipe,
            clock_of: Some(lead),
            ..
        } = &self.spec.servers[server].kind
        else {
            return;
        };
        if part.entity != *lead || recipe.iter().all(|(_, c)| c.fixed().is_some()) {
            return;
        }
        self.refresh_readings();
        let s = &mut self.servers[server];
        let counts = recipe
            .iter()
            .map(|(_, count)| match count {
                KitCount::Fixed(n) => *n,
                KitCount::Formula(e) => {
                    let v = e.eval(
                        &part.attributes,
                        part.entity,
                        self.now,
                        &self.variables,
                        &mut s.kit_rng,
                    );
                    if v.is_finite() && v > 0.0 {
                        v.round().min(u32::MAX as f64) as u32
                    } else {
                        0
                    }
                }
            })
            .collect();
        s.kit_counts = Some(counts);
    }

    /// Batch and assembly servers: collect parts into the batch or kit, and
    /// start it when it's complete.
    fn pull_collecting(&mut self, server: usize) {
        self.mark_server(server);
        let spec = &self.spec.servers[server];
        loop {
            if !self.servers[server].is_up() {
                return;
            }
            // A group kit: the first complete group waiting, brought to the
            // front of its queues.
            if let ServerKind::Assembly { by_group: true, .. } = spec.kind
                && self.servers[server].kit_group.is_none()
            {
                let Some(group) = self.next_group(server) else {
                    return;
                };
                self.servers[server].kit_group = Some(group);
            }
            // Collect what the batch or kit still needs.
            loop {
                // How many more of each part type it takes (batches take any).
                let staging = &self.servers[server].staging;
                let still: Vec<usize> = match &spec.kind {
                    ServerKind::Batch(n) => vec![*n as usize - staging.len()],
                    ServerKind::Assembly { recipe, .. } => {
                        let mut still = vec![0; self.spec.entities.len()];
                        let counts = self.servers[server].kit_counts.as_deref();
                        for (i, (e, count)) in recipe.iter().enumerate() {
                            // A count from a formula is none until the timed part is in.
                            let want = count.fixed().or(counts.map(|k| k[i])).unwrap_or(0);
                            still[*e] = (want as usize)
                                .saturating_sub(staging.iter().filter(|p| p.entity == *e).count());
                        }
                        still
                    }
                    ServerKind::Single => unreachable!("single servers don't collect"),
                };
                let batch = matches!(spec.kind, ServerKind::Batch(_));
                let kit_group = self.servers[server].kit_group;
                let staged = staging.len();
                let accepts = |part: &Part| {
                    if let Some((key, size)) = kit_group {
                        group_of(part).0 == key && staged < size as usize
                    } else if batch {
                        still[0] > 0
                    } else {
                        still[part.entity] > 0
                    }
                };
                let Some(conveyor) = self.choose_input(server, accepts) else {
                    break;
                };
                let part = self.take_head(conveyor);
                self.count_kit(server, &part);
                let s = &mut self.servers[server];
                s.staging.push(part);
                if s.staged_at.is_none() {
                    s.staged_at = Some(self.now);
                    if let Some(wait) = spec.batch_wait {
                        self.events.schedule(
                            self.now + wait.max_wait,
                            Event::BatchDue {
                                server,
                                since: self.now,
                            },
                        );
                    }
                }
                self.observer.record(
                    self.now,
                    TraceEvent::Collected {
                        part: part.id,
                        server,
                    },
                );
                self.after_departure(conveyor);
            }
            let s = &self.servers[server];
            let (complete, slots) = match &spec.kind {
                ServerKind::Batch(n) => {
                    // Full, or it has waited its longest with enough parts.
                    let enough = s.batch_due
                        && spec
                            .batch_wait
                            .is_some_and(|w| s.staging.len() >= w.min as usize);
                    (s.staging.len() == *n as usize || enough, s.staging.len())
                }
                ServerKind::Assembly { recipe, .. } => {
                    let total: u32 = match s.kit_group {
                        Some((_, size)) => size,
                        None => recipe
                            .iter()
                            .enumerate()
                            .map(|(i, (_, count))| {
                                count
                                    .fixed()
                                    .or(s.kit_counts.as_ref().map(|k| k[i]))
                                    .unwrap_or(0)
                            })
                            .sum(),
                    };
                    // Counts from a formula are known once the timed part is in.
                    let known = s.kit_counts.is_some()
                        || recipe.iter().all(|(_, count)| count.fixed().is_some());
                    (known && total > 0 && s.staging.len() == total as usize, 1)
                }
                ServerKind::Single => unreachable!(),
            };
            if !complete || s.free_slots() < slots {
                return;
            }
            if !self.resources_available(server) {
                if !self.servers[server].waiting_for_resources {
                    self.servers[server].waiting_for_resources = true;
                    self.resource_queue.push_back(server);
                }
                return;
            }
            let staged = std::mem::take(&mut self.servers[server].staging);
            self.servers[server].staged_at = None;
            self.servers[server].kit_group = None;
            self.servers[server].kit_counts = None;
            self.servers[server].batch_due = false;
            match &spec.kind {
                ServerKind::Batch(_) => self.start_batch(server, staged),
                ServerKind::Assembly {
                    makes, clock_of, ..
                } => {
                    for p in &staged {
                        self.observer
                            .record(self.now, TraceEvent::Consumed { part: p.id, server });
                    }
                    self.totals.consumed += staged.len() as u64;
                    // It keeps the clock and attributes of its earliest
                    // component, or its earliest of the type that keeps the
                    // clock (an order).
                    // (A group may lack that type: then the earliest of all.)
                    let keeper = staged
                        .iter()
                        .filter(|p| clock_of.is_none_or(|e| p.entity == e))
                        .min_by_key(|p| p.created)
                        .or_else(|| staged.iter().min_by_key(|p| p.created))
                        .expect("a kit has parts");
                    let part = Part {
                        id: self.next_part,
                        created: keeper.created,
                        entity: *makes,
                        attributes: keeper.attributes,
                        // It carries what its components carried.
                        carrying: staged.iter().fold([0; MAX_CARRIED], |mut sum, p| {
                            for (s, c) in sum.iter_mut().zip(p.carrying) {
                                *s += c;
                            }
                            sum
                        }),
                        // Its measures' clocks, like its attributes, are the keeper's,
                        // and so is the time it has spent; it costs what they all did.
                        starts: keeper.starts,
                        spent: Spent {
                            cost: staged.iter().fold([0.0; 4], |mut sum, p| {
                                for (s, c) in sum.iter_mut().zip(p.spent.cost) {
                                    *s += c;
                                }
                                sum
                            }),
                            ..keeper.spent
                        },
                        left: None,
                        group: None,
                    };
                    self.next_part += 1;
                    self.totals.assembled += 1;
                    // What its components carried, it carries (#223).
                    let riders: Vec<Part> = staged
                        .iter()
                        .flat_map(|p| self.riders.remove(&p.id).unwrap_or_default())
                        .collect();
                    if !riders.is_empty() {
                        self.riders.insert(part.id, riders);
                    }
                    self.observer.record(
                        self.now,
                        TraceEvent::Assembled {
                            part: part.id,
                            server,
                            entity: part.entity,
                        },
                    );
                    self.start_process(server, part, true);
                }
                ServerKind::Single => unreachable!(),
            }
        }
    }

    /// Starts a full batch: one process time and one set of units for all.
    fn start_batch(&mut self, server: usize, parts: Vec<Part>) {
        self.mark_server(server);
        for &(r, units) in &self.spec.servers[server].needs {
            self.dirty.resources.mark(r);
            self.resources[r].in_use += units;
            self.observer.record(
                self.now,
                TraceEvent::ResourceTaken {
                    resource: r,
                    units,
                    server,
                    part: parts[0].id,
                },
            );
        }
        let s = &mut self.servers[server];
        let entity = parts[0].entity;
        let first = s.idle_slot().expect("caller checked for free slots");
        let setup = self.setup(server, first, entity);
        self.refresh_readings();
        let s = &mut self.servers[server];
        // One time for the batch: a formula reads its first part.
        let total = setup
            + duration(time_for(
                self.spec.servers[server].process_time.get(entity),
                &parts[0],
                self.now,
                &self.variables,
                &mut s.rng,
                &mut s.not_times,
            ));
        // The batch waits for units that walk; the first slot holds them.
        let walk = self.walk_to(server, first);
        let total_with_walk = walk + total;
        for (i, mut part) in parts.into_iter().enumerate() {
            self.take_carried(server, &mut part);
            self.pick_up(server, part.id);
            let s = &mut self.servers[server];
            let slot = s.idle_slot().expect("caller checked for free slots");
            s.set_up_for[slot] = Some(entity);
            s.slots.set(
                slot,
                Slot::Busy {
                    part,
                    finish: self.now + total_with_walk,
                    total,
                    holds: i == 0,
                },
            );
            self.schedule_process_done(server, slot, self.now + total_with_walk);
            self.observer.record(
                self.now,
                TraceEvent::StartedProcess {
                    part: part.id,
                    server,
                    slot,
                },
            );
        }
        self.update_failure_clocks(server);
    }

    /// The setup a slot needs before a part of `entity` (zero if it's set
    /// up for it, or the server has no changeovers), counted; the slot is
    /// then set up for it.
    fn setup(&mut self, server: usize, slot: usize, entity: usize) -> SimTime {
        let s = &mut self.servers[server];
        let last = s.set_up_for[slot].replace(entity);
        let Some(changeover) = &self.spec.servers[server].changeover else {
            return SimTime::ZERO;
        };
        let Some(d) = last.and_then(|from| changeover.between(from, entity)) else {
            return SimTime::ZERO;
        };
        let setup = duration(s.changeover_rng.sample(d));
        s.changeovers += 1;
        s.setup_time += setup.as_secs_f64();
        setup
    }

    fn any_input_waiting(&self, server: usize) -> bool {
        let spec = self.spec;
        spec.servers[server]
            .inputs
            .iter()
            .any(|&c| self.head_may_go(c))
    }

    /// The input conveyor whose head the server takes next, if any is
    /// waiting and `accepts` it.
    fn choose_input(&mut self, server: usize, accepts: impl Fn(&Part) -> bool) -> Option<usize> {
        let spec = self.spec;
        let inputs = &spec.servers[server].inputs;
        let waiting = |c: usize| self.head_may_go(c) && accepts(&self.conveyors[c].belt[0].part);
        match spec.servers[server].input_rule {
            InputRule::Single | InputRule::Priority => inputs.iter().copied().find(|&c| waiting(c)),
            // `min_by_key` keeps the first of equal keys: ties go to the input listed first.
            InputRule::FirstCome => inputs
                .iter()
                .copied()
                .filter(|&c| waiting(c))
                .min_by_key(|&c| self.conveyors[c].head_arrived.unwrap_or(SimTime::MAX)),
            InputRule::Lowest(a) | InputRule::Highest(a) => {
                let lowest = matches!(spec.servers[server].input_rule, InputRule::Lowest(_));
                // Ties go to the part that reached the end first.
                let key = |c: usize| {
                    let value = self.conveyors[c].belt[0].part.attributes[a];
                    let arrived = self.conveyors[c].head_arrived.unwrap_or(SimTime::MAX);
                    (if lowest { value } else { -value }, arrived)
                };
                inputs
                    .iter()
                    .copied()
                    .filter(|&c| waiting(c))
                    .min_by(|&x, &y| {
                        let (kx, ky) = (key(x), key(y));
                        kx.0.total_cmp(&ky.0).then(kx.1.cmp(&ky.1))
                    })
            }
            InputRule::RoundRobin => {
                let n = inputs.len();
                let start = self.servers[server].next_input;
                let i = (0..n)
                    .map(|k| (start + k) % n)
                    .find(|&i| waiting(inputs[i]))?;
                self.servers[server].next_input = (i + 1) % n;
                Some(inputs[i])
            }
        }
    }

    fn start_process(&mut self, server: usize, mut part: Part, holds: bool) {
        self.mark_server(server);
        if holds {
            for &(r, units) in &self.spec.servers[server].needs {
                self.dirty.resources.mark(r);
                self.resources[r].in_use += units;
                self.observer.record(
                    self.now,
                    TraceEvent::ResourceTaken {
                        resource: r,
                        units,
                        server,
                        part: part.id,
                    },
                );
            }
        }
        self.take_carried(server, &mut part);
        let slot = self.servers[server]
            .idle_slot()
            .expect("caller checked for a free slot");
        // A part taken out of service earlier does what it had left.
        let total = match part.left.take() {
            Some(left) => left,
            None => {
                let setup = self.setup(server, slot, part.entity);
                self.refresh_readings();
                let s = &mut self.servers[server];
                setup
                    + duration(time_for(
                        self.spec.servers[server].process_time.get(part.entity),
                        &part,
                        self.now,
                        &self.variables,
                        &mut s.rng,
                        &mut s.not_times,
                    ))
            }
        };
        // Riders get on once the time is known, so a formula can count
        // them as they wait (`waiting.parts`).
        self.pick_up(server, part.id);
        // Units that walk come first; the part waits for them in its slot.
        let walk = if holds {
            self.walk_to(server, slot)
        } else {
            SimTime::ZERO
        };
        let s = &mut self.servers[server];
        s.slots.set(
            slot,
            Slot::Busy {
                part,
                finish: self.now + walk + total,
                total,
                holds,
            },
        );
        self.schedule_process_done(server, slot, self.now + walk + total);
        self.observer.record(
            self.now,
            TraceEvent::StartedProcess {
                part: part.id,
                server,
                slot,
            },
        );
        self.update_failure_clocks(server);
    }

    pub(super) fn schedule_process_done(&mut self, server: usize, slot: usize, at: SimTime) {
        let s = &mut self.servers[server];
        s.slot_generation[slot] += 1;
        let generation = s.slot_generation[slot];
        self.events.schedule(
            at,
            Event::ProcessDone {
                server,
                slot,
                generation,
            },
        );
    }

    pub(super) fn process_done(&mut self, server: usize, slot: usize) {
        self.mark_server(server);
        let spec = &self.spec.servers[server];
        let Slot::Busy {
            mut part,
            holds,
            total,
            ..
        } = self.servers[server].slots[slot]
        else {
            unreachable!("a current ProcessDone event belongs to a busy slot");
        };
        // A start (one part, a batch or a kit) brings failures counted in
        // parts one closer.
        if holds {
            for f in self.servers[server]
                .failures
                .iter_mut()
                .filter(|f| f.by_parts)
            {
                f.parts_left = f.parts_left.saturating_sub(1);
            }
        }
        // Setup and processing; time suspended by a failure is waiting.
        if spec.value_added {
            part.spent.value_added += total.as_secs_f64();
        } else {
            part.spent.other_processing += total.as_secs_f64();
        }
        // Its cost: the slot's, and the units the server holds (a batch's
        // shared by its parts).
        if let Some(pc) = &self.spec.part_costs {
            let per_start = match spec.kind {
                ServerKind::Batch(n) => f64::from(n),
                _ => 1.0,
            };
            let units: f64 = spec
                .needs
                .iter()
                .map(|&(r, n)| f64::from(n) * pc.resources[r])
                .sum();
            let cost = (pc.servers[server] + units / per_start) * total.as_secs_f64();
            part.spent.cost[if spec.value_added {
                VALUE_ADDED
            } else {
                OTHER_PROCESSING
            }] += cost;
            self.charged += cost;
        }
        if holds {
            self.return_needs(server, slot, part.id);
        }
        self.observer.record(
            self.now,
            TraceEvent::FinishedProcess {
                part: part.id,
                server,
            },
        );
        self.set_attributes(&mut part, Node::Server(server));
        let gives_back = &spec.gives_back;
        if !gives_back.is_empty() {
            self.give_back(&mut part, Some(gives_back));
        }
        if let Some(queue) = spec.drops_off {
            self.drop_off(part.id, queue);
        }
        // A split part becomes several, which leave one by one, keeping the
        // time the original arrived and its attributes.
        let part = match spec.splits_into.as_slice() {
            [] => part,
            into => {
                // How many of each type, in order (#321): one group.
                let counts: Vec<(usize, u32)> = into
                    .iter()
                    .map(|(entity, count)| (*entity, self.servers[server].split_rng.count(count)))
                    .collect();
                let n: u32 = counts.iter().map(|&(_, k)| k).sum();
                self.observer.record(
                    self.now,
                    TraceEvent::Consumed {
                        part: part.id,
                        server,
                    },
                );
                self.totals.consumed += 1;
                self.totals.split += u64::from(n);
                let group = (part.id, n);
                let mut children: VecDeque<Part> = counts
                    .iter()
                    .flat_map(|&(entity, k)| std::iter::repeat_n(entity, k as usize))
                    .map(|entity| {
                        let child = Part {
                            id: self.next_part,
                            created: part.created,
                            entity,
                            attributes: part.attributes,
                            carrying: [0; MAX_CARRIED],
                            starts: part.starts,
                            // Its times are the split part's; its cost, a share.
                            spent: Spent {
                                cost: part.spent.cost.map(|c| c / f64::from(n)),
                                ..part.spent
                            },
                            left: None,
                            group: Some(group),
                        };
                        self.next_part += 1;
                        self.observer.record(
                            self.now,
                            TraceEvent::Split {
                                part: child.id,
                                server,
                                entity,
                            },
                        );
                        child
                    })
                    .collect();
                let mut first = children
                    .pop_front()
                    .expect("validated: splits make at least one part");
                // The first part made carries what the split part carried,
                // parts picked up too (#223).
                first.carrying = part.carrying;
                if let Some(riders) = self.riders.remove(&part.id) {
                    self.riders.insert(first.id, riders);
                }
                self.servers[server].split_rest[slot] = children;
                first
            }
        };
        self.refresh_readings();
        let s = &mut self.servers[server];
        let target = pick_output(
            &spec.routing,
            &spec.outputs,
            &part,
            self.now,
            &self.variables,
            &mut s.routing_rng,
            &mut s.next_output,
        );
        s.slots.set(slot, Slot::Blocked { part, target });
        s.blocked_order.push_back(slot);
        self.station_done(server);
        self.update_failure_clocks(server);
        // Servers already waiting for the units it gave back get them before
        // it takes its next part (which would otherwise always win).
        if !self.spec.servers[server].needs.is_empty() {
            self.serve_resource_queue();
        }
        self.release_blocked(server);
    }

    /// Moves finished parts onto their outgoing conveyors where there's
    /// room, then takes new parts into the freed slots.
    pub(super) fn release_blocked(&mut self, server: usize) {
        self.mark_server(server);
        if !self.servers[server].is_up() {
            return;
        }
        // A paced line's stations only let parts go when the line moves.
        if let Some(line) = self.line_of[server]
            && !self.lines[line].moving
        {
            return;
        }
        let spec = &self.spec.servers[server];
        let outputs = &spec.outputs;
        // In finishing order; sending a part never touches this server's
        // blocked list, so walking it by index is safe (and allocation-free).
        // With one way out, every part waits for the same room.
        let one_way = outputs.len() == 1;
        let mut i = 0;
        while i < self.servers[server].blocked_order.len() {
            let slot = self.servers[server].blocked_order[i];
            let Slot::Blocked { part, target } = self.servers[server].slots[slot] else {
                unreachable!("blocked_order only holds blocked slots");
            };
            if self.try_send(part, target, outputs, &spec.routing) {
                let s = &mut self.servers[server];
                s.processed += 1;
                if let Some(next) = s.split_rest[slot].pop_front() {
                    self.refresh_readings();
                    let s = &mut self.servers[server];
                    // The next part of a split takes its place and tries at once.
                    let target = pick_output(
                        &spec.routing,
                        outputs,
                        &next,
                        self.now,
                        &self.variables,
                        &mut s.routing_rng,
                        &mut s.next_output,
                    );
                    s.slots.set(slot, Slot::Blocked { part: next, target });
                } else {
                    s.blocked_order.remove(i);
                    s.slots.set(slot, Slot::Idle);
                }
            } else if one_way && target.is_some() {
                break; // no room for this one, so none for the rest
            } else {
                i += 1;
            }
        }
        // Wait for each distinct target the remaining parts need, once.
        let mut i = 0;
        while i < self.servers[server].blocked_order.len() {
            let target_of = |sim: &Self, k: usize| match sim.servers[server].slots
                [sim.servers[server].blocked_order[k]]
            {
                Slot::Blocked { target, .. } => target,
                _ => unreachable!("blocked_order only holds blocked slots"),
            };
            let target = target_of(self, i);
            if (0..i).all(|k| target_of(self, k) != target) {
                self.wait_for(target, outputs);
            }
            if one_way && target.is_some() {
                break;
            }
            i += 1;
        }
        self.request_pull(server);
    }
}

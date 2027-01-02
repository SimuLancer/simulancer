//! What happens to a part along its way: its clocks and attributes, parts
//! that carry others, and the exit.

use crate::spec::{Node, Place, SetTarget};
use crate::trace::{Observer, PartId, TraceEvent};

use super::{Part, Sim};

impl<'a, O: Observer> Sim<'a, O> {
    /// A part moves out of `left` and into `entered`: the model's measures
    /// may start or stop its clocks, or count it.
    pub(super) fn passed(&mut self, part: &mut Part, left: Option<Place>, entered: Option<Place>) {
        if !self.measuring.active {
            return;
        }
        if let Some(place) = left {
            self.refresh_readings();
            self.measuring.left(
                place,
                self.now,
                part.entity,
                &part.attributes,
                &self.variables,
                &mut part.starts,
            );
        }
        if let Some(place) = entered {
            self.measuring.entered(place, self.now, &mut part.starts);
        }
    }

    /// Applies the `sets` of a source or server to a part, in order: each
    /// formula sees the values set before it.
    pub(super) fn set_attributes(&mut self, part: &mut Part, at: Node) {
        self.refresh_readings();
        let spec = self.spec;
        let (sets, signals, rng) = match at {
            Node::Source(i) => (
                &spec.sources[i].sets,
                &spec.sources[i].signals,
                &mut self.sources[i].sets_rng,
            ),
            Node::Server(i) => (
                &spec.servers[i].sets,
                &spec.servers[i].signals,
                &mut self.servers[i].sets_rng,
            ),
            // Sinks set only variables, which draw nothing from a stream of
            // their own: the hold stream stays unused.
            Node::Sink(i) => (
                &spec.sinks[i].sets,
                &spec.sinks[i].signals,
                &mut self.hold_rng,
            ),
        };
        let mut changed = false;
        for (target, formula) in sets {
            let value = formula.eval(
                &part.attributes,
                part.entity,
                self.now,
                &self.variables,
                rng,
            );
            match *target {
                SetTarget::Attribute(attribute) => {
                    part.attributes[attribute] = value;
                    self.observer.record(
                        self.now,
                        TraceEvent::Set {
                            part: part.id,
                            attribute,
                            value,
                        },
                    );
                }
                SetTarget::Variable(v) => {
                    self.variables[v] = value;
                    self.variable_averages[v].set(self.now, value);
                    self.variable_paths[v].set(self.now, value);
                    changed = true;
                }
            }
        }
        if changed {
            self.variables_changed();
        }
        for &signal in signals {
            self.signal(signal);
        }
    }

    /// A part starting its processing at `server` takes what waits in the
    /// server's pickup queue, up to its limit (#223).
    pub(super) fn pick_up(&mut self, server: usize, by: PartId) {
        let Some(pick) = self.spec.servers[server].picks_up else {
            return;
        };
        let mut carried = self.riders.get(&by).map_or(0, Vec::len);
        let mut took = false;
        while (carried as u64) < u64::from(pick.up_to)
            && !self.conveyors[pick.from].belt.is_empty()
            && self.head_may_go(pick.from)
        {
            let rider = self.take_head(pick.from);
            self.observer.record(
                self.now,
                TraceEvent::PickedUp {
                    part: rider.id,
                    by,
                    server,
                },
            );
            self.riders.entry(by).or_default().push(rider);
            carried += 1;
            took = true;
        }
        if took {
            self.after_departure(pick.from);
        }
    }

    /// Everything `by` carries leaves by `queue`, in the order picked up (#223).
    pub(super) fn drop_off(&mut self, by: PartId, queue: usize) {
        for rider in self.riders.remove(&by).unwrap_or_default() {
            self.observer.record(
                self.now,
                TraceEvent::DroppedOff {
                    part: rider.id,
                    by,
                    conveyor: Some(queue),
                },
            );
            let entered = self.try_enter(queue, rider);
            debug_assert!(entered, "validated: a drop-off queue has no capacity limit");
        }
    }

    /// The part carrying them left the model lost: so do they (#223).
    pub(super) fn lose_riders(&mut self, by: PartId) {
        for mut rider in self.riders.remove(&by).unwrap_or_default() {
            self.totals.lost += 1;
            self.observer.record(
                self.now,
                TraceEvent::DroppedOff {
                    part: rider.id,
                    by,
                    conveyor: None,
                },
            );
            self.give_back(&mut rider, None);
            self.lose_riders(rider.id);
        }
    }

    pub(super) fn exit(&mut self, sink: usize, mut part: Part) {
        // Validation rules this out; give back anything still carried anyway.
        self.give_back(&mut part, None);
        // Parts it still carries leave with it (#223).
        for rider in self.riders.remove(&part.id).unwrap_or_default() {
            self.exit(sink, rider);
        }
        self.sink_exited[sink] += 1;
        self.totals.exited += 1;
        let time = (self.now - part.created).as_secs_f64();
        self.sink_times[sink].add(time);
        let spent = &mut self.sink_spent[sink];
        spent[0].add(part.spent.value_added);
        spent[1].add(part.spent.other_processing);
        spent[2].add(part.spent.travel);
        for (k, cost) in part.spent.cost.iter().enumerate() {
            spent[3 + k].add(*cost);
        }
        let by_type = &mut self.sink_by_type[sink][part.entity];
        by_type.0 += 1;
        by_type.1.add(time);
        self.set_attributes(&mut part, Node::Sink(sink));
        self.observer.record(
            self.now,
            TraceEvent::Exited {
                part: part.id,
                sink,
            },
        );
    }
}

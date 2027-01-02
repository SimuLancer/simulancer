//! An urgent part taking the place of one in service.

use crate::SimTime;
use crate::spec::{Node, OnFailure, QueueOrder};
use crate::trace::{Observer, TraceEvent};

use super::{OTHER_PROCESSING, OnBelt, Part, Sim, Slot, VALUE_ADDED};

impl<'a, O: Observer> Sim<'a, O> {
    /// Whether `a` goes before `b` by a queue's order (strictly).
    fn ahead(order: &QueueOrder, a: &Part, b: &Part, now: SimTime, variables: &[f64]) -> bool {
        match order {
            QueueOrder::ByType(rank) => rank[a.entity] < rank[b.entity],
            QueueOrder::FirstIn | QueueOrder::LastIn => false,
            _ => {
                let key = |p: &Part| {
                    order
                        .key(&p.attributes, p.entity, now, variables)
                        .unwrap_or(0.0)
                };
                if order.lowest_first() {
                    key(a) < key(b)
                } else {
                    key(a) > key(b)
                }
            }
        }
    }

    /// The front part of a preempting queue: if its server has no free slot
    /// and is working on a part it goes before, that part (the last by the
    /// order, the latest started of equals) goes back in line, and the server
    /// takes the front part when it gets to the end.
    pub(super) fn preempt(&mut self, conveyor: usize) {
        let spec = self.spec;
        let c = &spec.conveyors[conveyor];
        let (Node::Server(server), Some(how)) = (c.to, c.preempts) else {
            return;
        };
        let front = self.conveyors[conveyor].belt[0].part;
        let s = &self.servers[server];
        if !s.is_up() || s.free_slots() > 0 {
            return;
        }
        let victim = s
            .slots
            .iter()
            .enumerate()
            .filter_map(|(k, slot)| match slot {
                Slot::Busy {
                    part,
                    finish,
                    total,
                    ..
                } => Some((k, *part, *finish - *total)),
                _ => None,
            })
            .filter(|(_, part, _)| Self::ahead(&c.order, &front, part, self.now, &self.variables))
            // The furthest back by the order; of equals, the latest started.
            .max_by(|a, b| {
                if Self::ahead(&c.order, &b.1, &a.1, self.now, &self.variables) {
                    std::cmp::Ordering::Greater
                } else if Self::ahead(&c.order, &a.1, &b.1, self.now, &self.variables) {
                    std::cmp::Ordering::Less
                } else {
                    a.2.cmp(&b.2)
                }
            });
        let Some((slot, mut part, started)) = victim else {
            return;
        };
        self.mark_server(server);
        let Slot::Busy {
            finish,
            total,
            holds,
            ..
        } = self.servers[server].slots[slot]
        else {
            unreachable!("picked a busy slot");
        };
        // What it did counts as processing; what's left (or all of it) it does later.
        let done = (self.now - started).max(SimTime::ZERO).min(total);
        if spec.servers[server].value_added {
            part.spent.value_added += done.as_secs_f64();
        } else {
            part.spent.other_processing += done.as_secs_f64();
        }
        if let Some(pc) = &spec.part_costs {
            let units: f64 = spec.servers[server]
                .needs
                .iter()
                .map(|&(r, n)| f64::from(n) * pc.resources[r])
                .sum();
            let cost = (pc.servers[server] + units) * done.as_secs_f64();
            part.spent.cost[if spec.servers[server].value_added {
                VALUE_ADDED
            } else {
                OTHER_PROCESSING
            }] += cost;
            self.charged += cost;
        }
        part.left = Some(match how {
            OnFailure::Resume => (finish - self.now).min(total),
            OnFailure::Restart => total,
            OnFailure::Scrap => unreachable!("validated: `on_preempt` doesn't scrap"),
        });
        if holds {
            self.return_needs(server, slot, part.id);
        }
        let st = &mut self.servers[server];
        st.slots.set(slot, Slot::Idle);
        st.slot_generation[slot] += 1; // cancel its ProcessDone
        st.preempted += 1;
        // Back in line, by the order (behind the part that took its place).
        self.mark_conveyor(conveyor);
        let (now, variables) = (self.now, &self.variables);
        let state = &mut self.conveyors[conveyor];
        let at = state
            .belt
            .iter()
            .position(|p| Self::ahead(&c.order, &part, &p.part, now, variables))
            .unwrap_or(state.belt.len());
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
        self.observer.record(
            self.now,
            TraceEvent::Preempted {
                part: part.id,
                server,
                conveyor,
            },
        );
        self.update_failure_clocks(server);
        if holds && !spec.servers[server].needs.is_empty() {
            self.serve_resource_queue();
        }
    }
}

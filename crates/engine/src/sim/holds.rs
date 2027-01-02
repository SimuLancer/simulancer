//! Held queues: signals and conditions, and the variables and readings of the
//! objects' state that conditions follow.

use crate::SimTime;
use crate::events::Event;
use crate::rng::Rng;
use crate::spec::{Expr, Hold, Place, Reading};
use crate::trace::Observer;

use super::{Gate, Sim};

/// Whether a held queue's condition can change without a variable
/// changing: it reads the clock, the part at the front, or the objects'
/// state.
pub(super) fn live_condition(e: &Expr) -> bool {
    e.any(&mut |x| {
        matches!(
            x,
            Expr::Now
                | Expr::Calendar { .. }
                | Expr::Attribute(_)
                | Expr::IsType(_)
                | Expr::Lookup { .. }
                | Expr::Reading(_)
        )
    })
}

impl<'a, O: Observer> Sim<'a, O> {
    /// A signal came: each queue held for it lets the parts waiting now go,
    /// up to its `releases`.
    pub(super) fn signal(&mut self, signal: usize) {
        for conveyor in 0..self.spec.conveyors.len() {
            let Some(Hold::Signal {
                signal: s,
                releases,
            }) = &self.spec.conveyors[conveyor].hold
            else {
                continue;
            };
            if *s != signal {
                continue;
            }
            let state = &mut self.conveyors[conveyor];
            let Gate::Signal { released } = &mut state.gate else {
                unreachable!("a signal hold has a signal gate");
            };
            let before = *released;
            let waiting = state.belt.len();
            *released = match releases {
                None => waiting,
                Some(n) => (before + *n as usize).min(waiting),
            };
            if before == 0 && *released > 0 {
                self.kick(conveyor);
            }
        }
    }

    /// Whether the head of `conveyor` is at its end and may go on.
    pub(super) fn head_may_go(&self, conveyor: usize) -> bool {
        let c = &self.spec.conveyors[conveyor];
        let state = &self.conveyors[conveyor];
        match state.gate {
            Gate::Live => state.head_reached_end(c, self.now) && self.live_gate_open(conveyor),
            _ => state.head_at_end(c, self.now),
        }
    }

    /// A live gate's condition, for the part at the front now.
    fn live_gate_open(&self, conveyor: usize) -> bool {
        let Some(Hold::Condition(condition)) = &self.spec.conveyors[conveyor].hold else {
            unreachable!("a live gate holds until a condition");
        };
        let part = &self.conveyors[conveyor].belt[0].part;
        // Validated: a held queue's condition draws nothing, so any stream will do.
        let mut no_draws = Rng::from_seed(0);
        let values = self.values_now();
        let value = condition.eval(
            &part.attributes,
            part.entity,
            self.now,
            &values,
            &mut no_draws,
        );
        value != 0.0
    }

    /// The variables, then what formulas read of the objects' state now.
    fn values_now(&self) -> std::borrow::Cow<'_, [f64]> {
        if self.spec.readings.is_empty() {
            return std::borrow::Cow::Borrowed(&self.variables);
        }
        let n = self.spec.variables.len();
        let mut values = self.variables.clone();
        for (i, r) in self.spec.readings.iter().enumerate() {
            values[n + i] = self.reading(*r);
        }
        std::borrow::Cow::Owned(values)
    }

    /// Brings what formulas read of the objects' state up to date, after
    /// the variables.
    pub(super) fn refresh_readings(&mut self) {
        let n = self.spec.variables.len();
        for (i, r) in self.spec.readings.iter().enumerate() {
            self.variables[n + i] = self.reading(*r);
        }
    }

    /// Something of an object's state, now.
    fn reading(&self, r: Reading) -> f64 {
        let count = |n: usize| n as f64;
        match r {
            Reading::Parts(Place::Server(s)) => self.servers[s].parts.current() as f64,
            Reading::Parts(Place::Conveyor(c)) => self.conveyors[c].parts.current() as f64,
            // Validated: formulas read the parts in servers and connections.
            Reading::Parts(Place::Source(_) | Place::Sink(_)) => 0.0,
            Reading::Busy(s) => {
                let slots = &self.servers[s].slots;
                count(slots.busy + slots.suspended)
            }
            Reading::Free(s) => {
                let server = &self.servers[s];
                if server.is_up() {
                    count(server.free_slots())
                } else {
                    0.0
                }
            }
            Reading::Capacity(s) => {
                let server = &self.servers[s];
                if server.off_shift {
                    0.0
                } else {
                    count(server.open)
                }
            }
            Reading::Down(s) => f64::from(u8::from(self.servers[s].down_for.is_some())),
            Reading::ResourceBusy(r) => f64::from(self.resources[r].in_use),
            Reading::ResourceFree(r) => {
                let resource = &self.resources[r];
                if resource.off_shift {
                    0.0
                } else {
                    f64::from(resource.capacity.saturating_sub(resource.in_use))
                }
            }
            Reading::ResourceCapacity(r) => {
                let resource = &self.resources[r];
                if resource.off_shift {
                    0.0
                } else {
                    f64::from(resource.capacity)
                }
            }
        }
    }

    /// A part waits at a live gate that reads the clock: look again at the
    /// next whole minute, since the clock may open it with nothing else
    /// happening.
    pub(super) fn check_clock_gate_later(&mut self, conveyor: usize) {
        if !matches!(self.conveyors[conveyor].gate, Gate::Live)
            || !self.clock_gates[conveyor]
            || self.conveyors[conveyor].clock_check_due
        {
            return;
        }
        const MINUTE: i64 = 60_000_000;
        let next = (self.now.as_micros() / MINUTE + 1) * MINUTE;
        self.conveyors[conveyor].clock_check_due = true;
        self.events
            .schedule(SimTime::from_micros(next), Event::HoldCheck { conveyor });
    }

    /// Variables changed: held queues check their conditions again.
    pub(super) fn variables_changed(&mut self) {
        for conveyor in 0..self.spec.conveyors.len() {
            if matches!(self.conveyors[conveyor].gate, Gate::Live) {
                self.kick(conveyor);
                continue;
            }
            let Some(Hold::Condition(condition)) = &self.spec.conveyors[conveyor].hold else {
                continue;
            };
            let open = condition.eval(&[], 0, self.now, &self.variables, &mut self.hold_rng) != 0.0;
            let Gate::Condition { open: was } = &mut self.conveyors[conveyor].gate else {
                unreachable!("a condition hold has a condition gate");
            };
            let opened = open && !*was;
            *was = open;
            if opened {
                self.kick(conveyor);
            }
        }
    }

    /// A held queue may let its head go now: if the head is already at the
    /// end, the next object gets it as if it had just arrived.
    pub(super) fn kick(&mut self, conveyor: usize) {
        if self.conveyors[conveyor].head_reached_end(&self.spec.conveyors[conveyor], self.now) {
            self.head_at_end(conveyor);
        }
    }
}

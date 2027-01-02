//! Which connection a part leaves on, and sending it there or waiting.

use crate::SimTime;
use crate::rng::Rng;
use crate::spec::{Node, Routing};
use crate::trace::Observer;

use super::{Part, Sim, Target};

/// Picks the conveyor a part ready to leave will take (see the module docs).
pub(super) fn pick_output(
    routing: &Routing,
    outputs: &[usize],
    part: &Part,
    now: SimTime,
    variables: &[f64],
    rng: &mut Rng,
    next: &mut usize,
) -> Target {
    match routing {
        Routing::Single => Some(outputs[0]),
        Routing::ByType(routes) => {
            Some(routes[part.entity].expect("validated: every type that gets here has a route"))
        }
        Routing::ByCondition(routes) => routes
            .iter()
            .find(|(when, _)| {
                when.as_ref().is_none_or(|w| {
                    w.eval(&part.attributes, part.entity, now, variables, rng) != 0.0
                })
            })
            .map(|&(_, c)| c),
        Routing::Probability(weights) => {
            let u = 1.0 - rng.open01(); // [0, 1)
            let mut cumulative = 0.0;
            for (&c, w) in outputs.iter().zip(weights) {
                cumulative += w;
                if u < cumulative {
                    return Some(c);
                }
            }
            outputs.last().copied() // rounding: weights sum to 1 within float error
        }
        Routing::RoundRobin => {
            let c = outputs[*next % outputs.len()];
            *next = (*next + 1) % outputs.len();
            Some(c)
        }
        Routing::FirstAvailable | Routing::ShortestQueue | Routing::Among { .. } => None,
    }
}

impl<'a, O: Observer> Sim<'a, O> {
    /// Puts a part on its target conveyor or, with no target, on the
    /// preferred output with room (see the module docs).
    pub(super) fn try_send(
        &mut self,
        part: Part,
        target: Target,
        outputs: &[usize],
        routing: &Routing,
    ) -> bool {
        match target {
            Some(conveyor) => self.try_enter(conveyor, part),
            None => {
                // The routes open to this part (all, but for `when` conditions)
                // that have room.
                let (routes, shortest, line) = match routing {
                    Routing::Among {
                        routes,
                        shortest,
                        line,
                    } => (Some(routes), *shortest, *line),
                    Routing::ShortestQueue => (None, true, false),
                    _ => (None, false, false),
                };
                if routes.is_some_and(|r| r.iter().any(|(w, _)| w.is_some())) {
                    self.refresh_readings();
                }
                let now = self.now;
                // Validated: these conditions draw nothing (they're checked again on each try).
                let mut no_draws = Rng::from_seed(0);
                let open: Vec<usize> = match routes {
                    Some(routes) => routes
                        .iter()
                        .filter(|(when, _)| {
                            when.as_ref().is_none_or(|w| {
                                w.eval(
                                    &part.attributes,
                                    part.entity,
                                    now,
                                    &self.variables,
                                    &mut no_draws,
                                ) != 0.0
                            })
                        })
                        .map(|&(_, c)| c)
                        .collect(),
                    None => outputs.to_vec(),
                }
                .into_iter()
                .filter(|&c| self.conveyors[c].can_enter(&self.spec.conveyors[c], now))
                .collect();
                // Skip a route to a server that's closed (off shift, or no
                // capacity at this time of day) or down, while another leads
                // to one that works; if none does, any route will do, and
                // the part waits there.
                let works = |c: usize| match self.spec.conveyors[c].to {
                    Node::Server(s) => self.servers[s].is_up() && self.servers[s].open > 0,
                    _ => true,
                };
                let working: Vec<usize> = open.iter().copied().filter(|&c| works(c)).collect();
                let candidates = if working.is_empty() { open } else { working };
                let count = |c: usize| {
                    let behind = match (line, self.spec.conveyors[c].to) {
                        (true, Node::Server(s)) => self.servers[s].parts.current() as usize,
                        _ => 0,
                    };
                    self.conveyors[c].belt.len() + behind
                };
                // `min_by_key` keeps the first of equal keys: ties go to the route listed first.
                let chosen = if shortest {
                    candidates.iter().copied().min_by_key(|&c| count(c))
                } else {
                    candidates.first().copied()
                };
                chosen.is_some_and(|c| self.try_enter(c, part))
            }
        }
    }

    pub(super) fn wait_for(&mut self, target: Target, outputs: &[usize]) {
        match target {
            Some(conveyor) => self.wait_for_room(conveyor),
            None => {
                for &c in outputs {
                    self.wait_for_room(c);
                }
            }
        }
    }
}

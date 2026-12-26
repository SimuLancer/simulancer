//! Conveyors and transports, and what every connection has: its two ends.

use std::collections::HashMap;

use serde_saphyr::Spanned;
use simulancer_engine::spec::{ConnectionKind, Conveyor, Node, QueueOrder};

use crate::raw;
use crate::units::Dimension;

use super::{Builder, End, Kind, Links, Object, Scope};

impl Builder<'_> {
    /// Where a connection starts and ends, noted in `links` for the objects
    /// there. `i` is its index in `Spec::conveyors`.
    pub(super) fn ends(
        &mut self,
        scope: &Scope,
        links: &mut Links,
        (what, i): (&str, usize),
        name: &Spanned<String>,
        (from, to): (&Spanned<String>, &Spanned<String>),
    ) -> (Option<Node>, Option<Node>) {
        let from = self.endpoint(&scope.objects, what, name, from, End::From);
        let to = self.endpoint(&scope.objects, what, name, to, End::To);
        links.ok &= from.is_some() && to.is_some();
        match from {
            Some(Node::Source(s)) => links.source_outputs[s].push(i),
            Some(Node::Server(s)) => links.server_outputs[s].push(i),
            _ => {}
        }
        match to {
            Some(Node::Server(s)) => links.server_inputs[s].push(i),
            Some(Node::Sink(s)) => links.sink_inputs[s].push(i),
            _ => {}
        }
        (from, to)
    }

    /// The model's conveyors, first in `Spec::conveyors`.
    pub(super) fn conveyors(&mut self, scope: &Scope, links: &mut Links) -> Vec<Conveyor> {
        let mut conveyors = Vec::new();
        for (i, (name, c)) in scope.raw.conveyors.0.iter().enumerate() {
            let (from, to) = self.ends(scope, links, ("conveyor", i), name, (&c.from, &c.to));
            let (length, speed, spacing) = self.belt(name, c);
            let capacity = match (length, spacing) {
                (Some(_), Some(0.0)) => Some(u32::MAX),
                (Some(length), Some(spacing)) => {
                    // Tolerance so that e.g. 0.3 m / 0.1 m counts as 3, not 2.
                    let fit = (length / spacing + 1e-9).floor();
                    if fit < 1.0 {
                        self.error(
                            c.spacing.as_ref().expect("a belt"),
                            format!(
                                "conveyor `{}` is shorter than one spacing, so it can't hold any parts",
                                name.value
                            ),
                        );
                        None
                    } else {
                        Some(fit.min(u32::MAX as f64) as u32)
                    }
                }
                _ => None,
            };
            if let (
                Some(from),
                Some(to),
                Some(length),
                Some(speed),
                Some(spacing),
                Some(capacity),
            ) = (from, to, length, speed, spacing, capacity)
            {
                conveyors.push(Conveyor {
                    name: name.value.clone(),
                    kind: ConnectionKind::Conveyor,
                    from,
                    to,
                    length,
                    speed,
                    spacing,
                    accumulating: matches!(c.kind, raw::ConveyorKind::Accumulating),
                    capacity,
                    target_wait: None,
                    starts_with: None,
                    order: QueueOrder::FirstIn,
                    patience: None,
                    on_give_up: None,
                    hold: None,
                    preempts: None,
                });
            }
        }
        conveyors
    }

    /// A conveyor's length, speed and spacing: a belt, or a path with only a
    /// travel time: one meter at a meter per travel time, no spacing, no limit.
    fn belt(
        &mut self,
        name: &Spanned<String>,
        c: &raw::RawConveyor,
    ) -> (Option<f64>, Option<f64>, Option<f64>) {
        let belt = [
            ("length", &c.length),
            ("speed", &c.speed),
            ("spacing", &c.spacing),
        ];
        match &c.travel_time {
            Some(t) => {
                if let Some((key, at)) = belt.iter().find_map(|(k, v)| v.as_ref().map(|v| (k, v))) {
                    self.error(
                        at,
                        format!(
                            "conveyor `{}` has a `travel_time`, so it has no `{key}`: parts take that time, with no limit on how many are on it",
                            name.value
                        ),
                    );
                }
                if matches!(c.kind, raw::ConveyorKind::NonAccumulating) {
                    self.error(
                        name,
                        format!(
                            "conveyor `{}` has a `travel_time`, so it can't be `non_accumulating`: parts on it never stop one another",
                            name.value
                        ),
                    );
                }
                let time = self.positive_quantity(t, Dimension::Time, "travel_time");
                (time.map(|_| 1.0), time.map(|t| 1.0 / t), Some(0.0))
            }
            None => {
                let missing: Vec<&str> = belt
                    .iter()
                    .filter(|(_, v)| v.is_none())
                    .map(|(k, _)| *k)
                    .collect();
                if !missing.is_empty() {
                    self.error(
                        name,
                        format!(
                            "conveyor `{}` needs `length`, `speed` and `spacing` (missing: {}), or only a `travel_time`",
                            name.value,
                            missing.iter().map(|k| format!("`{k}`")).collect::<Vec<_>>().join(", ")
                        ),
                    );
                    (None, None, None)
                } else {
                    (
                        self.positive_quantity(
                            c.length.as_ref().expect("checked"),
                            Dimension::Length,
                            "length",
                        ),
                        self.positive_quantity(
                            c.speed.as_ref().expect("checked"),
                            Dimension::Speed,
                            "speed",
                        ),
                        self.positive_quantity(
                            c.spacing.as_ref().expect("checked"),
                            Dimension::Length,
                            "spacing",
                        ),
                    )
                }
            }
        }
    }

    /// The model's transports, after the queues in `Spec::conveyors`.
    pub(super) fn transports(&mut self, scope: &Scope, links: &mut Links) -> Vec<Conveyor> {
        let raw = scope.raw;
        let mut transports = Vec::new();
        for (k, (name, t)) in raw.transports.0.iter().enumerate() {
            let i = raw.conveyors.0.len() + raw.queues.0.len() + k;
            let (from, to) = self.ends(scope, links, ("transport", i), name, (&t.from, &t.to));
            let fleets = self.fleets(&t.by, raw);
            let distance = self.positive_quantity(&t.distance, Dimension::Length, "distance");
            let target_wait = match &t.target_wait {
                None => Some(None),
                // Zero counts the parts that didn't wait at all.
                Some(w) => self
                    .zero_or_more_quantity(w, Dimension::Time, "target_wait")
                    .map(Some),
            };
            let capacity = match &t.capacity {
                Some(c) if c.value.n == 0 => {
                    self.error(c, format!("transport `{}` needs room for at least one part; leave `capacity` out for no limit", name.value));
                    None
                }
                Some(c) => Some(Some(c.value.n)),
                None => Some(None),
            };
            if let (
                Some(from),
                Some(to),
                Some(fleets),
                Some(distance),
                Some(capacity),
                Some(target_wait),
            ) = (from, to, fleets, distance, capacity, target_wait)
            {
                transports.push(Conveyor {
                    target_wait,
                    ..Conveyor::transport(name.value.clone(), from, to, capacity, fleets, distance)
                });
            }
        }
        transports
    }

    fn endpoint(
        &mut self,
        objects: &HashMap<&str, Object>,
        what: &str,
        conveyor: &Spanned<String>,
        target: &Spanned<String>,
        end: End,
    ) -> Option<Node> {
        let (word, verb) = match end {
            End::From => ("from", "starts at"),
            End::To => ("to", "goes to"),
        };
        let Some(object) = objects.get(target.value.as_str()) else {
            let names: Vec<&str> = objects.keys().copied().collect();
            let hint = crate::messages::did_you_mean(&target.value, &names)
                .map(|n| format!(": did you mean `{n}`?"))
                .unwrap_or_default();
            self.error(
                target,
                format!(
                    "{what} `{}` {verb} `{}`, which doesn't exist{hint}",
                    conveyor.value, target.value
                ),
            );
            return None;
        };
        let node = match (object.kind, end) {
            (Kind::Source, End::From) => Node::Source(object.index),
            (Kind::Server, _) => Node::Server(object.index),
            (Kind::Sink, End::To) => Node::Sink(object.index),
            (kind, _) => {
                let reason = match kind {
                    Kind::Source => "nothing can go into a source",
                    Kind::Sink => "nothing comes out of a sink",
                    Kind::Resource => "it's a resource, which servers use, not a place parts go",
                    Kind::Fleet => "it's vehicles, which carry parts along transports",
                    _ => "conveyors and queues connect objects, not other conveyors or queues",
                };
                self.error(
                    target,
                    format!(
                        "{what} `{}` can't have `{word}: {}`: {reason}",
                        conveyor.value, target.value
                    ),
                );
                return None;
            }
        };
        Some(node)
    }
}

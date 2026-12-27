//! Queues: their order, patience, holds and preemption.

use std::collections::HashMap;

use serde_saphyr::Spanned;
use simulancer_engine::spec::{Conveyor, Expr, Hold, Match, OnFailure, QueueOrder};

use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel};
use crate::units::Dimension;

use super::times::draws;
use super::{Builder, Links, Scope};

impl Builder<'_> {
    /// The model's queues, after the conveyors in `Spec::conveyors`, and
    /// those matched with others (`hold: { match: [...] }`).
    pub(super) fn queues(
        &mut self,
        scope: &Scope,
        links: &mut Links,
    ) -> (Vec<Conveyor>, Vec<Match>) {
        let raw = scope.raw;
        let (matches, matched) = self.match_groups(raw, &scope.names);
        let mut queues = Vec::new();
        for (j, (name, q)) in raw.queues.0.iter().enumerate() {
            let i = raw.conveyors.0.len() + j;
            let (from, to) = self.ends(scope, links, ("queue", i), name, (&q.from, &q.to));
            let capacity = match &q.capacity {
                Some(c) if c.value.n == 0 => {
                    self.error(
                        c,
                        format!(
                            "queue `{}` needs room for at least one part; leave `capacity` out for no limit",
                            name.value
                        ),
                    );
                    None
                }
                Some(c) => Some(Some(c.value.n)),
                None => Some(None),
            };
            let target_wait = match &q.target_wait {
                None => Some(None),
                // Zero counts the parts that didn't wait at all.
                Some(t) => self
                    .zero_or_more_quantity(t, Dimension::Time, "target_wait")
                    .map(Some),
            };
            let order = match &q.order {
                None => Some(QueueOrder::FirstIn),
                Some(order) => self.queue_order(order, &scope.names),
            };
            let patience = match &q.patience {
                None => Some(None),
                Some(p) => self
                    .per_type_timing(
                        p,
                        &scope.types,
                        &format!("queue `{}` has a patience for", name.value),
                        &scope.names,
                    )
                    .map(Some),
            };
            let on_give_up = self.on_give_up(scope, name, q);
            let hold = match (&q.hold, matched.get(name.value.as_str())) {
                (_, Some(&m)) => Some(Some(Hold::Match(m))),
                (None, None) => Some(None),
                // A match with errors: they were reported with the match.
                (Some(h), None) if h.value.matches.is_some() => None,
                (Some(h), None) => self
                    .hold(name, h, &scope.signals, &scope.names)
                    .map(|hold| {
                        if let Hold::Signal { signal, .. } = hold {
                            links.awaited[signal] = true;
                        }
                        Some(hold)
                    }),
            };
            let preempts = self.preempts(raw, name, q, order.as_ref());
            if let (
                Some(from),
                Some(to),
                Some(capacity),
                Some(target_wait),
                Some(order),
                Some(patience),
                Some(on_give_up),
                Some(hold),
                Some(preempts),
            ) = (
                from,
                to,
                capacity,
                target_wait,
                order,
                patience,
                on_give_up,
                hold,
                preempts,
            ) {
                queues.push(Conveyor {
                    order,
                    patience,
                    on_give_up,
                    hold,
                    preempts,
                    ..Conveyor::queue(name.value.clone(), from, to, capacity, target_wait)
                });
            }
        }
        (queues, matches)
    }

    /// Where a part that gives up goes: another connection from the same object.
    fn on_give_up(
        &mut self,
        scope: &Scope,
        name: &Spanned<String>,
        q: &raw::RawQueue,
    ) -> Option<Option<usize>> {
        let raw = scope.raw;
        let Some(g) = &q.on_give_up else {
            return Some(None);
        };
        if q.patience.is_none() {
            self.error(
                g,
                format!(
                    "`on_give_up` goes with `patience`: queue `{}` has none, so no part gives up",
                    name.value
                ),
            );
            return None;
        }
        let from_of = |n: &str| {
            raw.conveyors
                .0
                .iter()
                .find(|(c, _)| c.value == n)
                .map(|(_, c)| c.from.value.as_str())
                .or_else(|| {
                    raw.queues
                        .0
                        .iter()
                        .find(|(c, _)| c.value == n)
                        .map(|(_, c)| c.from.value.as_str())
                })
                .or_else(|| {
                    raw.transports
                        .0
                        .iter()
                        .find(|(c, _)| c.value == n)
                        .map(|(_, c)| c.from.value.as_str())
                })
        };
        let siblings: Vec<String> = scope
            .connections
            .iter()
            .filter(|&&n| n != name.value && from_of(n) == Some(q.from.value.as_str()))
            .map(|n| format!("`{n}`"))
            .collect();
        match scope.connections.iter().position(|&n| n == g.value) {
            Some(_) if g.value == name.value => {
                self.error(
                    g,
                    "`on_give_up` names another connection: a part that gives up leaves this one"
                        .to_string(),
                );
                None
            }
            Some(i) if from_of(&g.value) == Some(q.from.value.as_str()) => Some(Some(i)),
            _ => {
                self.error(
                    g,
                    format!(
                        "`on_give_up` names another connection from `{}`, where the part goes back to choose: {}",
                        q.from.value,
                        if siblings.is_empty() { "it has none".to_string() } else { siblings.join(", ") }
                    ),
                );
                None
            }
        }
    }

    /// Preemption: by an order that ranks parts, into a server taking one part
    /// at a time. `order` is the queue's, if it's right.
    fn preempts(
        &mut self,
        raw: &RawModel,
        name: &Spanned<String>,
        q: &raw::RawQueue,
        order: Option<&QueueOrder>,
    ) -> Option<Option<OnFailure>> {
        if !q.preempts.as_ref().is_some_and(|p| p.value) {
            if let Some(o) = &q.on_preempt {
                self.error(
                    o,
                    format!(
                        "queue `{}` has `on_preempt` but doesn't preempt (`preempts: true`)",
                        name.value
                    ),
                );
            }
            return Some(None);
        }
        let ranks = matches!(
            order,
            Some(
                QueueOrder::Lowest(_)
                    | QueueOrder::Highest(_)
                    | QueueOrder::LowestOf(_)
                    | QueueOrder::HighestOf(_)
                    | QueueOrder::ByType(_)
            )
        );
        let server = raw
            .servers
            .0
            .iter()
            .find(|(n, _)| n.value == q.to.value)
            .map(|(_, s)| s);
        let in_line = raw
            .lines
            .0
            .iter()
            .any(|(_, l)| l.stations.value.contains(&q.to.value));
        let problem = if !ranks && order.is_some() {
            Some("ranks parts: give it an `order` by an attribute or by type")
        } else if server.is_none() {
            Some("takes a server from a part: it has to feed a server")
        } else if server.is_some_and(|s| s.batch.is_some() || s.assembles.is_some()) || in_line {
            Some(
                "takes a slot from a part, and its server collects batches or kits or moves with a line",
            )
        } else {
            None
        };
        match problem {
            Some(p) => {
                self.error(
                    q.preempts.as_ref().expect("it preempts"),
                    format!("queue `{}` preempts by its order, which {p}", name.value),
                );
                None
            }
            None => match q.on_preempt.as_ref() {
                Some(o) if matches!(o.value, raw::OnFailure::Scrap) => {
                    self.error(
                        o,
                        "`on_preempt` is `resume` or `restart`: a part taken out for a more urgent one goes back in line".to_string(),
                    );
                    None
                }
                o => Some(Some(match o.map(|o| o.value) {
                    Some(raw::OnFailure::Restart) => OnFailure::Restart,
                    _ => OnFailure::Resume,
                })),
            },
        }
    }

    /// A queue's `order`.
    fn queue_order(
        &mut self,
        order: &Spanned<raw::RawQueueOrder>,
        names: &Names,
    ) -> Option<QueueOrder> {
        let at = |value: &String| Spanned {
            value: value.clone(),
            referenced: order.referenced,
            defined: order.defined,
        };
        match &order.value {
            raw::RawQueueOrder::FirstIn => Some(QueueOrder::FirstIn),
            raw::RawQueueOrder::LastIn => Some(QueueOrder::LastIn),
            // An attribute, or a formula of attributes and variables (Arena's Search).
            raw::RawQueueOrder::Lowest(a) | raw::RawQueueOrder::Highest(a) => {
                let lowest = matches!(order.value, raw::RawQueueOrder::Lowest(_));
                // A lone name is an attribute (misspelled, if it isn't one).
                let lone =
                    !a.is_empty() && a.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if lone || names.attributes.iter().any(|(n, _)| *n == a.as_str()) {
                    let i = self.attribute(&at(a), names)?;
                    return Some(if lowest {
                        QueueOrder::Lowest(i)
                    } else {
                        QueueOrder::Highest(i)
                    });
                }
                match formula::parse(a, names) {
                    Ok((expr, _)) if draws(&expr) => {
                        self.error(order, format!("the order `{a}` can't draw at random: each part's place in line is worked out once, as it joins"));
                        None
                    }
                    Ok((expr, _)) if expr.any(&mut |x| matches!(x, Expr::Reading(_))) => {
                        self.error(order, format!("the order `{a}` can't read the objects' state (`.parts`, `.busy`...): parts are put in order by values that stay the same while they wait"));
                        None
                    }
                    Ok((expr, _)) => Some(if lowest {
                        QueueOrder::LowestOf(expr)
                    } else {
                        QueueOrder::HighestOf(expr)
                    }),
                    Err(wrong) => {
                        let wrong = wrong.explained(|message| {
                            format!("the order `{a}` is an attribute or a formula: {message}")
                        });
                        self.wrong_formula(order, wrong);
                        None
                    }
                }
            }
            raw::RawQueueOrder::ByType(types) => {
                // Types not listed come after those listed.
                let mut rank = vec![types.len(); names.entities.len()];
                let mut ok = true;
                for (i, t) in types.iter().enumerate() {
                    match names.entities.iter().position(|e| e == t) {
                        Some(e) if rank[e] < types.len() => {
                            self.error(order, format!("`{t}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => rank[e] = i,
                        None => {
                            self.error(
                                order,
                                format!(
                                    "`{t}` isn't a part type (part types: {})",
                                    names.entities.join(", ")
                                ),
                            );
                            ok = false;
                        }
                    }
                }
                ok.then_some(QueueOrder::ByType(rank))
            }
        }
    }

    /// The queues held to go on together (`hold: { match: [...], by }`):
    /// the matches, and the match each matched queue belongs to.
    fn match_groups(
        &mut self,
        raw: &RawModel,
        names: &Names,
    ) -> (Vec<Match>, HashMap<String, usize>) {
        let mut matches = Vec::new();
        let mut matched: HashMap<String, usize> = HashMap::new();
        let queue_index = |n: &str| raw.queues.0.iter().position(|(q, _)| q.value == n);
        for (name, q) in &raw.queues.0 {
            let Some(hold) = &q.hold else { continue };
            let h = &hold.value;
            let Some(others) = &h.matches else {
                if let Some(by) = &h.by {
                    self.error(
                        by,
                        format!("queue `{}`: `by` goes with `match`", name.value),
                    );
                }
                continue;
            };
            if h.signal.is_some() || h.until.is_some() || h.releases.is_some() {
                self.error(hold, format!("queue `{}` holds until matched, or until a signal or a condition: give one of them", name.value));
                continue;
            }
            let mut queues = vec![name.value.clone()];
            let mut ok = true;
            for other in &others.value {
                let problem = if queues.contains(other) {
                    Some(format!("`{other}` is listed twice, or is the queue itself"))
                } else if queue_index(other).is_none() {
                    Some(format!(
                        "`{other}` isn't a queue: a match holds queues, whose parts wait"
                    ))
                } else if raw
                    .queues
                    .0
                    .iter()
                    .any(|(n, q)| n.value == *other && q.hold.is_some())
                {
                    Some(format!(
                        "queue `{other}` has a hold of its own: list it in one queue's `match`, and leave its own `hold` out"
                    ))
                } else {
                    None
                };
                if let Some(p) = problem {
                    self.error(others, format!("queue `{}`'s match: {p}", name.value));
                    ok = false;
                }
                queues.push(other.clone());
            }
            if others.value.is_empty() {
                self.error(others, format!("queue `{}`'s match needs another queue to match with: `match: [other_queue]`", name.value));
                ok = false;
            }
            if let Some(q) = queues.iter().find(|q| matched.contains_key(q.as_str())) {
                self.error(others, format!("queue `{q}` is already in another match"));
                ok = false;
            }
            let by = match &h.by {
                None => Some(None),
                Some(b) => match self.attribute(b, names) {
                    // Two parts almost never get somewhere at the same microsecond.
                    Some(a) if names.attributes[a].1 == FormulaKind::Time => {
                        self.error(
                            b,
                            format!(
                                "queue `{}` can't match by `{}`: it holds a time, and two parts almost never have the same time to the microsecond, so none would ever go on. Match by a number they share, like an order number",
                                name.value, b.value
                            ),
                        );
                        None
                    }
                    a => a.map(Some),
                },
            };
            let (true, Some(by)) = (ok, by) else { continue };
            let m = matches.len();
            for q in &queues {
                matched.insert(q.clone(), m);
            }
            matches.push(Match {
                queues: queues
                    .iter()
                    .map(|q| raw.conveyors.0.len() + queue_index(q).expect("checked"))
                    .collect(),
                by,
            });
        }
        (matches, matched)
    }

    /// A queue's `hold`: until a signal, or until a condition (on the
    /// variables, the clock and the part at the front).
    fn hold(
        &mut self,
        name: &Spanned<String>,
        raw: &Spanned<raw::RawHold>,
        signals: &[String],
        names: &Names,
    ) -> Option<Hold> {
        let h = &raw.value;
        match (&h.signal, &h.until) {
            (Some(signal), None) => {
                let Some(index) = signals.iter().position(|s| *s == signal.value) else {
                    self.error(
                        signal,
                        format!(
                            "no object sends the signal `{}` that queue `{}` holds for: add `signals: {}` to the server, source or sink whose parts should let them go",
                            signal.value, name.value, signal.value
                        ),
                    );
                    return None;
                };
                let releases = match &h.releases {
                    None => None,
                    Some(r) => match &r.value {
                        raw::RawReleases::Count(n) if *n >= 1 => Some(*n),
                        raw::RawReleases::Word(w) if w == "all" => None,
                        _ => {
                            self.error(
                                r,
                                "`releases` is how many parts each signal lets go: a whole number of at least 1, or `all`".into(),
                            );
                            return None;
                        }
                    },
                };
                Some(Hold::Signal {
                    signal: index,
                    releases,
                })
            }
            (None, Some(until)) => {
                if let Some(r) = &h.releases {
                    self.error(r, "`releases` goes with `signal`, not with `until`".into());
                    return None;
                }
                match formula::parse(&until.value, names) {
                    Ok((expr, formula::Kind::Truth)) if !draws(&expr) => {
                        Some(Hold::Condition(expr))
                    }
                    Ok((_, formula::Kind::Truth)) => {
                        self.error(
                            until,
                            format!(
                                "queue `{}` holds until a condition, which can't draw at random: it's checked again and again",
                                name.value
                            ),
                        );
                        None
                    }
                    Ok((_, kind)) => {
                        self.error(
                            until,
                            format!(
                                "queue `{}` holds until a condition, like `free > 0`, not {}",
                                name.value,
                                kind.describe()
                            ),
                        );
                        None
                    }

                    Err(wrong) => {
                        self.wrong_formula(until, wrong);
                        None
                    }
                }
            }
            _ => {
                self.error(
                    raw,
                    format!(
                        "queue `{}` holds until a signal (`hold: {{ signal: ready }}`) or a condition (`hold: {{ until: \"free > 0\" }}`): give one of them",
                        name.value
                    ),
                );
                None
            }
        }
    }
}

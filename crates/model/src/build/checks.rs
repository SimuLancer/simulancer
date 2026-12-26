//! Checks that need the whole model: what reaches what, stock, carried
//! resources, rates of arrivals.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{
    Arrivals, ConnectionKind, MAX_CARRIED, Node, PerType, Routing, ServerKind, Spec,
};

use crate::diagnostic::{Diagnostic, Position};
use crate::raw::{self, RawModel};

/// Rates of arrivals the clock can follow (#376): each day's `day_factor` is
/// a number, and arrivals aren't closer together than the clock's step.
pub(super) fn check_rates(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    /// Per second: one per microsecond.
    const FASTEST: f64 = 1e6;
    let mut diagnostics = Vec::new();
    for (source, (name, r)) in spec.sources.iter().zip(&raw.sources.0) {
        let (Arrivals::Profile { periods, .. }, Some(rates)) =
            (&source.arrivals, &r.arrivals_per_hour)
        else {
            continue;
        };
        let name = &name.value;
        let mut error = |at: &serde_saphyr::Location, message: String| {
            diagnostics.push(Diagnostic {
                position: Position::from_location(at),
                message,
            });
        };
        const TOO_FAST: &str =
            "more than one arrival per microsecond, the shortest time the clock measures";
        let busiest = periods.iter().map(|p| p.2).fold(0.0, f64::max);
        if busiest > FASTEST {
            error(
                &rates.referenced,
                format!(
                    "source `{name}`: {:e} per hour is {TOO_FAST}",
                    busiest * 3600.0
                ),
            );
            continue;
        }
        let Some(factor) = &r.day_factor else {
            continue;
        };
        let wrong = spec
            .day_factors(source)
            .enumerate()
            .find(|(_, f)| !f.is_finite() || f * busiest > FASTEST);
        if let Some((day, f)) = wrong {
            let day = day + 1;
            error(
                &factor.referenced,
                if f.is_finite() {
                    format!(
                        "source `{name}`: on day {day} of the run `day_factor` is {f:e}, which makes {TOO_FAST}"
                    )
                } else {
                    format!(
                        "source `{name}`: `day_factor` isn't a number on day {day} of the run: it divides by zero"
                    )
                },
            );
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Resources parts carry (`takes`): few enough, always available, given
/// back somewhere, and never carried out of the model.
pub(super) fn check_carried(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut report = |at: &Spanned<String>, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(&at.referenced),
            message,
        })
    };
    let taken = |r: usize| {
        spec.servers
            .iter()
            .any(|s| s.takes.iter().any(|t| t.0 == r))
    };
    let types_at = spec.types_at();
    let mut carried = 0;
    for (r, (name, _)) in raw.resources.0.iter().enumerate() {
        if !taken(r) {
            continue;
        }
        carried += 1;
        if carried == MAX_CARRIED + 1 {
            report(
                name,
                format!("parts can carry at most {MAX_CARRIED} resources (`takes`)"),
            );
        }
        if spec.resources[r].schedule.is_some() {
            report(
                name,
                format!(
                    "`{}` is carried by parts (`takes`), so it can't have a schedule: units in a part's hands can't go off shift",
                    name.value
                ),
            );
        }
        if !spec.servers.iter().any(|s| s.gives_back.contains(&r)) {
            report(
                name,
                format!(
                    "parts take `{}` but no server gives it back: add `gives_back: [{}]` where they should let go of it",
                    name.value, name.value
                ),
            );
        }
    }
    for (i, (name, raw_server)) in raw.servers.0.iter().enumerate() {
        let server = &spec.servers[i];
        // Errors about a resource point at where this server names it.
        let named_in_takes = |r: usize| {
            raw_server
                .takes
                .0
                .iter()
                .find(|(n, _)| n.value == spec.resources[r].name)
                .map_or(name, |(n, _)| n)
        };
        let named_in_gives_back = |r: usize| {
            raw_server
                .gives_back
                .iter()
                .flat_map(|g| &g.value)
                .find(|n| n.value == spec.resources[r].name)
                .unwrap_or(name)
        };
        for &r in &server.gives_back {
            if !taken(r) {
                report(
                    named_in_gives_back(r),
                    format!(
                        "server `{}` gives back `{}`, but no server `takes` it",
                        name.value, spec.resources[r].name
                    ),
                );
            }
        }
        let per_start = if let ServerKind::Batch(n) = server.kind {
            n
        } else {
            1
        };
        for &(r, units) in &server.takes {
            if units * per_start > spec.resources[r].capacity {
                report(
                    named_in_takes(r),
                    format!(
                        "server `{}` takes {} `{}` for each of its batch of {per_start}, but there are only {}: it could never start",
                        name.value, units, spec.resources[r].name, spec.resources[r].capacity
                    ),
                );
            }
            if server.gives_back.contains(&r) {
                continue;
            }
            // Every way out must pass a server that gives it back, following
            // each part type along the routes it can take.
            let n = spec.entities.len();
            let mut stack: Vec<(usize, usize)> = (0..n)
                .filter(|&e| types_at.servers[i][e])
                .map(|e| (i, e))
                .collect();
            let mut seen = vec![vec![false; n]; spec.servers.len()];
            for &(_, e) in &stack {
                seen[i][e] = true;
            }
            let mut leak = None;
            while let Some((s, e)) = stack.pop() {
                for (e, next) in spec.ways_out(Node::Server(s), e).into_iter().flatten() {
                    for c in next {
                        match spec.conveyors[c].to {
                            Node::Sink(k) => leak = leak.or(Some(k)),
                            Node::Server(t)
                                if !seen[t][e] && !spec.servers[t].gives_back.contains(&r) =>
                            {
                                seen[t][e] = true;
                                stack.push((t, e));
                            }
                            _ => {}
                        }
                    }
                }
            }
            if let Some(k) = leak {
                report(
                    named_in_takes(r),
                    format!(
                        "parts that take `{}` at `{}` can reach `{}` still carrying it: add `gives_back: [{}]` to a server on the way",
                        spec.resources[r].name,
                        name.value,
                        spec.sinks[k].name,
                        spec.resources[r].name
                    ),
                );
            }
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Starting stock in queues (`starts_with`), and that every restocking
/// source's parts can get to the queue it keeps stocked.
pub(super) fn check_stock(spec: &mut Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let mut diagnostics = Vec::new();
    let mut error = |at: &serde_saphyr::Location, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(at),
            message,
        })
    };
    let types_at = spec.types_at();
    for (j, (name, q)) in raw.queues.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + j;
        let Some(start) = &q.starts_with else {
            continue;
        };
        let here: Vec<usize> = (0..spec.entities.len())
            .filter(|&e| types_at.conveyors[i][e])
            .collect();
        let found = match &start.value {
            raw::RawStartsWith::Count(n) => match here.as_slice() {
                [e] => Some((*e, *n)),
                _ => {
                    error(
                        &start.referenced,
                        format!(
                            "queue `{}` gets more than one part type; say which it starts with, like `starts_with: {{ {}: {n} }}`",
                            name.value,
                            here.first().map_or("part", |&e| spec.entities[e].as_str())
                        ),
                    );
                    None
                }
            },
            raw::RawStartsWith::Typed(map) => match map.0.as_slice() {
                [(t, n)] => match spec.entities.iter().position(|e| *e == t.value) {
                    Some(e) => Some((e, *n)),
                    None => {
                        error(
                            &t.referenced,
                            format!("`{}` isn't listed under `entities`", t.value),
                        );
                        None
                    }
                },
                _ => {
                    error(
                        &start.referenced,
                        "`starts_with` names one part type and how many".to_string(),
                    );
                    None
                }
            },
        };
        if let Some((e, n)) = found {
            if n > u64::from(spec.conveyors[i].capacity) || n > 1_000_000 {
                error(
                    &start.referenced,
                    format!("queue `{}` can't start with more than it holds", name.value),
                );
            } else {
                spec.conveyors[i].starts_with = Some((e, n as u32));
            }
        }
    }
    for (s, (name, _)) in raw.sources.0.iter().enumerate() {
        let Arrivals::Restock(r) = &spec.sources[s].arrivals else {
            continue;
        };
        // Its parts must be able to reach the queue.
        let mut seen = vec![Node::Source(s)];
        let mut stack = vec![Node::Source(s)];
        let mut reaches = false;
        while let Some(n) = stack.pop() {
            for (c, conveyor) in spec
                .conveyors
                .iter()
                .enumerate()
                .filter(|(_, c)| c.from == n)
            {
                if c == r.queue {
                    reaches = true;
                }
                if !seen.contains(&conveyor.to) {
                    seen.push(conveyor.to);
                    stack.push(conveyor.to);
                }
            }
        }
        if !reaches {
            error(
                &name.referenced,
                format!(
                    "source `{}` restocks `{}`, but its parts can't get there",
                    name.value, spec.conveyors[r.queue].name
                ),
            );
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Every server must be fed by a source, and every part must be able to
/// reach a sink: otherwise parts circulate or wait forever.
pub(super) fn check_reachability(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    // Forward from the sources.
    let mut fed = vec![false; spec.servers.len()];
    let mut stack: Vec<Node> = (0..spec.sources.len()).map(Node::Source).collect();
    while let Some(node) = stack.pop() {
        for c in &spec.conveyors {
            if c.from == node
                && let Node::Server(s) = c.to
                && !fed[s]
            {
                fed[s] = true;
                stack.push(c.to);
            }
        }
    }
    // Backward from the sinks.
    let drains = |node: Node| -> bool {
        let mut seen = vec![node];
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            for c in spec.conveyors.iter().filter(|c| c.from == n) {
                if matches!(c.to, Node::Sink(_)) {
                    return true;
                }
                if !seen.contains(&c.to) {
                    seen.push(c.to);
                    stack.push(c.to);
                }
            }
        }
        false
    };

    let mut diagnostics = Vec::new();
    for (s, (name, _)) in raw.servers.0.iter().enumerate() {
        if !fed[s] {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!("server `{}` can't be reached from any source", name.value),
            });
        } else if !drains(Node::Server(s)) {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!(
                    "parts at server `{}` can never reach a sink: every path from it loops back",
                    name.value
                ),
            });
        }
    }
    for (s, (name, _)) in raw.sources.0.iter().enumerate() {
        if !drains(Node::Source(s)) {
            diagnostics.push(Diagnostic {
                position: Position::from_location(&name.referenced),
                message: format!("parts from source `{}` can never reach a sink", name.value),
            });
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

/// Which part types can reach each object, following `by_type` routes:
/// every server must have a process time, and every `by_type` rule a
/// route, for each of them.
pub(super) fn check_part_types(spec: &Spec, raw: &RawModel) -> Result<(), Vec<Diagnostic>> {
    let n = spec.entities.len();
    let reach = spec.types_at();
    let (at_server, at_source) = (&reach.servers, &reach.sources);
    let mut diagnostics = Vec::new();
    let mut report = |name: &Spanned<String>, message: String| {
        diagnostics.push(Diagnostic {
            position: Position::from_location(&name.referenced),
            message,
        })
    };
    let missing = |arrives: &[bool], has: &dyn Fn(usize) -> bool| -> Vec<String> {
        (0..n)
            .filter(|&e| arrives[e] && !has(e))
            .map(|e| format!("`{}`", spec.entities[e]))
            .collect()
    };
    for (i, (name, _)) in raw.servers.0.iter().enumerate() {
        let server = &spec.servers[i];
        if let ServerKind::Assembly {
            recipe,
            makes,
            by_group,
            ..
        } = &server.kind
        {
            // A group's parts are brought to the front of plain queues.
            if *by_group
                && let Some(&c) = server.inputs.iter().find(|&&c| {
                    spec.conveyors[c].kind != ConnectionKind::Queue
                        || spec.conveyors[c].hold.is_some()
                })
            {
                report(
                    name,
                    format!(
                        "server `{}` assembles a group, which it picks from its queues, so `{}` has to be a queue without a `hold`",
                        name.value, spec.conveyors[c].name
                    ),
                );
            }
            // A group's kit takes any type.
            let foreign = missing(&at_server[i], &|e| {
                *by_group || recipe.iter().any(|&(r, _)| r == e)
            });
            if !foreign.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` gets parts of type {}, which aren't in what it assembles: they'd wait forever",
                        name.value,
                        foreign.join(", ")
                    ),
                );
            }
            let never: Vec<String> = recipe
                .iter()
                .filter(|&&(e, _)| !at_server[i][e])
                .map(|&(e, _)| format!("`{}`", spec.entities[e]))
                .collect();
            if !never.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` assembles {}, but none can reach it: no kit would ever be complete",
                        name.value,
                        never.join(", ")
                    ),
                );
            }
            // Routing after an assembly only ever sees what it makes.
            if let Routing::ByType(routes) = &server.routing
                && routes[*makes].is_none()
            {
                report(
                    name,
                    format!(
                        "server `{}` makes `{}`, but its `by_type` rule has no route for it",
                        name.value, spec.entities[*makes]
                    ),
                );
            }
            continue;
        }
        if let PerType::ByType(times) = &server.process_time {
            let gaps = missing(&at_server[i], &|e| times[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` gets parts of type {}, but `process_time` has no time for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
        if let Routing::ByType(routes) = &server.routing {
            // A split sends out what it splits into.
            let made: Vec<bool> = (0..n)
                .map(|e| server.splits_into.iter().any(|&(t, _)| t == e))
                .collect();
            let (out, what) = if server.splits_into.is_empty() {
                (&at_server[i], "gets parts of type")
            } else {
                (&made, "splits parts into")
            };
            let gaps = missing(out, &|e| routes[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "server `{}` {what} {}, but its `by_type` rule has no route for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    for (j, (name, _)) in raw.queues.0.iter().enumerate() {
        let i = raw.conveyors.0.len() + j;
        if let Some(PerType::ByType(times)) = &spec.conveyors[i].patience {
            let gaps = missing(&reach.conveyors[i], &|e| times[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "queue `{}` gets parts of type {}, but `patience` has no time for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    for (i, (name, _)) in raw.sources.0.iter().enumerate() {
        if let Routing::ByType(routes) = &spec.sources[i].routing {
            let gaps = missing(&at_source[i], &|e| routes[e].is_some());
            if !gaps.is_empty() {
                report(
                    name,
                    format!(
                        "source `{}` creates parts of type {}, but its `by_type` rule has no route for them",
                        name.value,
                        gaps.join(", ")
                    ),
                );
            }
        }
    }
    if diagnostics.is_empty() {
        Ok(())
    } else {
        Err(diagnostics)
    }
}

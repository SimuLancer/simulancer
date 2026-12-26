//! Servers that more parts reach than they can take (issue #230).
//!
//! Arrival rates are carried from the sources along the connections where
//! they can be known from the model alone: a source with a mean time between
//! arrivals (or a rate by time of day) and no schedule; routing that splits
//! by fixed shares (one output, probabilities, in turn); servers that pass on
//! what they take. A server's rate is its capacity over its mean process
//! time, times its availability between failures, and it passes on no more
//! than that. A server where parts take a carried resource (`takes`) passes on
//! no more than the resource's units can go round: each part holds them at
//! least for the process times up to the server that gives them back. Where a
//! rate can't be known
//! (schedules, routing by room or by condition, assembly, loops), nothing is
//! said rather than something wrong. Only a server fed by connections without
//! a limit is checked: a limit makes the excess block or lose parts upstream,
//! which the model then shows, rather than pile up.

use simulancer_engine::spec::{Arrivals, Node, PerType, Routing, ServerKind, Spec, Uptime};

/// A server more parts reach than it can take, in parts per hour.
#[derive(Debug, PartialEq)]
pub struct Overload {
    pub server: String,
    pub arriving: f64,
    pub can_take: f64,
    pub capacity: u32,
    /// Seconds, the mean process time.
    pub process_time: f64,
    /// The share of time it isn't down, below 1 with failures.
    pub availability: f64,
}

impl Overload {
    pub fn text(&self, duration: impl Fn(f64) -> String) -> String {
        let at_once = if self.capacity == 1 {
            "1 at a time".to_string()
        } else {
            format!("{} at once", self.capacity)
        };
        let up = if self.availability < 0.999 {
            format!(", up {:.0}% of the time", self.availability * 100.0)
        } else {
            String::new()
        };
        format!(
            "`{}` can take about {} parts/h ({at_once}, {} each{up}), but about {} parts/h reach it: the parts waiting for it will pile up without end",
            self.server,
            rate(self.can_take),
            duration(self.process_time),
            rate(self.arriving),
        )
    }
}

fn rate(v: f64) -> String {
    if v >= 10.0 {
        format!("{v:.0}")
    } else {
        format!("{v:.1}")
    }
}

/// Parts per hour a source sends, when the model alone says.
fn source_rate(spec: &Spec, i: usize) -> Option<f64> {
    let s = &spec.sources[i];
    if s.schedule.is_some() {
        return None;
    }
    let group = s.group.as_ref().map_or(1.0, |g| g.mean());
    let per_hour = match &s.arrivals {
        Arrivals::Interarrival(d) => {
            let mean = d.mean();
            (mean > 0.0).then_some(3600.0 / mean)?
        }
        // A factor by day changes the rate from day to day: no one figure.
        Arrivals::Profile {
            day_factor: Some(_),
            ..
        } => return None,
        Arrivals::Profile {
            periods, weekly, ..
        } => {
            let hours = if *weekly { 7.0 * 24.0 } else { 24.0 };
            periods.iter().map(|(a, b, r)| (b - a) * r).sum::<f64>() / hours
        }
        Arrivals::Restock(_) | Arrivals::Trace(_) => return None,
    };
    Some(per_hour * group)
}

/// Each output's share of what leaves, when fixed.
fn shares(routing: &Routing, outputs: usize) -> Option<Vec<f64>> {
    match routing {
        Routing::Single if outputs == 1 => Some(vec![1.0]),
        Routing::Probability(w) if w.len() == outputs => Some(w.clone()),
        Routing::RoundRobin if outputs > 0 => Some(vec![1.0 / outputs as f64; outputs]),
        _ => None,
    }
}

/// Parts per hour a server takes at most, and its availability.
fn server_rate(spec: &Spec, i: usize) -> Option<(f64, f64, f64)> {
    let s = &spec.servers[i];
    if s.schedule.is_some() || s.capacity_by_time.is_some() {
        return None;
    }
    let PerType::Same(d) = &s.process_time else {
        return None;
    };
    let t = d.mean()?;
    if t <= 0.0 {
        return None;
    }
    let down = s.failures.iter().try_fold(0.0, |d_sum, f| {
        let up = match &f.uptime {
            Uptime::Time(u) => u.mean(),
            Uptime::Parts(n) => n.mean() * t / f64::from(s.capacity.max(1)),
        };
        (up > 0.0).then(|| d_sum + f.downtime.mean() / up)
    })?;
    let availability = 1.0 / (1.0 + down);
    Some((
        f64::from(s.capacity) * 3600.0 / t * availability,
        t,
        availability,
    ))
}

/// A server's mean process time, for the carried-resource bound: zero when
/// it differs by part type (a bound that's never too low).
fn mean_time(spec: &Spec, i: usize) -> f64 {
    match &spec.servers[i].process_time {
        PerType::Same(d) => d.mean().unwrap_or(0.0).max(0.0),
        PerType::ByType(_) => 0.0,
    }
}

/// Parts per hour that can go through server `i` while carrying the
/// resources it takes (`takes`): each part holds the units from here to the
/// server that gives them back, so at most units ÷ that time per hour. The
/// time is the shortest way there, travel left out, so the bound is never
/// too low. `None` when it takes nothing.
fn carried_rate(spec: &Spec, i: usize) -> Option<f64> {
    let n = spec.servers.len();
    spec.servers[i]
        .takes
        .iter()
        .filter_map(|&(r, units)| {
            let holders = spec.resources[r].capacity / units.max(1);
            // Shortest total process time from `i` to a server giving `r` back.
            let mut best = vec![f64::INFINITY; n];
            best[i] = mean_time(spec, i);
            let mut done = vec![false; n];
            let mut hold = None;
            while let Some(s) = (0..n)
                .filter(|&s| !done[s] && best[s].is_finite())
                .min_by(|&a, &b| best[a].total_cmp(&best[b]))
            {
                done[s] = true;
                if spec.servers[s].gives_back.contains(&r) {
                    hold = Some(best[s]);
                    break;
                }
                for &c in &spec.servers[s].outputs {
                    if let Node::Server(t) = spec.conveyors[c].to {
                        best[t] = best[t].min(best[s] + mean_time(spec, t));
                    }
                }
            }
            let hold = hold?;
            (hold > 0.0).then(|| f64::from(holders) * 3600.0 / hold)
        })
        .reduce(f64::min)
}

/// The servers more parts reach than they can take, as far as the model says.
pub fn check(spec: &Spec) -> Vec<Overload> {
    let mut flow: Vec<Option<f64>> = vec![None; spec.conveyors.len()];
    let send = |flow: &mut Vec<Option<f64>>, outputs: &[usize], routing: &Routing, total: f64| {
        if let Some(shares) = shares(routing, outputs.len()) {
            for (&c, share) in outputs.iter().zip(shares) {
                flow[c] = Some(total * share);
            }
        }
    };
    for i in 0..spec.sources.len() {
        let s = &spec.sources[i];
        if let Some(r) = source_rate(spec, i) {
            send(&mut flow, &s.outputs, &s.routing, r);
        }
    }
    // Servers in passes until nothing changes; one in a loop never has all
    // its inputs known, and stays unknown.
    let mut inflow: Vec<Option<f64>> = vec![None; spec.servers.len()];
    for _ in 0..=spec.servers.len() {
        let mut changed = false;
        for (i, s) in spec.servers.iter().enumerate() {
            if inflow[i].is_some() {
                continue;
            }
            let Some(total) = s.inputs.iter().map(|&c| flow[c]).sum::<Option<f64>>() else {
                continue;
            };
            inflow[i] = Some(total);
            changed = true;
            let passes_on = matches!(s.kind, ServerKind::Single | ServerKind::Batch(_))
                && s.splits_into.is_empty();
            if passes_on {
                // No more than it can take, nor than its carried resources allow.
                let out = [server_rate(spec, i).map(|r| r.0), carried_rate(spec, i)]
                    .into_iter()
                    .flatten()
                    .fold(total, f64::min);
                send(&mut flow, &s.outputs, &s.routing, out);
            }
        }
        if !changed {
            break;
        }
    }
    let mut out = Vec::new();
    for (i, s) in spec.servers.iter().enumerate() {
        // Only where the parts can pile up: every connection into the server
        // holds any number. With a limit, the line before it fills and blocks
        // what feeds it, which the model shows as blocked or lost instead.
        let unlimited = s.inputs.iter().all(|&c| {
            let conn = &spec.conveyors[c];
            conn.capacity == u32::MAX && matches!(conn.to, Node::Server(j) if j == i)
        });
        if let (Some(arriving), Some((can_take, process_time, availability)), true) =
            (inflow[i], server_rate(spec, i), unlimited)
            && arriving >= can_take
        {
            out.push(Overload {
                server: s.name.clone(),
                arriving,
                can_take,
                capacity: s.capacity,
                process_time,
                availability,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overloads(yaml: &str) -> Vec<Overload> {
        check(&simulancer_model::load_str(yaml).unwrap().spec)
    }

    const BASE: &str = r#"
format: simulancer/0.1
name: t
entities: { part: {} }
sources:
  arrivals: { creates: part, interarrival: "exponential(1 min)" }
servers:
  machine: { process_time: "PROCESS" }
queues:
  q1: { from: arrivals, to: machine CAPACITY}
  out: { from: machine, to: done }
sinks: { done: {} }
experiment: { replications: 2, run_length: "1 d", seed: 1 }
"#;

    fn model(process: &str, capacity: &str) -> String {
        BASE.replace("PROCESS", process)
            .replace("CAPACITY", capacity)
    }

    #[test]
    fn a_server_slower_than_its_arrivals() {
        let found = overloads(&model("exponential(72 s)", ""));
        assert_eq!(found.len(), 1);
        let o = &found[0];
        assert_eq!(o.server, "machine");
        assert!(
            (o.arriving - 60.0).abs() < 1e-9 && (o.can_take - 50.0).abs() < 1e-9,
            "{o:?}"
        );
        assert!(o.text(|s| format!("{s} s")).starts_with(
            "`machine` can take about 50 parts/h (1 at a time, 72 s each), but about 60 parts/h reach it"
        ));
        // Fast enough: nothing to say.
        assert!(overloads(&model("exponential(50 s)", "")).is_empty());
        // A limited queue blocks the source instead: the model shows that.
        assert!(overloads(&model("exponential(72 s)", ", capacity: 5 ")).is_empty());
    }

    #[test]
    fn failures_shares_and_what_cant_be_known() {
        // 50 s each, up 50 min then down 10 min: 72/h × 5/6 = 60/h, all of the 60/h.
        let failing = model("50 s", "").replace(
            "machine: { process_time: \"50 s\" }",
            "machine: { process_time: \"50 s\", failures: [{ name: jam, uptime: \"50 min\", downtime: \"10 min\" }] }",
        );
        let found = overloads(&failing);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].availability - 5.0 / 6.0).abs() < 1e-9);
        assert!(
            found[0]
                .text(|s| format!("{s} s"))
                .contains("up 83% of the time")
        );

        // Two machines in turn share the arrivals: 30/h each, under their 50/h.
        let two = r#"
format: simulancer/0.1
name: t
entities: { part: {} }
sources:
  arrivals: { creates: part, interarrival: "exponential(1 min)", output: { rule: round_robin } }
servers:
  a: { process_time: "72 s" }
  b: { process_time: "72 s" }
queues:
  qa: { from: arrivals, to: a }
  qb: { from: arrivals, to: b }
  oa: { from: a, to: done }
  ob: { from: b, to: done }
sinks: { done: {} }
experiment: { replications: 2, run_length: "1 d", seed: 1 }
"#;
        assert!(overloads(two).is_empty());

        // A machine carried from loading to unloading: one part at a time
        // between them, so stock arriving every second piles up only in
        // front of the loading, which a queue of 1 holds back.
        let carried = r#"
format: simulancer/0.1
name: t
entities: { part: {} }
resources: { machine_a: { capacity: 1 } }
sources:
  stock: { creates: part, interarrival: "1 s" }
servers:
  load_a: { process_time: "1 min", takes: { machine_a: 1 } }
  run_a: { process_time: "4 min" }
  unload_a: { process_time: "1 min", gives_back: [machine_a] }
queues:
  q0: { from: stock, to: load_a, capacity: 1 }
  q1: { from: load_a, to: run_a }
  q2: { from: run_a, to: unload_a }
  q3: { from: unload_a, to: done }
sinks: { done: {} }
experiment: { replications: 2, run_length: "1 d", seed: 1 }
"#;
        assert_eq!(
            overloads(carried),
            vec![],
            "a carried machine paces its parts"
        );
        // A server passes on no more than it takes: after a machine that
        // takes 50/h of the 60/h, a second one that takes 51/h keeps up.
        let chain = model("72 s", "")
            .replace("to: done }", "to: second }")
            .replace(
                "servers:\n",
                "servers:\n  second: { process_time: \"70 s\" }\n",
            )
            .replace(
                "sinks: { done: {} }",
                "  last: { from: second, to: done }\nsinks: { done: {} }",
            );
        let found = overloads(&chain);
        assert_eq!(
            found.iter().map(|o| o.server.as_str()).collect::<Vec<_>>(),
            ["machine"],
            "{found:?}"
        );
        // The first with room: shares unknown, so nothing is said.
        assert!(
            overloads(
                &two.replace("round_robin", "first_available")
                    .replace("72 s", "3 min")
            )
            .is_empty()
        );
    }
}

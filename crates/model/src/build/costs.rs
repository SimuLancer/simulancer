//! Costs and energy.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{PartCosts, ServerKind, Spec};

use crate::raw::{self, RawModel, Scalar};
use crate::{Costs, PartCost, TimeCost};

use super::Builder;

/// Power per state on servers and vehicles (`energy:`), in kW, and the price
/// of a kWh.
pub(super) fn energy(b: &mut Builder, raw: &RawModel) -> crate::Energy {
    let mut power = |owner: &str, e: &Spanned<raw::RawEnergy>| {
        let mut read = |v: &Option<Spanned<Scalar>>, state: &str| -> Option<f64> {
            let Some(v) = v else { return Some(0.0) };
            let kw = match &v.value {
                Scalar::Number(n) => Some(*n),
                Scalar::Text(t) => {
                    let t = t.trim();
                    if let Some(n) = t.strip_suffix("kW") {
                        n.trim().parse::<f64>().ok()
                    } else if let Some(n) = t.strip_suffix('W') {
                        n.trim().parse::<f64>().ok().map(|w| w / 1000.0)
                    } else {
                        t.parse::<f64>().ok()
                    }
                }
            };
            match kw {
                Some(kw) if kw.is_finite() && kw >= 0.0 => Some(kw),
                _ => {
                    b.error(v, format!("{owner}'s power when {state} is zero or more kW, like `12`, `\"12 kW\"` or `\"500 W\"`"));
                    None
                }
            }
        };
        let e = &e.value;
        let (working, idle, failed, off) = (
            read(&e.working, "working"),
            read(&e.idle, "idle"),
            read(&e.failed, "failed"),
            read(&e.off, "off shift"),
        );
        Some(crate::Power {
            working: working?,
            idle: idle?,
            failed: failed?,
            off: off?,
        })
    };
    let servers = raw
        .servers
        .0
        .iter()
        .map(|(n, s)| {
            s.energy
                .as_ref()
                .and_then(|e| power(&format!("server `{}`", n.value), e))
        })
        .collect();
    let vehicles = raw
        .vehicles
        .0
        .iter()
        .map(|(n, f)| {
            f.energy
                .as_ref()
                .and_then(|e| power(&format!("vehicles `{}`", n.value), e))
        })
        .collect();
    let price = raw.energy_price.as_ref().and_then(|p| {
        if p.value.is_finite() && p.value.n >= 0.0 {
            Some(p.value.n)
        } else {
            b.error(
                p,
                "`energy_price` is what a kWh costs: zero or more".to_string(),
            );
            None
        }
    });
    crate::Energy {
        servers,
        vehicles,
        price,
    }
}

/// The rates the engine charges to parts, to split each part's cost by what
/// it was doing: only for a model with costs and a server that adds value
/// (the times are split only then too).
pub(super) fn part_costs(spec: &Spec, costs: &Costs) -> Option<PartCosts> {
    if !costs.any() || !spec.servers.iter().any(|s| s.value_added) {
        return None;
    }
    // On shift and busy, per second.
    let busy = |c: &Option<TimeCost>| c.map_or(0.0, |c| (c.per_hour + c.busy_per_hour) / 3600.0);
    Some(PartCosts {
        servers: spec
            .servers
            .iter()
            .zip(&costs.servers)
            .map(|(s, c)| match s.kind {
                // A batch's rate is shared by the parts processed together.
                ServerKind::Batch(n) => busy(c) / f64::from(n),
                _ => busy(c),
            })
            .collect(),
        resources: costs.resources.iter().map(busy).collect(),
        vehicles: costs.vehicles.iter().map(busy).collect(),
        queues: costs
            .conveyors
            .iter()
            .map(|c| c.map_or(0.0, |c| c.per_part_hour / 3600.0))
            .collect(),
    })
}

/// The `cost:` of each object: only the rates that apply to it, each a
/// number of zero or more.
pub(super) fn costs(b: &mut Builder, raw: &RawModel) -> Costs {
    use raw::RawCost;
    const TIME: &[&str] = &["per_hour", "busy_per_hour", "overtime_per_hour"];
    // Vehicles have no schedule, so no overtime.
    const FLEET: &[&str] = &["per_hour", "busy_per_hour"];
    fn rates(c: &RawCost) -> [(&'static str, &Option<Spanned<raw::Plain>>); 6] {
        [
            ("per_hour", &c.per_hour),
            ("busy_per_hour", &c.busy_per_hour),
            ("overtime_per_hour", &c.overtime_per_hour),
            ("per_part", &c.per_part),
            ("per_order", &c.per_order),
            ("per_part_hour", &c.per_part_hour),
        ]
    }
    // The rates set, checked against what this kind of object takes.
    let read = |b: &mut Builder, what: &str, name: &str, c: &RawCost, allowed: &[&str]| {
        let mut ok = true;
        for (key, rate) in rates(c) {
            let Some(rate) = rate else { continue };
            if !allowed.contains(&key) {
                b.error(
                    rate,
                    format!(
                        "{what} `{name}` has no `{key}` cost: its `cost` takes {}",
                        allowed
                            .iter()
                            .map(|k| format!("`{k}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                );
                ok = false;
            } else if !(rate.value.is_finite() && rate.value.n >= 0.0) {
                b.error(
                    rate,
                    format!("{what} `{name}`: `{key}` is a cost, a number of zero or more"),
                );
                ok = false;
            }
        }
        ok
    };
    let time_cost = |c: &RawCost| {
        let per_hour = c.per_hour.as_ref().map_or(0.0, |r| r.value.n);
        TimeCost {
            per_hour,
            busy_per_hour: c.busy_per_hour.as_ref().map_or(0.0, |r| r.value.n),
            overtime_per_hour: c.overtime_per_hour.as_ref().map_or(per_hour, |r| r.value.n),
        }
    };
    let mut costs = Costs::default();
    for (name, s) in &raw.sources.0 {
        let allowed: &[&str] = if s.restocks.is_some() {
            &["per_part", "per_order"]
        } else {
            &["per_part"]
        };
        costs.sources.push(s.cost.as_ref().and_then(|c| {
            read(b, "source", &name.value, c, allowed).then(|| PartCost {
                per_part: c.per_part.as_ref().map_or(0.0, |r| r.value.n),
                per_order: c.per_order.as_ref().map_or(0.0, |r| r.value.n),
            })
        }));
    }
    for (what, allowed, list, out) in [
        (
            "server",
            TIME,
            raw.servers
                .0
                .iter()
                .map(|(n, s)| (n, s.cost.as_ref()))
                .collect::<Vec<_>>(),
            &mut costs.servers,
        ),
        (
            "resource",
            TIME,
            raw.resources
                .0
                .iter()
                .map(|(n, r)| (n, r.cost.as_ref()))
                .collect(),
            &mut costs.resources,
        ),
        (
            "vehicles",
            FLEET,
            raw.vehicles
                .0
                .iter()
                .map(|(n, f)| (n, f.cost.as_ref()))
                .collect(),
            &mut costs.vehicles,
        ),
    ] {
        for (name, c) in list {
            out.push(c.and_then(|c| read(b, what, &name.value, c, allowed).then(|| time_cost(c))));
        }
    }
    // Conveyors, then queues, then transports, as in `Spec::conveyors`.
    let rate = |r: &Option<Spanned<raw::Plain>>| r.as_ref().map_or(0.0, |r| r.value.n);
    for (name, c) in &raw.conveyors.0 {
        costs.conveyors.push(c.cost.as_ref().and_then(|c| {
            read(
                b,
                "conveyor",
                &name.value,
                c,
                &["per_hour", "per_part_hour"],
            )
            .then(|| crate::ConnectionCost {
                per_hour: rate(&c.per_hour),
                per_part_hour: rate(&c.per_part_hour),
            })
        }));
    }
    for (name, q) in &raw.queues.0 {
        costs.conveyors.push(q.cost.as_ref().and_then(|c| {
            read(b, "queue", &name.value, c, &["per_part_hour"]).then(|| crate::ConnectionCost {
                per_hour: 0.0,
                per_part_hour: rate(&c.per_part_hour),
            })
        }));
    }
    costs
        .conveyors
        .extend(std::iter::repeat_n(None, raw.transports.0.len()));
    costs
}

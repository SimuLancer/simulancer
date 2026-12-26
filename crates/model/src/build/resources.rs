//! Shared resources, and the servers that need, take or give them back.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{Resource, Walks};

use crate::raw::{self, RawModel};
use crate::units::Dimension;

use super::{Builder, Kind, Object, Scope};

impl Builder<'_> {
    /// The model's shared resources.
    pub(super) fn resources(&mut self, scope: &Scope) -> Vec<Resource> {
        let raw = scope.raw;
        let mut resources = Vec::new();
        for (name, r) in &raw.resources.0 {
            let schedule = self
                .schedule_ref(name, &r.schedule, &scope.schedules)
                .flatten();
            let (capacity, mut capacity_by_time) = self
                .capacity(&format!("resource `{}`", name.value), &r.capacity)
                .unwrap_or((0, None));
            if let Some(breaks) = &r.breaks {
                if capacity_by_time.is_some() {
                    self.error(
                        breaks,
                        format!(
                            "resource `{}` has a capacity by time of day, so it takes no `breaks`: they're taken from a plain number of units; leave the breaks out of the periods instead",
                            name.value
                        ),
                    );
                } else if capacity > 0 {
                    capacity_by_time = self.breaks("resource", name, capacity, breaks);
                }
            }
            let mut order = Vec::new();
            for server in r.order.iter().flat_map(|o| &o.value) {
                let needs_it =
                    |s: &raw::RawServer| s.needs.0.iter().any(|(n, _)| n.value == name.value);
                match raw
                    .servers
                    .0
                    .iter()
                    .position(|(n, _)| n.value == server.value)
                {
                    Some(i) if !needs_it(&raw.servers.0[i].1) => self.error(
                        server,
                        format!(
                            "server `{}` doesn't need `{}`, so it can't be in its `order`",
                            server.value, name.value
                        ),
                    ),
                    Some(i) if order.contains(&i) => {
                        self.error(server, format!("`{}` is listed twice", server.value))
                    }
                    Some(i) => order.push(i),
                    None => self.error(
                        server,
                        format!("`order` lists servers, and `{}` isn't one", server.value),
                    ),
                }
            }
            let walks = r.walks.as_ref().and_then(|w| self.walks(raw, name, w));
            resources.push(Resource {
                name: name.value.clone(),
                capacity,
                capacity_by_time,
                schedule,
                order,
                walks,
            });
        }
        resources
    }

    /// Resource units a server `needs` or `takes`: each a listed resource,
    /// at least 1 and no more than there are.
    pub(super) fn resource_units(
        &mut self,
        server: &Spanned<String>,
        verb: &str,
        map: &raw::OrderedMap<Spanned<raw::Whole>>,
        scope: &Scope,
    ) -> Option<Vec<(usize, u32)>> {
        let mut units = Vec::new();
        let mut ok = true;
        for (resource, n) in &map.0 {
            match scope.objects.get(resource.value.as_str()) {
                Some(Object {
                    kind: Kind::Resource,
                    index,
                }) => {
                    let capacity = scope.raw.resources.0[*index].1.capacity.value.max();
                    if n.value.n == 0 {
                        self.error(
                            n,
                            format!(
                                "server `{}` {verb} at least 1 `{}`; remove it if none",
                                server.value, resource.value
                            ),
                        );
                        ok = false;
                    } else if u64::from(n.value.n) > capacity {
                        self.error(
                            n,
                            format!(
                                "server `{}` {verb} {} `{}`, but there are only {capacity}: it could never start",
                                server.value, n.value, resource.value
                            ),
                        );
                        ok = false;
                    }
                    units.push((*index, n.value.n));
                }
                _ => {
                    let known: Vec<String> = scope
                        .raw
                        .resources
                        .0
                        .iter()
                        .map(|(n, _)| format!("`{}`", n.value))
                        .collect();
                    self.error(
                        resource,
                        format!(
                            "server `{}` {verb} `{}`, which isn't listed under `resources` (resources: {})",
                            server.value,
                            resource.value,
                            if known.is_empty() { "none".into() } else { known.join(", ") }
                        ),
                    );
                    ok = false;
                }
            }
        }
        ok.then_some(units)
    }

    /// An optional `schedule:` reference: `Some(None)` when absent,
    /// `Some(Some(i))` when known, `None` (an error) when unknown.
    /// How a resource's units walk (`walks:`): the servers that need it and
    /// its home need a distance between each pair, from `distances` or
    /// `distance`.
    fn walks(
        &mut self,
        raw: &RawModel,
        name: &Spanned<String>,
        w: &Spanned<raw::RawWalks>,
    ) -> Option<Walks> {
        let w_ = &w.value;
        let servers: Vec<&str> = raw
            .servers
            .0
            .iter()
            .map(|(n, _)| n.value.as_str())
            .collect();
        let speed = self.positive_quantity(&w_.speed, Dimension::Speed, "a walking speed");
        let home = servers.iter().position(|s| *s == w_.home.value);
        if home.is_none() {
            self.error(
                &w_.home,
                format!(
                    "`home` is the server `{}`'s units start at, and `{}` isn't a server",
                    name.value, w_.home.value
                ),
            );
        }
        // Resources parts carry go with the parts, not on foot.
        let carried = raw
            .servers
            .0
            .iter()
            .any(|(_, s)| s.takes.0.iter().any(|(n, _)| n.value == name.value));
        if carried {
            self.error(
                w,
                format!(
                    "`{}` is carried by parts (`takes`), so its units don't walk on their own",
                    name.value
                ),
            );
        }
        let default = match &w_.distance {
            None => None,
            Some(d) => self.quantity(d, Dimension::Length).filter(|d| *d >= 0.0),
        };
        let n = servers.len();
        let mut distances = vec![vec![f64::NAN; n]; n];
        for (i, row) in distances.iter_mut().enumerate() {
            row[i] = 0.0;
        }
        let mut ok = speed.is_some() && home.is_some() && !carried;
        for (a, row) in &w_.distances.0 {
            let Some(i) = servers.iter().position(|s| *s == a.value) else {
                self.error(
                    a,
                    format!(
                        "`distances` are between servers, and `{}` isn't one",
                        a.value
                    ),
                );
                ok = false;
                continue;
            };
            for (b, d) in &row.0 {
                let Some(j) = servers.iter().position(|s| *s == b.value) else {
                    self.error(
                        b,
                        format!(
                            "`distances` are between servers, and `{}` isn't one",
                            b.value
                        ),
                    );
                    ok = false;
                    continue;
                };
                match self.quantity(d, Dimension::Length) {
                    Some(m) if m >= 0.0 => {
                        distances[i][j] = m;
                        distances[j][i] = m;
                    }
                    Some(_) => {
                        self.error(d, "a distance can't be negative".to_string());
                        ok = false;
                    }
                    None => ok = false,
                }
            }
        }
        // Where the units go: the servers that need them, and home.
        let mut places: Vec<usize> = raw
            .servers
            .0
            .iter()
            .enumerate()
            .filter(|(_, (_, s))| s.needs.0.iter().any(|(r, _)| r.value == name.value))
            .map(|(i, _)| i)
            .collect();
        if let Some(h) = home
            && !places.contains(&h)
        {
            places.push(h);
        }
        let mut missing = Vec::new();
        for (x, &i) in places.iter().enumerate() {
            for &j in &places[x + 1..] {
                if distances[i][j].is_nan() {
                    match default {
                        Some(d) => {
                            distances[i][j] = d;
                            distances[j][i] = d;
                        }
                        None => missing.push(format!("{} and {}", servers[i], servers[j])),
                    }
                }
            }
        }
        if !missing.is_empty() {
            self.error(
                w,
                format!(
                    "`{}` walks, and has no distance between {}: list them under `distances`, or give a `distance` for the rest",
                    name.value,
                    missing.join(", ")
                ),
            );
            ok = false;
        }
        // Pairs no unit walks between can stay unknown.
        ok.then(|| Walks {
            speed: speed.expect("checked"),
            home: home.expect("checked"),
            distances,
        })
    }
}

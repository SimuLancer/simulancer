//! Fleets of vehicles.

use serde_saphyr::Spanned;
use simulancer_engine::SimTime;
use simulancer_engine::spec::{Fleet, Resource};

use crate::raw::{self, RawModel, Scalar};
use crate::units::Dimension;

use super::{Builder, Scope};

impl Builder<'_> {
    /// The model's vehicles: where they start, how fast, how long to load and
    /// unload.
    pub(super) fn vehicles(&mut self, scope: &Scope) -> Vec<Fleet> {
        let mut vehicles = Vec::new();
        for (name, f) in &scope.raw.vehicles.0 {
            if f.count.value.n == 0 {
                self.error(
                    &f.count,
                    format!("vehicles `{}` need a count of at least 1", name.value),
                );
            }
            let speed = self.positive_quantity(&f.speed, Dimension::Speed, "speed");
            let empty_speed = match &f.empty_speed {
                None => speed,
                Some(s) => self.positive_quantity(s, Dimension::Speed, "empty_speed"),
            };
            let zero = Spanned {
                value: Scalar::Text("0 s".into()),
                referenced: name.referenced,
                defined: name.defined,
            };
            let load_time = self.distribution(f.load_time.as_ref().unwrap_or(&zero));
            let unload_time = self.distribution(f.unload_time.as_ref().unwrap_or(&zero));
            let carries = match &f.carries {
                None => Some(1),
                Some(n) if (1..=1000).contains(&n.value.n) => Some(n.value.n),
                Some(n) => {
                    self.error(
                        n,
                        format!(
                            "vehicles `{}` carry from 1 to 1000 parts a trip, not {}",
                            name.value, n.value
                        ),
                    );
                    None
                }
            };
            // With one part a trip, a vehicle is full at once and `max_wait` never
            // applies: allowed, so a decision on `carries` can go down to 1.
            let waits = match &f.max_wait {
                None => Some(SimTime::ZERO),
                Some(w) => self.quantity(w, Dimension::Time).and_then(|t| {
                    if t < 0.0 {
                        self.error(w, "`max_wait` can't be negative".to_string());
                        None
                    } else {
                        self.fixed_time(w, t, "`max_wait`")
                    }
                }),
            };
            let schedule = self.schedule_ref(name, &f.schedule, &scope.schedules);
            let fleet_failures =
                self.failures(&format!("vehicles `{}`", name.value), &f.failures, None);
            let mut park_at = Some(Vec::new());
            for place in f.park_at.iter().flat_map(|p| &p.value) {
                match scope.place(&place.value) {
                    Some(node) => {
                        if let Some(places) = &mut park_at {
                            places.push(node);
                        }
                    }
                    None => {
                        self.error(
                            place,
                            format!(
                                "`park_at` lists sources, servers or sinks, and `{}` isn't one",
                                place.value
                            ),
                        );
                        park_at = None;
                    }
                }
            }
            if let Some(p) = &f.park_at
                && p.value.is_empty()
            {
                self.error(p, "`park_at` lists at least one place; leave it out and vehicles wait where they unloaded".to_string());
                park_at = None;
            }
            let home = scope.place(&f.home.value);
            if home.is_none() {
                self.error(
                    &f.home,
                    format!(
                        "`home` is a source, server or sink, and `{}` isn't one",
                        f.home.value
                    ),
                );
            }
            if let (
                Some(speed),
                Some(empty_speed),
                Some(park_at),
                Some(load_time),
                Some(unload_time),
                Some(home),
                Some(carries),
                Some(waits),
                Some(schedule),
                Some(failures),
            ) = (
                speed,
                empty_speed,
                park_at,
                load_time,
                unload_time,
                home,
                carries,
                waits,
                schedule,
                fleet_failures,
            ) {
                let count = f.count.value.max(1);
                let breaks = f
                    .breaks
                    .as_ref()
                    .and_then(|br| self.breaks("vehicles", name, count, br));
                vehicles.push(Fleet {
                    name: name.value.clone(),
                    count,
                    speed,
                    empty_speed,
                    park_at,
                    load_time,
                    unload_time,
                    home,
                    carries,
                    waits,
                    schedule,
                    failures,
                    breaks,
                });
            }
        }
        vehicles
    }

    /// Vehicles and units that walk are each somewhere, so they exist from
    /// the start, however few move: a model has only so many (#374).
    pub(super) fn movers(&mut self, raw: &RawModel, vehicles: &[Fleet], resources: &[Resource]) {
        const MOST: u64 = 10_000;
        let mut total = 0;
        let mut add = |n: u32| {
            let before = total;
            total += u64::from(n);
            // Said once, where it goes over.
            before <= MOST && total > MOST
        };
        for (name, f) in &raw.vehicles.0 {
            // One with an error elsewhere isn't there.
            let fleet = vehicles.iter().find(|v| v.name == name.value);
            if fleet.is_some_and(|v| add(v.count)) {
                self.error(
                    &f.count,
                    format!(
                        "with vehicles `{}`, the model has more than {MOST} vehicles and walking units",
                        name.value
                    ),
                );
            }
        }
        for ((name, r), resource) in raw.resources.0.iter().zip(resources) {
            if r.walks.is_some() && add(resource.capacity) {
                self.error(
                    &r.capacity,
                    format!(
                        "with resource `{}`, the model has more than {MOST} vehicles and walking units",
                        name.value
                    ),
                );
            }
        }
    }

    /// The fleets a transport's `by` names, in its order.
    pub(super) fn fleets(
        &mut self,
        by: &Spanned<raw::Names>,
        raw: &RawModel,
    ) -> Option<Vec<usize>> {
        let mut fleets = Vec::new();
        let mut ok = true;
        for name in &by.value.0 {
            match raw.vehicles.0.iter().position(|(n, _)| n.value == *name) {
                None => {
                    self.error(
                        by,
                        format!("`by` names vehicles, and there are no vehicles `{name}`"),
                    );
                    ok = false;
                }
                Some(f) if fleets.contains(&f) => {
                    self.error(by, format!("`by` lists `{name}` twice"));
                    ok = false;
                }
                Some(f) => fleets.push(f),
            }
        }
        if by.value.0.is_empty() {
            self.error(by, "`by` names at least one fleet of vehicles".to_string());
            ok = false;
        }
        ok.then_some(fleets)
    }
}

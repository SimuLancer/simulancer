//! Servers: batches, kits, failures, changeovers, pickups.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{
    BatchWait, CapacityProfile, Changeover, Count, Failure, FailureClock, InputRule, KitCount,
    OnFailure, PickUp, Server, ServerKind, Uptime,
};

use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel, Scalar};

use super::{Builder, Kind, Links, Object, Scope, Types, keys};

impl Builder<'_> {
    /// The model's servers.
    pub(super) fn servers(&mut self, scope: &Scope, links: &Links) -> Vec<Server> {
        let raw = scope.raw;
        let mut servers = Vec::new();
        for (i, (name, s)) in raw.servers.0.iter().enumerate() {
            let kind = self.server_kind(name, s, &scope.types, &scope.names);
            let batch_wait = self.batch_wait(name, s);
            let capacity = self.server_capacity(name, s, kind.as_ref());
            if kind.as_ref().is_some_and(|k| *k != ServerKind::Single)
                && matches!(s.process_time.value, raw::RawPerType::ByType(_))
            {
                self.error(
                    &s.process_time,
                    format!(
                        "server `{}` processes batches or kits, so it has one process time, not one per part type",
                        name.value
                    ),
                );
            }
            let process_time = self.per_type_timing(
                &s.process_time,
                &scope.types,
                &format!("server `{}` has a process time for", name.value),
                &scope.names,
            );
            let schedule = self.schedule_ref(name, &s.schedule, &scope.schedules);
            let needs = self.resource_units(name, "needs", &s.needs, scope);
            let takes = self.resource_units(name, "takes", &s.takes, scope);
            let needs_ok = needs.is_some() && takes.is_some();
            let (needs, takes) = (needs.unwrap_or_default(), takes.unwrap_or_default());
            let gives_back = self.gives_back(scope, s);
            let (failures, failures_ok) = match self.failures(
                &format!("server `{}`", name.value),
                &s.failures,
                Some((name, scope)),
            ) {
                Some(f) => (f, true),
                None => (Vec::new(), false),
            };
            let splits_into = self.splits_into(scope, s);
            let changeover = match &s.changeover {
                None => Some(None),
                Some(c) => self.changeover(name, c, &scope.types).map(Some),
            };
            // Pickup and drop-off (#223): queues that aren't inputs or outputs.
            let mut inputs_here = links.server_inputs[i].clone();
            let mut outputs_here = links.server_outputs[i].clone();
            let picks_up = self.picks_up(raw, name, s, &mut inputs_here, links.ok);
            let drops_off = self.drops_off(raw, name, s, &mut outputs_here, links.ok);
            // A group kit takes its group's parts whatever their order (#321).
            let group_kit = matches!(
                s.assembles.as_ref().map(|a| &a.value),
                Some(raw::RawAssembles::Word(_))
            );
            let input = links
                .ok
                .then(|| {
                    if group_kit && s.input.is_none() && inputs_here.len() > 1 {
                        Some((inputs_here.clone(), InputRule::FirstCome))
                    } else {
                        self.input_rule(scope, name, &s.input, &inputs_here)
                    }
                })
                .flatten();
            let sets = self.sets(&s.sets, &scope.names);
            let output = links
                .ok
                .then(|| self.output_rule(scope, name, "server", &s.output, &outputs_here))
                .flatten();
            if let (
                Some((capacity, capacity_by_time)),
                Some(process_time),
                true,
                true,
                Some((inputs, input_rule)),
                Some((outputs, routing)),
                Some(schedule),
                Some(kind),
                Some(splits_into),
                Some(changeover),
                Some(sets),
                Some(batch_wait),
                Some(picks_up),
                Some(drops_off),
            ) = (
                capacity,
                process_time,
                failures_ok,
                needs_ok,
                input,
                output,
                schedule,
                kind,
                splits_into,
                changeover,
                sets,
                batch_wait,
                picks_up,
                drops_off,
            ) {
                servers.push(Server {
                    name: name.value.clone(),
                    capacity,
                    capacity_by_time,
                    splits_into,
                    changeover,
                    process_time,
                    needs,
                    takes,
                    gives_back,
                    value_added: s.value_added,
                    schedule,
                    kind,
                    batch_wait,
                    failures,
                    inputs,
                    input_rule,
                    outputs,
                    routing,
                    sets,
                    signals: self.signals_sent(&s.signals, &scope.signals),
                    picks_up,
                    drops_off,
                });
            }
        }
        servers
    }

    /// How many parts (or a batch's worth) a server holds, and its capacity by
    /// time of day.
    fn server_capacity(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawServer,
        kind: Option<&ServerKind>,
    ) -> Option<(u32, Option<CapacityProfile>)> {
        let batch = match kind {
            Some(ServerKind::Batch(n)) => Some(*n),
            _ => None,
        };
        let Some(c) = &s.capacity else {
            // A batch server holds one batch by default.
            return Some((batch.unwrap_or(1), None));
        };
        let (n, profile) = self.capacity(&format!("server `{}`", name.value), c)?;
        let Some(batch) = batch else {
            return Some((n, profile));
        };
        if profile.is_some() {
            self.error(
                c,
                format!(
                    "server `{}` processes batches, so its capacity can't change with the time of day",
                    name.value
                ),
            );
            return None;
        }
        if n % batch != 0 {
            self.error(
                c,
                format!(
                    "server `{}` processes batches of {batch}, so its capacity must be a multiple of {batch}",
                    name.value
                ),
            );
        }
        Some((n, None))
    }

    /// The resources a server gives back (`gives_back`).
    fn gives_back(&mut self, scope: &Scope, s: &raw::RawServer) -> Vec<usize> {
        let mut gives_back = Vec::new();
        for resource in s.gives_back.iter().flat_map(|g| &g.value) {
            match scope.objects.get(resource.value.as_str()) {
                Some(Object {
                    kind: Kind::Resource,
                    index,
                }) => gives_back.push(*index),
                _ => self.error(
                    resource,
                    format!(
                        "`gives_back` lists resources, and `{}` isn't one",
                        resource.value
                    ),
                ),
            }
        }
        gives_back
    }

    /// The part types each part becomes, and how many of each.
    fn splits_into(&mut self, scope: &Scope, s: &raw::RawServer) -> Option<Vec<(usize, Count)>> {
        let Some(split) = &s.splits_into else {
            return Some(Vec::new());
        };
        if split.value.0.is_empty() {
            self.error(
                split,
                "`splits_into` names part types and how many of each, like `{ carton: 12 }`"
                    .to_string(),
            );
            return None;
        }
        // The first type at least 1, the others maybe none (#321).
        let mut out = Vec::new();
        let mut ok = true;
        for (k, (entity, count)) in split.value.0.iter().enumerate() {
            let entity = self.part_type(entity, &entity.value, &scope.types, "`splits_into` names");
            let count = self.count_from(
                &Spanned {
                    value: count.clone(),
                    referenced: split.referenced,
                    defined: split.defined,
                },
                "the number of parts in `splits_into`",
                if k == 0 { 1 } else { 0 },
            );
            match (entity, count) {
                (Some(e), Some(c)) if out.iter().all(|&(o, _)| o != e) => out.push((e, c)),
                (Some(_), Some(_)) => {
                    self.error(split, "`splits_into` names a part type twice".to_string());
                    ok = false;
                }
                _ => ok = false,
            }
        }
        ok.then_some(out)
    }

    /// The queue a server's parts pick others up from (`picks_up`), taken out
    /// of its `inputs`. `connected`: every connection has its two ends.
    fn picks_up(
        &mut self,
        raw: &RawModel,
        name: &Spanned<String>,
        s: &raw::RawServer,
        inputs: &mut Vec<usize>,
        connected: bool,
    ) -> Option<Option<PickUp>> {
        let Some(p) = &s.picks_up else {
            return Some(None);
        };
        let mut ok = true;
        let from = &p.value.from;
        let Some((index, _)) = queue_index(raw, &from.value) else {
            self.error(
                from,
                format!(
                    "`picks_up` takes parts from a queue, and `{}` isn't one{}",
                    from.value,
                    crate::messages::did_you_mean(&from.value, &keys(&raw.queues))
                        .map(|q| format!(": did you mean `{q}`?"))
                        .unwrap_or_default()
                ),
            );
            return None;
        };
        if !inputs.contains(&index) {
            self.error(
                from,
                format!(
                    "server `{}` picks up from queue `{}`, so the queue has to end there (`to: {}`)",
                    name.value, from.value, name.value
                ),
            );
            return None;
        }
        inputs.retain(|&c| c != index);
        if connected && inputs.is_empty() {
            self.error(
                name,
                format!(
                    "server `{}` picks up from `{}`, so the parts that carry them need another way in",
                    name.value, from.value
                ),
            );
            ok = false;
        }
        let up_to = match &p.value.up_to {
            Some(n) if n.value.n == 0 => {
                self.error(
                    n,
                    "`up_to` is the most a part carries: at least 1".to_string(),
                );
                ok = false;
                0
            }
            Some(n) => n.value.n,
            None => u32::MAX,
        };
        ok.then_some(Some(PickUp { from: index, up_to }))
    }

    /// The queue a server's parts leave others on (`drops_off`), taken out of
    /// its `outputs`. `connected`: every connection has its two ends.
    fn drops_off(
        &mut self,
        raw: &RawModel,
        name: &Spanned<String>,
        s: &raw::RawServer,
        outputs: &mut Vec<usize>,
        connected: bool,
    ) -> Option<Option<usize>> {
        let Some(d) = &s.drops_off else {
            return Some(None);
        };
        let mut ok = true;
        let Some((index, queue)) = queue_index(raw, &d.value) else {
            self.error(
                d,
                format!(
                    "`drops_off` names a queue, and `{}` isn't one{}",
                    d.value,
                    crate::messages::did_you_mean(&d.value, &keys(&raw.queues))
                        .map(|q| format!(": did you mean `{q}`?"))
                        .unwrap_or_default()
                ),
            );
            return None;
        };
        if !outputs.contains(&index) {
            self.error(
                d,
                format!(
                    "server `{}` drops parts off on queue `{}`, so the queue has to start there (`from: {}`)",
                    name.value, d.value, name.value
                ),
            );
            return None;
        }
        if queue.capacity.is_some() {
            self.error(
                d,
                format!(
                    "queue `{}` takes what server `{}` drops off, all at once, so it can't have a `capacity`",
                    d.value, name.value
                ),
            );
            ok = false;
        }
        outputs.retain(|&c| c != index);
        if connected && outputs.is_empty() {
            self.error(
                name,
                format!(
                    "server `{}` drops parts off on `{}`, so the parts that carried them need another way out",
                    name.value, d.value
                ),
            );
            ok = false;
        }
        ok.then_some(Some(index))
    }

    /// How many of a component a kit takes: a whole number from 1, or a
    /// formula giving a plain number, read from the kit's timed part (#316).
    fn kit_count(
        &mut self,
        server: &Spanned<String>,
        part_type: &Spanned<String>,
        count: &Spanned<Scalar>,
        names: &Names,
    ) -> Option<KitCount> {
        match &count.value {
            Scalar::Number(n) if n.fract() == 0.0 && *n >= 1.0 && *n <= u32::MAX as f64 => {
                Some(KitCount::Fixed(*n as u32))
            }
            Scalar::Number(_) => {
                self.error(
                    count,
                    format!("a kit takes a whole number of `{}`, at least 1, or a formula like `cartons`", part_type.value),
                );
                None
            }
            Scalar::Text(text) => match formula::parse(text.trim(), names) {
                Ok((expr, FormulaKind::Number)) => Some(KitCount::Formula(expr)),
                Ok((_, kind)) => {
                    self.error(
                        count,
                        format!(
                            "server `{}` takes `{}` of `{}`, which gives {}: a count is a plain number, like `cartons` or `items / 12` (rounded)",
                            server.value,
                            text.trim(),
                            part_type.value,
                            kind.describe()
                        ),
                    );
                    None
                }
                Err(wrong) => {
                    let wrong = wrong.explained(|message| {
                        format!(
                            "server `{}` takes of `{}`: {message}",
                            server.value, part_type.value
                        )
                    });
                    self.wrong_formula(count, wrong);
                    None
                }
            },
        }
    }

    /// `max_wait` and `min_batch`: `Some(None)` when there are none, `None` on an error.
    fn batch_wait(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawServer,
    ) -> Option<Option<BatchWait>> {
        let Some(max_wait) = &s.max_wait else {
            if let Some(min) = &s.min_batch {
                self.error(
                    min,
                    "`min_batch` goes with `max_wait`: the fewest parts a batch starts with once it has waited that long".to_string(),
                );
                return None;
            }
            return Some(None);
        };
        let Some(batch) = &s.batch else {
            self.error(
                max_wait,
                format!(
                    "`max_wait` goes with `batch`: server `{}` doesn't collect batches",
                    name.value
                ),
            );
            return None;
        };
        let max_wait = self.duration(max_wait, true, "`max_wait`")?;
        let min = match &s.min_batch {
            None => 1,
            Some(min) if min.value.n == 0 || min.value.n > batch.value.n => {
                self.error(
                    min,
                    format!(
                        "`min_batch` is from 1 to the batch ({}): the fewest parts it starts with",
                        batch.value
                    ),
                );
                return None;
            }
            Some(min) => min.value.n,
        };
        Some(Some(BatchWait { max_wait, min }))
    }

    /// What a server does with its parts: one at a time, batches or kits.
    fn server_kind(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawServer,
        types: &Types,
        names: &Names,
    ) -> Option<ServerKind> {
        match (&s.batch, &s.assembles, &s.makes) {
            (Some(batch), Some(_), _) => {
                self.error(
                    batch,
                    format!("server `{}` can batch or assemble, not both", name.value),
                );
                None
            }
            (Some(batch), None, makes) => {
                if let Some(makes) = makes {
                    self.error(makes, "`makes` goes with `assembles`".to_string());
                    return None;
                }
                if batch.value.n == 0 {
                    self.error(
                        batch,
                        format!("server `{}` needs a batch of at least 1", name.value),
                    );
                    return None;
                }
                Some(ServerKind::Batch(batch.value.n))
            }
            (None, Some(assembles), makes) => {
                let recipe = match &assembles.value {
                    raw::RawAssembles::Recipe(recipe) => Some(recipe),
                    raw::RawAssembles::Word(w) if w == "group" => None,
                    raw::RawAssembles::Word(w) => {
                        self.error(
                            assembles,
                            format!("`assembles` is a kit, like `{{ frame: 1, wheel: 2 }}`, or `group` (the parts one split made), got `{w}`"),
                        );
                        return None;
                    }
                };
                let Some(makes) = makes else {
                    self.error(
                        name,
                        format!(
                            "server `{}` assembles parts; add `makes:` with the part type it makes",
                            name.value
                        ),
                    );
                    return None;
                };
                let what = format!("server `{}` makes", name.value);
                let made = self.part_type(makes, &makes.value, types, &what);
                let mut out = Vec::new();
                let mut ok = true;
                let by_group = recipe.is_none();
                // A group's kit is whatever its split made.
                if let Some(t) = s.keeps_clock_of.as_ref().filter(|_| by_group) {
                    let what = format!("server `{}` keeps the clock of", name.value);
                    let clock_of = self.part_type(t, &t.value, types, &what);
                    let makes = made?;
                    return clock_of.map(|e| ServerKind::Assembly {
                        recipe: Vec::new(),
                        makes,
                        clock_of: Some(e),
                        by_group,
                    });
                }
                if by_group {
                    return made.map(|makes| ServerKind::Assembly {
                        recipe: Vec::new(),
                        makes,
                        clock_of: None,
                        by_group,
                    });
                }
                let recipe = recipe.expect("not a group");
                for (part_type, count) in &recipe.0 {
                    let what = format!("server `{}` assembles", name.value);
                    let e = self.part_type(part_type, &part_type.value, types, &what);
                    let count = self.kit_count(name, part_type, count, names);
                    match (e, count) {
                        (Some(e), Some(count)) => out.push((e, count)),
                        _ => ok = false,
                    }
                }
                if recipe.0.is_empty() {
                    self.error(name, format!("server `{}` assembles nothing", name.value));
                    ok = false;
                }
                let clock_of = match &s.keeps_clock_of {
                    None => None,
                    Some(t) => {
                        let what = format!("server `{}` keeps the clock of", name.value);
                        match self.part_type(t, &t.value, types, &what) {
                            Some(e) if out.iter().any(|&(c, _)| c == e) => Some(e),
                            Some(_) => {
                                self.error(t, format!("`keeps_clock_of` names a part type in the kit, and `{}` isn't", t.value));
                                ok = false;
                                None
                            }
                            None => {
                                ok = false;
                                None
                            }
                        }
                    }
                };
                // A count from a formula reads the part the kit is timed from,
                // so the kit takes exactly one of those, collected first.
                let formula = ok
                    .then(|| {
                        recipe
                            .0
                            .iter()
                            .zip(&out)
                            .find(|(_, (_, c))| c.fixed().is_none())
                    })
                    .flatten();
                if let Some(((t, _), _)) = formula {
                    let lead = clock_of.and_then(|e| out.iter().find(|(c, _)| *c == e));
                    let clock = s.keeps_clock_of.as_ref().map_or("", |k| k.value.as_str());
                    match lead {
                        Some((_, KitCount::Fixed(1))) => {}
                        Some(_) => {
                            self.error(
                                t,
                                format!("server `{}` works out how many `{}` a kit takes from its `{clock}`, so the kit takes exactly 1 `{clock}`", name.value, t.value),
                            );
                            ok = false;
                        }
                        None => {
                            self.error(
                                t,
                                format!("server `{}` works out how many `{}` a kit takes from a formula, which reads the part the kit is timed from: add `keeps_clock_of:` with that part type (the order, say)", name.value, t.value),
                            );
                            ok = false;
                        }
                    }
                }
                let makes = made?;
                ok.then_some(ServerKind::Assembly {
                    recipe: out,
                    makes,
                    clock_of,
                    by_group: false,
                })
            }
            (None, None, Some(makes)) => {
                self.error(makes, "`makes` goes with `assembles`".to_string());
                None
            }
            (None, None, None) => {
                if let Some(t) = &s.keeps_clock_of {
                    self.error(t, "`keeps_clock_of` goes with `assembles`".to_string());
                    return None;
                }
                Some(ServerKind::Single)
            }
        }
    }

    /// A server's or a fleet's failures; `None` after an error. Only servers
    /// (`server` given, with what resolves resources) count parts, hold
    /// resources for repairs, or scrap.
    pub(super) fn failures(
        &mut self,
        owner: &str,
        list: &[raw::RawFailure],
        server: Option<(&Spanned<String>, &Scope)>,
    ) -> Option<Vec<Failure>> {
        let parts_allowed = server.is_some();
        let mut failures = Vec::new();
        let mut ok = true;
        for (j, f) in list.iter().enumerate() {
            self.check_name(&f.name);
            if list[..j].iter().any(|g| g.name.value == f.name.value) {
                self.error(
                    &f.name,
                    format!("{owner} has two failures named `{}`", f.name.value),
                );
            }
            let uptime = match f.counts {
                raw::FailureClock::Parts if !parts_allowed => {
                    self.error(
                        &f.name,
                        format!(
                            "{owner}'s failures count time (`busy_time` or `clock_time`), not parts"
                        ),
                    );
                    None
                }
                raw::FailureClock::Parts => {
                    let count = match &f.uptime.value {
                        Scalar::Number(n) if n.fract() == 0.0 && *n >= 0.0 => {
                            raw::RawCount::Fixed(*n as u64)
                        }
                        Scalar::Number(n) => raw::RawCount::Text(n.to_string()),
                        Scalar::Text(t) => match t.trim().parse::<u64>() {
                            Ok(n) => raw::RawCount::Fixed(n),
                            Err(_) => raw::RawCount::Text(t.clone()),
                        },
                    };
                    let at = Spanned {
                        value: count,
                        referenced: f.uptime.referenced,
                        defined: f.uptime.defined,
                    };
                    self.count(&at, "a failure's `uptime` in parts")
                        .map(Uptime::Parts)
                }
                _ => self.distribution(&f.uptime).map(Uptime::Time),
            };
            let downtime = self.distribution(&f.downtime);
            let needs = match server {
                _ if f.needs.0.is_empty() => Some(Vec::new()),
                None => {
                    self.error(
                        &f.needs.0[0].0,
                        format!("{owner}'s repairs hold no resources: only a server's failure takes `needs`"),
                    );
                    None
                }
                Some((name, scope)) => {
                    let units = self.resource_units(name, "needs for a repair", &f.needs, scope);
                    // Units that walk have a place; a repair doesn't send them anywhere yet.
                    if let Some(units) = &units
                        && let Some(&(r, _)) = units
                            .iter()
                            .find(|&&(r, _)| scope.raw.resources.0[r].1.walks.is_some())
                    {
                        self.error(
                            &f.needs.0[units.iter().position(|&(x, _)| x == r).expect("found")].0,
                            format!(
                                "resource `{}` walks between servers, and a repair can't send it yet: use a resource that doesn't walk",
                                scope.raw.resources.0[r].0.value
                            ),
                        );
                        None
                    } else {
                        units
                    }
                }
            };
            if server.is_none() && matches!(f.on_failure, raw::OnFailure::Scrap) {
                self.error(
                    &f.name,
                    format!("{owner}'s failures don't scrap: a vehicle's load waits for the repair (`resume` or `restart`)"),
                );
                ok = false;
            }
            match (uptime, downtime, needs) {
                (Some(uptime), Some(downtime), Some(needs)) => failures.push(Failure {
                    name: f.name.value.clone(),
                    uptime,
                    downtime,
                    clock: match f.counts {
                        raw::FailureClock::BusyTime => FailureClock::BusyTime,
                        raw::FailureClock::ClockTime => FailureClock::ClockTime,
                        raw::FailureClock::Parts => FailureClock::Parts,
                    },
                    on_failure: match f.on_failure {
                        raw::OnFailure::Resume => OnFailure::Resume,
                        raw::OnFailure::Restart => OnFailure::Restart,
                        raw::OnFailure::Scrap => OnFailure::Scrap,
                    },
                    needs,
                }),
                _ => ok = false,
            }
        }
        ok.then_some(failures)
    }

    /// A time distribution, the same for every part type or given per type.
    /// A changeover: one time for any change of part type, or a time per
    /// change written `from->to` (other changes take none).
    fn changeover(
        &mut self,
        server: &Spanned<String>,
        value: &Spanned<raw::RawPerType>,
        types: &Types,
    ) -> Option<Changeover> {
        match &value.value {
            raw::RawPerType::Same(v) => Some(Changeover::Any(self.distribution_at(value, v, "")?)),
            raw::RawPerType::ByType(map) => {
                let n = types.names.len();
                let mut pairs = vec![vec![None; n]; n];
                let mut ok = true;
                let what = format!("server `{}` has a changeover", server.value);
                for (key, v) in map {
                    let Some((from, to)) = key.split_once("->") else {
                        self.error(value, format!("`{key}` isn't a change of part type: write it like `standard->premium`"));
                        ok = false;
                        continue;
                    };
                    let from = self.part_type(value, from.trim(), types, &format!("{what} from"));
                    let to = self.part_type(value, to.trim(), types, &format!("{what} to"));
                    let d = self.distribution_at(value, v, &format!("`{key}`: "));
                    match (from, to, d) {
                        (Some(f), Some(t), Some(d)) if f != t => pairs[f][t] = Some(d),
                        (Some(_), Some(_), Some(_)) => {
                            self.error(
                                value,
                                format!("`{key}` isn't a change: it's the same part type"),
                            );
                            ok = false;
                        }
                        _ => ok = false,
                    }
                }
                ok.then_some(Changeover::Pairs(pairs))
            }
        }
    }
}

/// A queue's index in `Spec::conveyors`, and the queue.
pub(super) fn queue_index<'r>(raw: &'r RawModel, name: &str) -> Option<(usize, &'r raw::RawQueue)> {
    let k = raw.queues.0.iter().position(|(n, _)| n.value == name)?;
    Some((raw.conveyors.0.len() + k, &raw.queues.0[k].1))
}

//! Sources: what they create and when.

use serde_saphyr::Spanned;
use simulancer_engine::spec::{
    Arrivals, Expr, OrderQuantity, ReplayRows, Restock, Source, WhenBlocked,
};

use crate::data::{read_column, read_table};
use crate::formula::{self, Kind as FormulaKind, Names, Wrong};
use crate::raw::{self, RawModel, Scalar};
use crate::units::Dimension;

use super::tables::{column_name, shown};
use super::times::draws;
use super::{Builder, Links, Scope, Types};

impl Builder<'_> {
    /// The model's sources.
    pub(super) fn sources(&mut self, scope: &Scope, links: &Links) -> Vec<Source> {
        let raw = scope.raw;
        let mut sources = Vec::new();
        for (i, (name, s)) in raw.sources.0.iter().enumerate() {
            let creates = self.creates(name, &s.creates, &scope.types);
            let mut replay = None;
            if let (Some(f), None) = (&s.day_factor, &s.arrivals_per_hour) {
                self.error(
                    f,
                    format!(
                        "source `{}`: `day_factor` multiplies the rates of `arrivals_per_hour`, which this source doesn't have",
                        name.value
                    ),
                );
            }
            let interarrival = match (&s.interarrival, &s.arrivals_per_hour) {
                _ if s.restocks.is_some() => self.restock(name, s, raw).map(Arrivals::Restock),
                _ if s.arrival_times.is_some() => self
                    .arrival_times(
                        name,
                        s,
                        &scope.types,
                        scope.names.attributes,
                        creates.as_deref(),
                    )
                    .map(|(times, rows)| {
                        replay = rows;
                        Arrivals::Trace(times)
                    }),
                (Some(gap), None) => self.distribution(gap).map(Arrivals::Interarrival),
                (None, Some(profile)) => {
                    let day_factor = match &s.day_factor {
                        Some(f) => self.day_factor(name, f, &scope.names).map(Some),
                        None => Some(None),
                    };
                    self.arrival_profile(name, profile).zip(day_factor).map(
                        |((periods, weekly), day_factor)| Arrivals::Profile {
                            periods,
                            weekly,
                            day_factor,
                        },
                    )
                }
                (Some(gap), Some(_)) => {
                    self.error(
                        gap,
                        format!(
                            "source `{}` has both `interarrival` and `arrivals_per_hour`; keep one",
                            name.value
                        ),
                    );
                    None
                }
                (None, None) => {
                    self.error(
                        name,
                        format!(
                            "source `{}` needs `interarrival` (time between arrivals), `arrivals_per_hour` (a rate by time of day) or `restocks` (a queue it keeps stocked)",
                            name.value
                        ),
                    );
                    None
                }
            };
            let group = match &s.group {
                None => Some(None),
                Some(g) => self.count(g, "`group`").map(Some),
            };
            let sets = self.sets(&s.sets, &scope.names);
            let schedule = self.schedule_ref(name, &s.schedule, &scope.schedules);
            let output = links
                .ok
                .then(|| {
                    self.output_rule(scope, name, "source", &s.output, &links.source_outputs[i])
                })
                .flatten();
            if let (
                Some(creates),
                Some(interarrival),
                Some(group),
                Some((outputs, routing)),
                Some(schedule),
                Some(sets),
            ) = (creates, interarrival, group, output, schedule, sets)
            {
                sources.push(Source {
                    name: name.value.clone(),
                    creates,
                    arrivals: interarrival,
                    group,
                    when_blocked: match s.when_blocked {
                        raw::WhenBlocked::Wait => WhenBlocked::Wait,
                        raw::WhenBlocked::Drop => WhenBlocked::Drop,
                    },
                    outputs,
                    routing,
                    schedule,
                    sets,
                    signals: self.signals_sent(&s.signals, &scope.signals),
                    replay,
                });
            }
        }
        sources
    }

    /// `arrivals_per_hour`: periods of the day (`"12:00-14:00"`) with a rate
    /// each, as (start, end, parts per second) in seconds from midnight. A
    /// period that runs past midnight (`"22:00-02:00"`) is split in two.
    fn arrival_profile(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<raw::OrderedMap<Spanned<raw::RawRate>>>,
    ) -> Option<RateProfile> {
        if raw.value.0.iter().any(|(k, _)| k.value == "file") {
            return self.rate_file(source, raw);
        }
        let mut entries = Vec::new();
        let mut ok = true;
        for (period, rate) in &raw.value.0 {
            match &rate.value {
                raw::RawRate::Number(n) => entries.push((period, *n)),
                _ => {
                    self.error(
                        rate,
                        format!(
                            "the rate for `{}` is a number of arrivals per hour, like `\"{}\": 40` (or read the rates from a file: `{{ file: data/arrivals.csv, periods: hour, column: rate }}`)",
                            period.value, period.value
                        ),
                    );
                    ok = false;
                }
            }
        }
        if !ok {
            return None;
        }
        let periods = self.day_periods(entries.into_iter(), |period, rate| {
            (!(rate.is_finite() && rate >= 0.0))
                .then(|| format!("the rate for `{period}` must be zero or more arrivals per hour"))
        })?;
        self.some_arrivals(source, raw, periods.iter().map(|p| p.2))?;
        Some((
            periods
                .into_iter()
                .map(|(s, e, r, _)| (s, e, r / 3600.0))
                .collect(),
            false,
        ))
    }

    fn some_arrivals<T>(
        &mut self,
        source: &Spanned<String>,
        at: &Spanned<T>,
        mut rates: impl Iterator<Item = f64>,
    ) -> Option<()> {
        if rates.any(|r| r > 0.0) {
            return Some(());
        }
        self.error(
            at,
            format!(
                "source `{}` never has any arrivals: every rate is zero",
                source.value
            ),
        );
        None
    }

    /// `arrivals_per_hour: { file, periods, column | days }`: rates by
    /// period of the day from a data file, the same every day (`column`) or
    /// by weekday (`days: { mon: weekdays, sat: saturday }`) (#316).
    fn rate_file(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<raw::OrderedMap<Spanned<raw::RawRate>>>,
    ) -> Option<RateProfile> {
        use raw::RawRate;
        const WEEKDAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        let (mut file, mut periods, mut column, mut days) = (None, None, None, None);
        let mut ok = true;
        for (key, value) in &raw.value.0 {
            match (key.value.as_str(), &value.value) {
                ("file", RawRate::Text(t)) => file = Some((value, t)),
                ("periods", RawRate::Text(t)) => periods = Some((value, t)),
                ("column", RawRate::Text(t)) => column = Some((value, t)),
                ("days", RawRate::Map(m)) => days = Some((value, m)),
                ("file" | "periods" | "column", _) => {
                    let like = match key.value.as_str() {
                        "file" => "data/arrivals.csv",
                        "periods" => "hour",
                        _ => "rate",
                    };
                    self.error(value, format!("`{}` is a name, like `{like}`", key.value));
                    ok = false;
                }
                ("days", _) => {
                    self.error(value, "`days` gives each weekday its column, like `{ mon: weekdays, sat: saturday }`".to_string());
                    ok = false;
                }
                (k, _) => {
                    self.error(key, format!("rates from a file take `file`, `periods` and `column` or `days`; `{k}` isn't one of them"));
                    ok = false;
                }
            }
        }
        let (Some((file_at, file)), Some((periods_at, periods_column))) = (file, periods) else {
            if ok {
                self.error(raw, format!("source `{}` reads its rates from a file: add `periods:`, the file's column with the periods of the day (`08:00-09:00`)", source.value));
            }
            return None;
        };
        if column.is_some() == days.is_some() {
            if ok {
                self.error(raw, format!("source `{}` reads its rates from a file: add `column:` (the same rates every day) or `days:` (a column for each weekday, like `{{ mon: weekdays, sat: saturday }}`), one of them", source.value));
            }
            return None;
        }
        if !ok {
            return None;
        }
        let text = match read_table(self.data, file) {
            Ok(text) => text,
            Err(message) => {
                self.error(file_at, message);
                return None;
            }
        };
        let find = |b: &mut Self, name: &str, at: &dyn Fn(&mut Self, String)| {
            let found = text.header.iter().position(|h| column_name(h).0 == name);
            if found.is_none() {
                at(
                    b,
                    format!(
                        "{file} has no column `{name}` (columns: {})",
                        shown(&text.header)
                    ),
                );
            }
            found
        };
        let p = find(self, periods_column, &|b, m| b.error(periods_at, m))?;
        // Which column each day reads: (day, column, where it's written).
        let mut wanted: Vec<(usize, usize, Spanned<()>)> = Vec::new();
        let here = |referenced, defined| Spanned {
            value: (),
            referenced,
            defined,
        };
        match (column, days) {
            (Some((at, name)), _) => {
                let c = find(self, name, &|b, m| b.error(at, m))?;
                wanted.push((0, c, here(at.referenced, at.defined)));
            }
            (_, Some((_, days))) => {
                for (day, name) in &days.0 {
                    let Some(d) = WEEKDAYS.iter().position(|w| *w == day.value) else {
                        self.error(
                            day,
                            format!(
                                "`{}` isn't a weekday: use mon, tue, wed, thu, fri, sat or sun",
                                day.value
                            ),
                        );
                        ok = false;
                        continue;
                    };
                    match find(self, &name.value, &|b, m| b.error(name, m)) {
                        Some(c) => wanted.push((d, c, here(name.referenced, name.defined))),
                        None => ok = false,
                    }
                }
            }
            _ => unreachable!(),
        }
        if !ok {
            return None;
        }
        let weekly = days.is_some();
        // The periods, as written in the file, placed at `periods:` for messages.
        let rows: Vec<&Vec<String>> = text
            .rows
            .iter()
            .filter(|r| r.get(p).is_some_and(|f| !f.trim().is_empty()))
            .collect();
        let spans: Vec<Spanned<String>> = rows
            .iter()
            .map(|r| Spanned {
                value: r[p].trim().to_string(),
                referenced: periods_at.referenced,
                defined: periods_at.defined,
            })
            .collect();
        let mut out = Vec::new();
        for (day, c, at) in wanted {
            let mut values = Vec::with_capacity(rows.len());
            for (n, r) in rows.iter().enumerate() {
                let field = r.get(c).map_or("", |f| f.as_str());
                match text.number(field) {
                    Some(v) if v >= 0.0 => values.push(v),
                    _ => {
                        self.error(&at, format!("{file}, the row for `{}`: `{field}` in column `{}` isn't zero or more arrivals per hour", spans[n].value, column_name(&text.header[c]).0));
                        return None;
                    }
                }
            }
            let periods = self.day_periods(spans.iter().zip(values), |_, _| None)?;
            if weekly && periods.len() > spans.len() {
                self.error(&at, format!("{file}: by weekday, a period ends by midnight: split one that runs past it, like `22:00-02:00`, into `22:00-24:00` and the next day's `00:00-02:00`"));
                return None;
            }
            let offset = day as f64 * 24.0 * 3600.0;
            out.extend(
                periods
                    .into_iter()
                    .map(|(s, e, r, _)| (s + offset, e + offset, r / 3600.0)),
            );
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.some_arrivals(source, raw, out.iter().map(|p| p.2))?;
        Some((out, weekly))
    }

    /// A restocking source: the queue it keeps stocked, when and how much
    /// it orders, and the lead time.
    /// Arrival times replayed from a data file (`arrival_times`), in
    /// seconds from the start of the run, sorted.
    fn arrival_times(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawSource,
        types: &Types,
        attributes: &[(&str, FormulaKind)],
        creates: Option<&[(usize, f64)]>,
    ) -> Option<Replayed> {
        let at = s.arrival_times.as_ref()?;
        let mut ok = true;
        let args = &at.value;
        if args.quantity.is_some()
            && let Some(group) = &s.group
        {
            ok = false;
            self.error(
                group,
                format!(
                    "source `{}` reads each arrival's `quantity` from its file, so it has no `group`",
                    name.value
                ),
            );
        }
        for (field, present) in [
            (
                "interarrival",
                s.interarrival.as_ref().map(|v| (v.referenced, v.defined)),
            ),
            (
                "arrivals_per_hour",
                s.arrivals_per_hour
                    .as_ref()
                    .map(|v| (v.referenced, v.defined)),
            ),
            (
                "schedule",
                s.schedule.as_ref().map(|v| (v.referenced, v.defined)),
            ),
        ] {
            if let Some((referenced, defined)) = present {
                ok = false;
                self.error(
                    &Spanned { value: (), referenced, defined },
                    format!(
                        "source `{}` replays `arrival_times`, so it can't also have `{field}`: the file already says when parts come",
                        name.value
                    ),
                );
            }
        }
        if args.kind.is_some() || args.quantity.is_some() || !args.attributes.0.is_empty() {
            let rows = self.replay_rows(name, at, types, attributes, creates?);
            return rows.filter(|_| ok).map(|(t, r)| (t, Some(r)));
        }
        let scale = crate::expr::file_unit("arrival_times", args.unit.as_deref(), &self.defaults);
        let times = scale.and_then(|scale| {
            let mut times: Vec<f64> = read_column(self.data, &args.file, args.column.as_deref())?
                .into_iter()
                .map(|v| v * scale)
                .collect();
            times.sort_by(f64::total_cmp);
            Ok(times)
        });
        match times {
            Ok(times) if ok => Some((times.into(), None)),
            Ok(_) => None,
            Err(message) => {
                self.error(
                    at,
                    format!("`arrival_times` of source `{}`: {message}", name.value),
                );
                None
            }
        }
    }

    /// Replayed arrivals whose file says more than the times (#316): each
    /// row's part type, number of parts and attributes, read as a table
    /// with a header, rows sorted by time.
    fn replay_rows(
        &mut self,
        name: &Spanned<String>,
        at: &Spanned<raw::RawArrivalTimes>,
        types: &Types,
        attributes: &[(&str, FormulaKind)],
        creates: &[(usize, f64)],
    ) -> Option<(std::sync::Arc<[f64]>, std::sync::Arc<ReplayRows>)> {
        let args = &at.value;
        let what = format!("`arrival_times` of source `{}`", name.value);
        let scale =
            match crate::expr::file_unit("arrival_times", args.unit.as_deref(), &self.defaults) {
                Ok(scale) => scale,
                Err(message) => {
                    self.error(at, format!("{what}: {message}"));
                    return None;
                }
            };
        let table = match read_table(self.data, &args.file) {
            Ok(table) => table,
            Err(message) => {
                self.error(at, format!("{what}: {message}"));
                return None;
            }
        };
        let mut problems = Vec::new();
        let column = |c: &str, problems: &mut Vec<String>| {
            let found = table.header.iter().position(|h| h == c);
            if found.is_none() {
                problems.push(format!(
                    "{} has no column `{c}` (it has {})",
                    args.file,
                    table
                        .header
                        .iter()
                        .map(|h| format!("`{h}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
            found
        };
        let time_at = match &args.column {
            Some(c) => column(c, &mut problems),
            None => {
                problems.push(
                    "name the column of the times with `column`, as the file has others".into(),
                );
                None
            }
        };
        let type_at = args.kind.as_deref().map(|c| column(c, &mut problems));
        let quantity_at = args.quantity.as_deref().map(|c| column(c, &mut problems));
        let mut attribute_columns = Vec::new();
        for (attribute, c) in &args.attributes.0 {
            match attributes.iter().position(|(a, _)| *a == attribute.value) {
                Some(index) => {
                    let time = matches!(attributes[index].1, FormulaKind::Time);
                    if let Some(i) = column(c, &mut problems) {
                        attribute_columns.push((index, i, time));
                    }
                }
                None => problems.push(format!(
                    "`{}` isn't an attribute: declare it under `attributes`",
                    attribute.value
                )),
            }
        }
        // Each row: its time, then the rest, checked one by one; the first
        // bad row is reported.
        let mut rows: Vec<(f64, usize, u32, Vec<f64>)> = Vec::with_capacity(table.rows.len());
        if problems.is_empty()
            && let Some(time_at) = time_at
        {
            for (n, row) in table.rows.iter().enumerate() {
                let line = n + 2;
                let field = |i: usize| row.get(i).map(String::as_str).unwrap_or("");
                let number = |i: usize| table.number(field(i));
                let row_problem = (|| {
                    let time = number(time_at).filter(|t| *t >= 0.0).ok_or_else(|| {
                        format!(
                            "row {line}'s time `{}` isn't a number, zero or more",
                            field(time_at)
                        )
                    })?;
                    let entity = match type_at.flatten() {
                        None => creates[0].0,
                        Some(i) => match types.index.get(field(i)) {
                            Some(&e) if creates.iter().any(|(c, _)| *c == e) => e,
                            _ => {
                                let made: Vec<String> = creates
                                    .iter()
                                    .map(|(c, _)| format!("`{}`", types.names[*c]))
                                    .collect();
                                return Err(format!(
                                    "row {line}'s type `{}` isn't one the source creates (`creates` lists {})",
                                    field(i),
                                    made.join(", ")
                                ));
                            }
                        },
                    };
                    let quantity = match quantity_at.flatten() {
                        None => 1,
                        Some(i) => number(i)
                            .filter(|q| *q >= 0.0 && q.fract() == 0.0 && *q <= 1e6)
                            .ok_or_else(|| {
                                format!(
                                    "row {line}'s quantity `{}` isn't a whole number of parts",
                                    field(i)
                                )
                            })? as u32,
                    };
                    let mut values = Vec::with_capacity(attribute_columns.len());
                    for &(_, i, time) in &attribute_columns {
                        let v = number(i)
                            .ok_or_else(|| format!("row {line}'s `{}` isn't a number", field(i)))?;
                        values.push(if time { v * scale } else { v });
                    }
                    Ok((time * scale, entity, quantity, values))
                })();
                match row_problem {
                    Ok(r) => rows.push(r),
                    Err(message) => {
                        problems.push(message);
                        break;
                    }
                }
            }
            if rows.is_empty() && problems.is_empty() {
                problems.push(format!("{} has no rows", args.file));
            }
        }
        if !problems.is_empty() {
            for message in problems {
                self.error(at, format!("{what}: {message}"));
            }
            return None;
        }
        rows.sort_by(|a, b| a.0.total_cmp(&b.0));
        let times: Vec<f64> = rows.iter().map(|r| r.0).collect();
        let replay = ReplayRows {
            types: match type_at {
                Some(_) => rows.iter().map(|r| r.1).collect(),
                None => Vec::new(),
            },
            quantities: match quantity_at {
                Some(_) => rows.iter().map(|r| r.2).collect(),
                None => Vec::new(),
            },
            attributes: attribute_columns
                .iter()
                .enumerate()
                .map(|(k, &(a, _, _))| (a, rows.iter().map(|r| r.3[k]).collect()))
                .collect(),
        };
        Some((times.into(), std::sync::Arc::new(replay)))
    }

    fn restock(
        &mut self,
        name: &Spanned<String>,
        s: &raw::RawSource,
        raw: &RawModel,
    ) -> Option<Restock> {
        let what = format!(
            "source `{}` restocks a queue, so it can't also have",
            name.value
        );
        for (field, present) in [
            (
                "interarrival",
                s.interarrival.as_ref().map(|v| (v.referenced, v.defined)),
            ),
            (
                "arrivals_per_hour",
                s.arrivals_per_hour
                    .as_ref()
                    .map(|v| (v.referenced, v.defined)),
            ),
            ("group", s.group.as_ref().map(|v| (v.referenced, v.defined))),
            (
                "arrival_times",
                s.arrival_times.as_ref().map(|v| (v.referenced, v.defined)),
            ),
        ] {
            if let Some((referenced, defined)) = present {
                self.error(
                    &Spanned {
                        value: (),
                        referenced,
                        defined,
                    },
                    format!("{what} `{field}`: its orders bring its parts"),
                );
            }
        }
        let queue_name = s.restocks.as_ref().expect("caller checked");
        let queue = match raw
            .queues
            .0
            .iter()
            .position(|(n, _)| n.value == queue_name.value)
        {
            Some(j) => Some(raw.conveyors.0.len() + j),
            None => {
                self.error(
                    queue_name,
                    format!(
                        "`restocks` names a queue, and there's no queue `{}`",
                        queue_name.value
                    ),
                );
                None
            }
        };
        let reorder_point = match &s.reorder_point {
            Some(p) => Some(p.value.n),
            None => {
                self.error(
                    name,
                    format!(
                        "source `{}` needs a `reorder_point`: order when the stock falls to this",
                        name.value
                    ),
                );
                None
            }
        };
        let quantity = match (&s.order_quantity, &s.order_up_to) {
            (Some(q), None) if q.value.n >= 1 => Some(OrderQuantity::Fixed(q.value.n)),
            (Some(q), None) => {
                self.error(q, "`order_quantity` is at least 1 part".to_string());
                None
            }
            (None, Some(level)) => match reorder_point {
                Some(p) if level.value.n <= p => {
                    self.error(
                        level,
                        format!("`order_up_to` must be above the reorder point ({p})"),
                    );
                    None
                }
                _ => Some(OrderQuantity::UpTo(level.value.n)),
            },
            (Some(q), Some(_)) => {
                self.error(
                    q,
                    "give `order_quantity` (a fixed amount) or `order_up_to` (a level), not both"
                        .to_string(),
                );
                None
            }
            (None, None) => {
                self.error(name, format!("source `{}` needs `order_quantity` (parts per order) or `order_up_to` (a stock level)", name.value));
                None
            }
        };
        let lead_time = match &s.lead_time {
            Some(t) => self.distribution(t),
            None => {
                self.error(
                    name,
                    format!(
                        "source `{}` needs a `lead_time`: how long an order takes to come",
                        name.value
                    ),
                );
                None
            }
        };
        let review_every = match &s.review_every {
            None => Some(None),
            Some(t) => self
                .positive_quantity(t, Dimension::Time, "review_every")
                .and_then(|secs| self.fixed_time(t, secs, "`review_every`"))
                .map(Some),
        };
        Some(Restock {
            queue: queue?,
            reorder_point: reorder_point?,
            quantity: quantity?,
            lead_time: lead_time?,
            review_every: review_every?,
        })
    }

    /// What a source creates: (type, share) pairs, shares summing to 1.
    fn creates(
        &mut self,
        source: &Spanned<String>,
        creates: &Spanned<raw::RawCreates>,
        types: &Types,
    ) -> Option<Vec<(usize, f64)>> {
        let what = format!("source `{}` creates", source.value);
        match &creates.value {
            raw::RawCreates::One(name) => {
                Some(vec![(self.part_type(creates, name, types, &what)?, 1.0)])
            }
            raw::RawCreates::List(names) => {
                if names.is_empty() {
                    self.error(
                        creates,
                        format!("source `{}` creates nothing", source.value),
                    );
                    return None;
                }
                let share = 1.0 / names.len() as f64;
                let mut out = Vec::new();
                let mut ok = true;
                for name in names {
                    match self.part_type(creates, name, types, &what) {
                        Some(e) if out.iter().any(|&(f, _)| f == e) => {
                            self.error(creates, format!("`{name}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => out.push((e, share)),
                        None => ok = false,
                    }
                }
                ok.then_some(out)
            }
            raw::RawCreates::Mix(mix) => {
                let mut out = Vec::new();
                let mut ok = true;
                for (name, share) in mix {
                    match self.part_type(creates, name, types, &what) {
                        Some(e) if out.iter().any(|&(f, _)| f == e) => {
                            self.error(creates, format!("`{name}` is listed twice"));
                            ok = false;
                        }
                        Some(e) => out.push((e, share.n)),
                        None => ok = false,
                    }
                    if !(share.is_finite() && share.n > 0.0) {
                        self.error(
                            creates,
                            format!("the share of `{name}` must be greater than zero"),
                        );
                        ok = false;
                    }
                }
                if mix.is_empty() {
                    self.error(
                        creates,
                        format!("source `{}` creates nothing", source.value),
                    );
                    return None;
                }
                let sum: f64 = out.iter().map(|(_, s)| s).sum();
                if ok && (sum - 1.0).abs() > 1e-6 {
                    self.error(
                        creates,
                        format!(
                            "the shares of the part types source `{}` creates add up to {sum}, not 1",
                            source.value
                        ),
                    );
                    ok = false;
                }
                ok.then_some(out)
            }
        }
    }

    /// A source's `day_factor`: a plain-number formula of the date, the
    /// weekday and the variables' starting values, worked out at midnight.
    fn day_factor(
        &mut self,
        source: &Spanned<String>,
        raw: &Spanned<Scalar>,
        names: &Names,
    ) -> Option<Expr> {
        let text = match &raw.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let what = format!("source `{}`: `day_factor`", source.value);
        // It's worked out once a day, for no part: what changes within a
        // day, or belongs to a part or an object, has no place in it.
        let no_part = Names {
            attributes: &[],
            entities: &[],
            variables: names.variables,
            tables: &[],
            objects: &[],
            readings: names.readings,
            first_day: names.first_day,
        };
        let words: Vec<&str> = text
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .collect();
        if let Some(w) = ["now", "time_of_day"].iter().find(|w| words.contains(w)) {
            let message = format!(
                "{what} is worked out once a day, at midnight, so it can't read `{w}`: for rates by time of day, use the periods of `arrivals_per_hour`"
            );
            self.wrong_formula(raw, Wrong::word(message, &text, w));
            return None;
        }
        let (expr, kind) = match formula::parse(&text, &no_part) {
            Ok(parsed) => parsed,
            Err(wrong) => {
                let wrong = wrong.explained(|message| {
                    format!(
                        "{what}: {message} (it reads the date, `weekday` and the variables, not a part or an object)"
                    )
                });
                self.wrong_formula(raw, wrong);
                return None;
            }
        };
        if kind != FormulaKind::Number {
            self.error(
                raw,
                format!(
                    "{what} is a plain number that multiplies the rates, like `\"if(day_of_month <= 5, 1.4, 1)\"`, not {}",
                    kind.describe()
                ),
            );
            return None;
        }
        if draws(&expr) {
            self.error(
                raw,
                format!("{what} can't draw at random: it's the same in every replication"),
            );
            return None;
        }
        // A variable some `sets` changes has no one value at midnight.
        for (i, name) in names.variables.iter().enumerate() {
            if expr.any(&mut |x| *x == Expr::Variable(i))
                && let Some(Err(object)) = self.constants.get(*name)
            {
                let object = object.clone();
                self.error(
                    raw,
                    format!(
                        "{what} reads the variable `{name}`, which `{object}` changes as the model runs: it can only read a variable's starting value"
                    ),
                );
                return None;
            }
        }
        Some(expr)
    }
}

/// Arrival rates by period (start, end, parts per second), and whether they repeat weekly.
type RateProfile = (Vec<(f64, f64, f64)>, bool);

/// The model's part types, for checking names given per type.
/// Replayed arrival times, and what else the file's rows say.
type Replayed = (std::sync::Arc<[f64]>, Option<std::sync::Arc<ReplayRows>>);

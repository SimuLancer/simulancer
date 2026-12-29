//! The model's own measures (`measures:`).

use std::collections::HashMap;

use serde_saphyr::Spanned;
use simulancer_engine::spec::{MAX_TIMED, Measure, MeasureKind, PartFilter, Place};

use crate::formula::{self, Kind as FormulaKind, Names};
use crate::raw::{self, RawModel, Scalar};

use super::times::{draws, reads_a_part, reads_now};
use super::{Builder, Kind, Object, Scope, Types};

impl Builder<'_> {
    /// The model's own measures (`measures:`).
    pub(super) fn measures(&mut self, scope: &Scope) -> Vec<Measure> {
        let Scope {
            raw,
            objects,
            types,
            names,
            ..
        } = scope;
        let mut out = Vec::new();
        let mut timed = 0;
        for (name, m) in &raw.measures.0 {
            self.check_name(name);
            self.check_no_hyphen(name);
            if let Some(existing) = objects.get(name.value.as_str()) {
                self.error(
                    name,
                    format!(
                        "`{}` is already used by a {}; a measure needs a name of its own, since results name objects and measures the same way",
                        name.value,
                        existing.kind.describe()
                    ),
                );
            }
            if let Some(track) = &m.track {
                if let Some(kind) = self.track_measure(names, name, m, track) {
                    out.push(Measure {
                        name: name.value.clone(),
                        kind,
                    });
                }
                continue;
            }
            if let Some(record) = &m.record {
                let kind = if m.from.is_some()
                    || m.to.is_some()
                    || m.count.is_some()
                    || m.level.is_some()
                {
                    self.error(
                        name,
                        format!(
                            "measure `{}` mixes kinds: it has either `from` and `to`, or `count`, or `level`, or `record` and `at`; make one measure of each",
                            name.value
                        ),
                    );
                    None
                } else {
                    self.record_measure(scope, name, m, record)
                };
                if let Some(kind) = kind {
                    out.push(Measure {
                        name: name.value.clone(),
                        kind,
                    });
                }
                continue;
            }
            if let Some(at) = &m.at {
                self.error(
                    at,
                    format!(
                        "measure `{}` has `at` but no `record`: it records a formula, like `now - due`, as parts leave `at`",
                        name.value
                    ),
                );
                continue;
            }
            let kind = match (&m.from, &m.to, &m.count, &m.level) {
                (Some(from), Some(to), None, None) => {
                    let from = self.measure_place(raw, objects, name, from, "from");
                    let to = self.measure_places(raw, objects, name, to, "to");
                    let slot = timed;
                    timed += 1;
                    if slot == MAX_TIMED {
                        self.error(
                            name,
                            format!(
                                "a model can have at most {MAX_TIMED} measures of the time between two points"
                            ),
                        );
                    }
                    match (from, to, self.part_filter(name, m, types, names)) {
                        (Some(from), Some(to), Some(filter)) => Some(MeasureKind::Between {
                            from,
                            to,
                            slot,
                            filter,
                        }),
                        _ => None,
                    }
                }
                (None, None, Some(at), None) => {
                    let at = self.measure_places(raw, objects, name, at, "count");
                    match (at, self.part_filter(name, m, types, names)) {
                        (Some(at), Some(filter)) => Some(MeasureKind::Count { at, filter }),
                        _ => None,
                    }
                }
                (None, None, None, Some(level)) => {
                    let mut places = Vec::new();
                    let mut ok = true;
                    for object in &level.value.0 {
                        let at = Spanned {
                            value: object.clone(),
                            referenced: level.referenced,
                            defined: level.defined,
                        };
                        match self.measure_place(raw, objects, name, &at, "level") {
                            Some(p) if places.contains(&p) => {
                                self.error(
                                    level,
                                    format!("measure `{}`: `{object}` is listed twice", name.value),
                                );
                                ok = false;
                            }
                            Some(p) => places.push(p),
                            None => ok = false,
                        }
                    }
                    if level.value.0.is_empty() {
                        self.error(
                            level,
                            format!(
                                "measure `{}`: `level` lists at least one server, queue, conveyor or transport",
                                name.value
                            ),
                        );
                        ok = false;
                    }
                    for (key, given) in [("of", m.of.is_some()), ("when", m.when.is_some())] {
                        if given {
                            self.error(
                                name,
                                format!(
                                    "measure `{}`: a level counts every part, so it takes no `{key}`",
                                    name.value
                                ),
                            );
                            ok = false;
                        }
                    }
                    ok.then_some(MeasureKind::Level { places })
                }
                (Some(from), None, None, None) => {
                    self.error(
                        from,
                        format!(
                            "measure `{}` has `from` but no `to`: it measures the time from entering `from` until leaving `to`",
                            name.value
                        ),
                    );
                    None
                }
                (None, Some(to), None, None) => {
                    self.error(
                        to,
                        format!(
                            "measure `{}` has `to` but no `from`: it measures the time from entering `from` until leaving `to`",
                            name.value
                        ),
                    );
                    None
                }
                (None, None, None, None) => {
                    self.error(
                        name,
                        format!(
                            "measure `{}` needs `from` and `to` (the time between two points), `count` (parts through an object), `level` (parts in some objects together) or `record` and `at` (a formula for each part)",
                            name.value
                        ),
                    );
                    None
                }
                _ => {
                    self.error(
                        name,
                        format!(
                            "measure `{}` mixes kinds: it has either `from` and `to`, or `count`, or `level`; make one measure of each",
                            name.value
                        ),
                    );
                    None
                }
            };
            if let Some(kind) = kind {
                out.push(Measure {
                    name: name.value.clone(),
                    kind,
                });
            }
        }
        out
    }

    /// A measure that follows a formula over time (`track`): the variables
    /// and the parts in servers and connections (`press_in.parts`).
    fn track_measure(
        &mut self,
        names: &Names,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        track: &Spanned<Scalar>,
    ) -> Option<MeasureKind> {
        let others = [
            ("from", m.from.is_some()),
            ("to", m.to.is_some()),
            ("count", m.count.is_some()),
            ("level", m.level.is_some()),
            ("record", m.record.is_some()),
            ("at", m.at.is_some()),
            ("of", m.of.is_some()),
            ("when", m.when.is_some()),
        ];
        if let Some((key, _)) = others.iter().find(|(_, there)| *there) {
            self.error(
                track,
                format!(
                    "measure `{}` follows a formula over time (`track`), so it takes no `{key}`: it doesn't follow parts, and its formula says what it counts",
                    name.value
                ),
            );
            return None;
        }
        let text = match &track.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let (expr, kind) = match formula::parse(&text, names) {
            Ok(parsed) => parsed,
            Err(wrong) => {
                self.wrong_formula(track, wrong);
                return None;
            }
        };
        let problem = if draws(&expr) {
            Some("can't draw at random, since measuring never changes what happens")
        } else if reads_a_part(&expr) {
            Some(
                "follows the model over time, so it reads variables and the parts in objects (`press_in.parts`), not a part's attributes, type or table values",
            )
        } else if reads_now(&expr) {
            Some(
                "can't read `now` or the date: it's followed between events, when what it reads changes",
            )
        } else {
            None
        };
        if let Some(problem) = problem {
            self.error(
                track,
                format!("measure `{}`: `track` {problem}", name.value),
            );
            return None;
        }
        Some(MeasureKind::Track {
            value: expr,
            time: kind == FormulaKind::Time,
            share: kind == FormulaKind::Truth,
            formula: text.trim().to_string(),
        })
    }

    /// A measure that records a formula (`record`) as parts leave `at`.
    fn record_measure(
        &mut self,
        scope: &Scope,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        record: &Spanned<Scalar>,
    ) -> Option<MeasureKind> {
        let Scope {
            raw,
            objects,
            types,
            names,
            ..
        } = scope;
        let Some(at) = &m.at else {
            self.error(
                record,
                format!(
                    "measure `{}` records a formula, and needs `at`: the object parts leave (or the sink they reach) when it's recorded",
                    name.value
                ),
            );
            return None;
        };
        let place = self.measure_place(raw, objects, name, at, "at");
        let text = match &record.value {
            Scalar::Number(n) => n.to_string(),
            Scalar::Text(t) => t.clone(),
        };
        let value = match formula::parse(&text, names) {
            Ok((expr, _)) if draws(&expr) => {
                self.error(
                    record,
                    format!(
                        "measure `{}`: `record` can't draw at random, since measuring never changes what happens",
                        name.value
                    ),
                );
                None
            }
            Ok((_, FormulaKind::Truth)) => {
                self.error(
                    record,
                    format!(
                        "`record` is a value, like `now - due` or `rework`, but `{}` is a condition; to count the parts it holds for, use `count` with `when`",
                        text.trim()
                    ),
                );
                None
            }
            Ok((expr, kind)) => Some((expr, kind == FormulaKind::Time)),
            Err(wrong) => {
                self.wrong_formula(record, wrong);
                None
            }
        };
        let filter = self.part_filter(name, m, types, names);
        match (place, value, filter) {
            (Some(at), Some((value, time)), Some(filter)) => Some(MeasureKind::Record {
                at,
                value,
                time,
                formula: text.trim().to_string(),
                filter,
            }),
            _ => None,
        }
    }

    /// One object, or a list of different ones, for `to` and `count`.
    fn measure_places(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        name: &Spanned<String>,
        list: &Spanned<raw::RawNames>,
        key: &str,
    ) -> Option<Vec<Place>> {
        if list.value.0.is_empty() {
            self.error(
                list,
                format!(
                    "measure `{}`: `{key}` names at least one object",
                    name.value
                ),
            );
            return None;
        }
        let mut places = Vec::new();
        let mut ok = true;
        for object in &list.value.0 {
            let at = Spanned {
                value: object.clone(),
                referenced: list.referenced,
                defined: list.defined,
            };
            match self.measure_place(raw, objects, name, &at, key) {
                Some(p) if places.contains(&p) => {
                    self.error(
                        list,
                        format!("measure `{}`: `{object}` is listed twice", name.value),
                    );
                    ok = false;
                }
                Some(p) => places.push(p),
                None => ok = false,
            }
        }
        ok.then_some(places)
    }

    /// The object a measure's `what` (`from`, `to`, `count`, `level` or `at`) names.
    fn measure_place(
        &mut self,
        raw: &RawModel,
        objects: &HashMap<&str, Object>,
        name: &Spanned<String>,
        at: &Spanned<String>,
        what: &str,
    ) -> Option<Place> {
        // Connections are indexed in `Spec::conveyors` as conveyors, then queues, then transports.
        let found = objects.get(at.value.as_str());
        let place = found.and_then(|o| match o.kind {
            Kind::Source => Some(Place::Source(o.index)),
            Kind::Server => Some(Place::Server(o.index)),
            Kind::Conveyor => Some(Place::Conveyor(o.index)),
            Kind::Queue => Some(Place::Conveyor(raw.conveyors.0.len() + o.index)),
            Kind::Transport => Some(Place::Conveyor(
                raw.conveyors.0.len() + raw.queues.0.len() + o.index,
            )),
            Kind::Sink => Some(Place::Sink(o.index)),
            Kind::Fleet | Kind::Resource => None,
        });
        let problem = match (place, what) {
            (Some(Place::Sink(_)), "from") => Some(format!(
                "measure `{}`: `from` can't be sink `{}`: parts end there",
                name.value, at.value
            )),
            (Some(Place::Source(_) | Place::Sink(_)), "level") => Some(format!(
                "measure `{}`: `level` lists servers, queues, conveyors and transports, and `{}` is a {}",
                name.value,
                at.value,
                found.expect("found").kind.describe()
            )),
            (Some(_), _) => None,
            (None, _) => Some(match found {
                Some(o) => format!(
                    "measure `{}`: `{what}` names a source, server, conveyor, queue, transport or sink, and `{}` is a {}",
                    name.value,
                    at.value,
                    o.kind.describe()
                ),
                None => format!(
                    "measure `{}`: `{what}` names an object, and there's no `{}`",
                    name.value, at.value
                ),
            }),
        };
        match problem {
            Some(message) => {
                self.error(at, message);
                None
            }
            None => place,
        }
    }

    /// Which parts a measure counts: `of` (part types) and `when` (a condition).
    fn part_filter(
        &mut self,
        name: &Spanned<String>,
        m: &raw::RawMeasure,
        types: &Types,
        names: &Names,
    ) -> Option<PartFilter> {
        let mut filter = PartFilter::default();
        let mut ok = true;
        if let Some(of) = &m.of {
            if of.value.0.is_empty() {
                self.error(
                    of,
                    format!(
                        "measure `{}`: `of` lists at least one part type",
                        name.value
                    ),
                );
                ok = false;
            }
            for t in &of.value.0 {
                match self.part_type(of, t, types, &format!("measure `{}` is of", name.value)) {
                    Some(e) if !filter.types.contains(&e) => filter.types.push(e),
                    Some(_) => {}
                    None => ok = false,
                }
            }
        }
        if let Some(when) = &m.when {
            let text = match &when.value {
                Scalar::Number(n) => n.to_string(),
                Scalar::Text(t) => t.clone(),
            };
            match formula::parse(&text, names) {
                Ok((expr, FormulaKind::Truth)) if draws(&expr) => {
                    self.error(
                        when,
                        format!(
                            "measure `{}`: `when` can't draw at random, since measuring never changes what happens",
                            name.value
                        ),
                    );
                    ok = false;
                }
                Ok((expr, FormulaKind::Truth)) => filter.when = Some(expr),
                Ok((_, kind)) => {
                    self.error(
                        when,
                        format!(
                            "`when` is a condition, like `rework >= 1`, but `{}` is {}",
                            text.trim(),
                            kind.describe()
                        ),
                    );
                    ok = false;
                }
                Err(wrong) => {
                    self.wrong_formula(when, wrong);
                    ok = false;
                }
            }
        }
        ok.then_some(filter)
    }
}

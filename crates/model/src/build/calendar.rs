//! Days and weeks: schedules, capacities by time of day, breaks, dates.

use serde_saphyr::Spanned;
use simulancer_engine::SimTime;
use simulancer_engine::spec::{CapacityProfile, Schedule};

use crate::raw::{self, RawModel};
use crate::units::Dimension;

use super::Builder;

impl Builder<'_> {
    /// The model's schedules. They have their own namespace: only `schedule:`
    /// fields name them.
    pub(super) fn schedules(&mut self, raw: &RawModel) -> Vec<Schedule> {
        let mut schedules = Vec::new();
        for (name, s) in &raw.schedules.0 {
            self.check_name(name);
            if let Some(periods) = self.schedule(name, s) {
                schedules.push(Schedule {
                    name: name.value.clone(),
                    periods,
                    finish_work: s.finish_work,
                });
            }
        }
        schedules
    }

    /// Periods of the day (`"12:00-14:00"`) with a value each, as (start,
    /// end, value, where it's written) in seconds from midnight, sorted. A
    /// period that runs past midnight (`"22:00-02:00"`) is split in two.
    /// `bad_value` says what's wrong with a value, if anything.
    pub(super) fn day_periods<'a>(
        &mut self,
        entries: impl Iterator<Item = (&'a Spanned<String>, f64)>,
        bad_value: impl Fn(&str, f64) -> Option<String>,
    ) -> Option<DayPeriods<'a>> {
        let clock = |text: &str, end: bool| -> Option<f64> {
            let (h, m) = text.trim().split_once(':')?;
            let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
            let valid = m <= 59 && h < 24 || (end && h == 24 && m == 0);
            valid.then_some(f64::from(h * 3600 + m * 60))
        };
        let mut ok = true;
        let mut periods = Vec::new();
        for (period, value) in entries {
            let parsed = period
                .value
                .split_once('-')
                .and_then(|(a, b)| Some((clock(a, false)?, clock(b, true)?)));
            let Some((start, end)) = parsed else {
                self.error(
                    period,
                    format!(
                        "`{}` isn't a time of day: write it like `12:00-14:00`",
                        period.value
                    ),
                );
                ok = false;
                continue;
            };
            if let Some(message) = bad_value(&period.value, value) {
                self.error(period, message);
                ok = false;
                continue;
            }
            if start < end {
                periods.push((start, end, value, period));
            } else if start > end {
                periods.push((start, 24.0 * 3600.0, value, period));
                periods.push((0.0, end, value, period));
            } else {
                self.error(
                    period,
                    format!("`{}` starts and ends at the same time", period.value),
                );
                ok = false;
            }
        }
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in periods.windows(2) {
            if w[1].0 < w[0].1 {
                self.error(
                    w[1].3,
                    format!("`{}` overlaps `{}`", w[1].3.value, w[0].3.value),
                );
                ok = false;
            }
        }
        ok.then_some(periods)
    }

    /// A server's or resource's `capacity`: a whole number (at least 1), or
    /// periods of the day with a whole number each (zero outside them).
    /// Gives the most it ever is, and the profile for periods.
    pub(super) fn capacity(
        &mut self,
        what: &str,
        raw: &Spanned<raw::RawCapacity>,
    ) -> Option<(u32, Option<CapacityProfile>)> {
        let periods = match &raw.value {
            raw::RawCapacity::Fixed(n) => {
                return match u32::try_from(*n) {
                    Ok(0) | Err(_) => {
                        self.error(raw, format!("{what} needs a capacity of at least 1"));
                        None
                    }
                    Ok(n) => Some((n, None)),
                };
            }
            raw::RawCapacity::ByTime(periods) => periods,
            raw::RawCapacity::Formula(_) => unreachable!("worked out by `RawModel::numbers`"),
        };
        if periods.is_empty() {
            self.error(
                raw,
                format!(
                    "{what} needs a capacity: a number, or periods of the day with a number each"
                ),
            );
            return None;
        }
        let periods = self.day_periods(periods.iter().map(|(p, v)| (p, v.n)), |period, n| {
            (!(n.is_finite() && n >= 0.0 && n.fract() == 0.0 && n <= f64::from(u32::MAX))).then(
                || format!("the capacity for `{period}` must be a whole number, zero or more"),
            )
        })?;
        let max = periods.iter().map(|p| p.2 as u32).max().unwrap_or(0);
        if max == 0 {
            self.error(
                raw,
                format!("{what} never has any capacity: every period's is zero"),
            );
            return None;
        }
        let micros = |secs: f64| SimTime::from_micros(secs as i64 * 1_000_000);
        let profile = CapacityProfile {
            periods: periods
                .into_iter()
                .map(|(s, e, n, _)| (micros(s), micros(e), n as u32))
                .collect(),
        };
        Some((max, Some(profile)))
    }

    /// Breaks taken in turn (#315): from each time in `at`, the units go one
    /// after the other, each for `duration`, so `capacity` minus those on
    /// break are on duty. Worked out as a capacity by time of day.
    pub(super) fn breaks(
        &mut self,
        what: &str,
        name: &Spanned<String>,
        capacity: u32,
        raw: &Spanned<raw::RawBreaks>,
    ) -> Option<CapacityProfile> {
        const DAY: i64 = 24 * 3600;
        let duration =
            self.positive_quantity(&raw.value.duration, Dimension::Time, "a break's duration")?;
        let duration = (duration * 1e6).round() as i64;
        let turns = duration.checked_mul(i64::from(capacity));
        if turns.is_none_or(|t| t > DAY * 1_000_000) {
            self.error(
                &raw.value.duration,
                format!(
                    "{what} `{}`: {capacity} breaks this long in turn last more than a day",
                    name.value
                ),
            );
            return None;
        }
        let at = &raw.value.at;
        if at.value.0.is_empty() {
            self.error(
                at,
                format!(
                    "{what} `{}`: `at` lists at least one time of day",
                    name.value
                ),
            );
            return None;
        }
        let mut starts = Vec::new();
        for text in &at.value.0 {
            let clock = text.trim().split_once(':').and_then(|(h, m)| {
                let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
                (h < 24 && m <= 59).then_some((h * 3600 + m * 60) * 1_000_000)
            });
            match clock {
                Some(t) if starts.contains(&t) => {
                    self.error(at, format!("`{text}` is listed twice"));
                    return None;
                }
                Some(t) => starts.push(t),
                None => {
                    self.error(
                        at,
                        format!("`{text}` isn't a time of day: write it as HH:MM, like \"10:30\""),
                    );
                    return None;
                }
            }
        }
        // From each start, one unit is away until all have been: windows
        // within one day (split at midnight).
        let day = DAY * 1_000_000;
        let turns = duration * i64::from(capacity);
        let mut windows = Vec::new();
        for &s in &starts {
            if s + turns <= day {
                windows.push((s, s + turns));
            } else {
                windows.push((s, day));
                windows.push((0, s + turns - day));
            }
        }
        let mut cuts: Vec<i64> = windows
            .iter()
            .flat_map(|&(a, b)| [a, b])
            .chain([0, day])
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut periods: Vec<(SimTime, SimTime, u32)> = Vec::new();
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let away = windows.iter().filter(|&&(s, e)| s <= a && b <= e).count() as u32;
            let on = capacity.saturating_sub(away);
            match periods.last_mut() {
                Some(last) if last.2 == on => last.1 = SimTime::from_micros(b),
                _ => periods.push((SimTime::from_micros(a), SimTime::from_micros(b), on)),
            }
        }
        Some(CapacityProfile { periods })
    }

    pub(super) fn schedule_ref(
        &mut self,
        object: &Spanned<String>,
        schedule: &Option<Spanned<String>>,
        names: &[&str],
    ) -> Option<Option<usize>> {
        let Some(schedule) = schedule else {
            return Some(None);
        };
        match names.iter().position(|n| *n == schedule.value) {
            Some(i) => Some(Some(i)),
            None => {
                let known = if names.is_empty() {
                    "none".to_string()
                } else {
                    names
                        .iter()
                        .map(|n| format!("`{n}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                self.error(
                    schedule,
                    format!(
                        "`{}` follows schedule `{}`, which isn't listed under `schedules` (schedules: {known})",
                        object.value, schedule.value
                    ),
                );
                None
            }
        }
    }

    /// A schedule's working periods within the week (see [`Schedule`]).
    fn schedule(
        &mut self,
        name: &Spanned<String>,
        raw: &raw::RawSchedule,
    ) -> Option<Vec<(SimTime, SimTime)>> {
        const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
        const DAY: i64 = 24 * 3600 * 1_000_000;
        let week = Schedule::WEEK.as_micros();
        let mut ok = true;
        let days: Vec<usize> = match &raw.days {
            None => (0..7).collect(),
            Some(days) => {
                let mut out = Vec::new();
                for d in &days.value {
                    match DAYS.iter().position(|x| x.eq_ignore_ascii_case(d.trim())) {
                        Some(i) if out.contains(&i) => {
                            self.error(days, format!("`{d}` is listed twice"));
                            ok = false;
                        }
                        Some(i) => out.push(i),
                        None => {
                            self.error(
                                days,
                                format!("`{d}` isn't a day: use mon, tue, wed, thu, fri, sat, sun"),
                            );
                            ok = false;
                        }
                    }
                }
                if days.value.is_empty() {
                    self.error(days, format!("schedule `{}` has no days", name.value));
                    ok = false;
                }
                out
            }
        };
        if raw.shifts.value.is_empty() {
            self.error(
                &raw.shifts,
                format!("schedule `{}` has no shifts", name.value),
            );
            return None;
        }
        let clock = |text: &str, end: bool| -> Option<i64> {
            let (h, m) = text.trim().split_once(':')?;
            let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
            let valid = (0..=59).contains(&m) && (0..24).contains(&h) || (end && h == 24 && m == 0);
            valid.then_some((h * 60 + m) * 60 * 1_000_000)
        };
        let mut periods: Vec<(i64, i64)> = Vec::new();
        for shift in &raw.shifts.value {
            let parsed = shift
                .split_once('-')
                .and_then(|(a, b)| Some((clock(a, false)?, clock(b, true)?)));
            let Some((start, end)) = parsed else {
                self.error(
                    &raw.shifts,
                    format!("`{shift}` isn't a shift: write it like `06:00-14:00`"),
                );
                ok = false;
                continue;
            };
            if start == end {
                self.error(
                    &raw.shifts,
                    format!(
                        "`{shift}` starts and ends at the same time; `00:00-24:00` is a whole day"
                    ),
                );
                ok = false;
                continue;
            }
            for &d in &days {
                let s = d as i64 * DAY + start;
                // Ending at or before its start: the shift ends the next day.
                let e = d as i64 * DAY + end + if end <= start { DAY } else { 0 };
                if e > week {
                    periods.push((s, week));
                    periods.push((0, e - week));
                } else {
                    periods.push((s, e));
                }
            }
        }
        if !ok {
            return None;
        }
        // Sorted, overlapping or touching periods merged.
        periods.sort();
        let mut merged: Vec<(i64, i64)> = Vec::new();
        for (s, e) in periods {
            match merged.last_mut() {
                Some(last) if s <= last.1 => last.1 = last.1.max(e),
                _ => merged.push((s, e)),
            }
        }
        Some(
            merged
                .into_iter()
                .map(|(s, e)| (SimTime::from_micros(s), SimTime::from_micros(e)))
                .collect(),
        )
    }

    /// `experiment.starts_on`: a date, `2027-03-01`, that is a Monday (runs
    /// start on a Monday at 00:00, as schedules and `weekday` read them), in
    /// days from 1970-01-01.
    pub(super) fn first_day(&mut self, date: &Spanned<String>) -> Option<i64> {
        use simulancer_engine::spec::{civil_from_days, days_from_civil, days_in_month};
        let text = date.value.trim();
        let parts: Vec<&str> = text.split('-').collect();
        let parsed = match parts.as_slice() {
            [y, m, d] if y.len() == 4 && m.len() == 2 && d.len() == 2 => {
                match (y.parse::<i64>(), m.parse::<u32>(), d.parse::<u32>()) {
                    (Ok(y), Ok(m), Ok(d))
                        if (1..=12).contains(&m) && d >= 1 && d <= days_in_month(y, m) =>
                    {
                        Some(days_from_civil(y, m, d))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(days) = parsed else {
            self.error(
                date,
                format!(
                    "`starts_on` is a date written year-month-day, like `2027-03-01`, not `{text}`"
                ),
            );
            return None;
        };
        // 1970-01-01 was a Thursday: Monday is 0 here.
        let weekday = (days + 3).rem_euclid(7);
        if weekday != 0 {
            let show = |d: i64| {
                let (y, m, d) = civil_from_days(d);
                format!("{y:04}-{m:02}-{d:02}")
            };
            const NAMES: [&str; 7] = [
                "Monday",
                "Tuesday",
                "Wednesday",
                "Thursday",
                "Friday",
                "Saturday",
                "Sunday",
            ];
            self.error(
                date,
                format!(
                    "`starts_on` must be a Monday, since a run starts on Monday at 00:00 (schedules and `weekday` count from it); {text} is a {}: {} is the Monday before, {} the one after",
                    NAMES[weekday as usize],
                    show(days - weekday),
                    show(days - weekday + 7)
                ),
            );
            return None;
        }
        Some(days)
    }
}

/// Periods of the day as (start, end, value, where it's written), in
/// seconds from midnight.
type DayPeriods<'a> = Vec<(f64, f64, f64, &'a Spanned<String>)>;

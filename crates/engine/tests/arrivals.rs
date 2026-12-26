//! Arrival rates that change with the time of day (`arrivals_per_hour`).

use simulancer_engine::{Observer, SimTime, Spec, TraceEvent, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

/// Arrivals straight to a sink: when each part was created.
fn model(arrivals: &str, schedule: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: profile
entities:
  part: {{}}
schedules:
  weekdays: {{ shifts: ["00:00-24:00"], days: [mon, tue, wed, thu, fri] }}
sources:
  door: {{ creates: part, {arrivals}{schedule} }}
queues:
  q: {{ from: door, to: out }}
sinks:
  out: {{}}
experiment:
  replications: 1
  run_length: "28 d"
  seed: 7
"#
    )
}

#[derive(Default)]
struct Arrivals(Vec<SimTime>);

impl Observer for Arrivals {
    fn record(&mut self, time: SimTime, event: TraceEvent) {
        if let TraceEvent::Created { .. } = event {
            self.0.push(time);
        }
    }
}

fn arrival_hours(spec: &Spec) -> Vec<f64> {
    let mut seen = Arrivals::default();
    for r in 1..=5 {
        simulate(spec, r, &mut seen);
    }
    seen.0.iter().map(|t| t.as_secs_f64() / 3600.0).collect()
}

#[test]
fn arrivals_follow_the_rate_of_each_period() {
    // 60 an hour 08:00-10:00, 120 an hour 10:00-12:00, none otherwise: 360 a day.
    let s = spec(&model(
        r#"arrivals_per_hour: { "08:00-10:00": 60, "10:00-12:00": 120 }"#,
        "",
    ));
    let hours = arrival_hours(&s);
    let of_day: Vec<f64> = hours.iter().map(|h| h.rem_euclid(24.0)).collect();
    assert!(
        of_day.iter().all(|&h| (8.0..12.0).contains(&h)),
        "only while the rate is above zero"
    );
    let first = of_day.iter().filter(|&&h| h < 10.0).count() as f64;
    let second = of_day.len() as f64 - first;
    // 5 replications × 28 days: 16,800 expected in the first period, 33,600
    // in the second. A Poisson count's sd is its square root (~130 and ~183).
    let expected = 5.0 * 28.0 * 120.0;
    assert!(
        (first - expected).abs() < 4.0 * expected.sqrt(),
        "{first} vs {expected}"
    );
    assert!(
        (second - 2.0 * expected).abs() < 4.0 * (2.0 * expected).sqrt(),
        "{second} vs {}",
        2.0 * expected
    );
}

#[test]
fn a_profile_combines_with_a_schedule() {
    // The rate repeats every day, and the schedule switches the source off at weekends.
    let s = spec(&model(
        r#"arrivals_per_hour: { "22:00-02:00": 30 }"#,
        ", schedule: weekdays",
    ));
    let hours = arrival_hours(&s);
    for h in &hours {
        let of_day = h.rem_euclid(24.0);
        assert!(of_day >= 22.0 || of_day < 2.0, "{h}: outside the period");
        let day = (h.rem_euclid(168.0) / 24.0) as u32; // 0 = Monday
        assert!(day < 5, "{h}: on a weekend");
    }
    // On weekdays both ends of the period count (00:00-02:00 and
    // 22:00-24:00): 4 h × 30/h × 5 days = 600 a week, for 4 weeks × 5
    // replications.
    let expected = 600.0 * 4.0 * 5.0;
    let n = hours.len() as f64;
    assert!(
        (n - expected).abs() < 4.0 * expected.sqrt(),
        "{n} vs {expected}"
    );
}

#[test]
fn profile_errors() {
    let errors = |arrivals: &str| match simulancer_model::load_str(&model(arrivals, "")) {
        Ok(_) => panic!("{arrivals}: expected an error"),
        Err(e) => e
            .diagnostics()
            .iter()
            .map(|d| d.message.clone())
            .collect::<Vec<_>>()
            .join("\n"),
    };
    assert!(
        errors(r#"arrivals_per_hour: { "08:00-10:00": 10, "09:00-11:00": 5 }"#)
            .contains("overlaps")
    );
    assert!(errors(r#"arrivals_per_hour: { "8 to 10": 10 }"#).contains("isn't a time of day"));
    assert!(
        errors(r#"arrivals_per_hour: { "08:00-10:00": 0 }"#).contains("never has any arrivals")
    );
    assert!(
        errors(r#"interarrival: "1 min", arrivals_per_hour: { "08:00-10:00": 5 }"#)
            .contains("keep one")
    );
    assert!(errors("when_blocked: wait").contains("needs `interarrival`"));
}

/// Data files kept in memory, by path.
struct Files(&'static [(&'static str, &'static str)]);

impl simulancer_model::DataFiles for Files {
    fn read(&self, path: &str) -> Result<String, String> {
        self.0
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, text)| text.to_string())
            .ok_or_else(|| format!("no data file `{path}`"))
    }
}

#[test]
fn replayed_arrivals_come_at_the_times_in_the_file() {
    // Unsorted, with two at once and one after the end of the run (28 d).
    let files = Files(&[("data/times.csv", "hour\n5\n1.5\n1.5\n30\n700\n")]);
    let yaml = model(r#"arrival_times: { file: data/times.csv, unit: h }"#, "");
    let spec = simulancer_model::load_with_data(&yaml, &files)
        .unwrap()
        .spec;
    // The same arrivals in every replication.
    let hours = arrival_hours(&spec);
    let once = [1.5, 1.5, 5.0, 30.0];
    assert_eq!(hours.len(), 5 * once.len());
    for chunk in hours.chunks(once.len()) {
        assert_eq!(chunk, once);
    }
}

#[test]
fn replayed_arrivals_held_up_by_a_full_line_come_late_not_lost() {
    // A slow machine (1 h a part) with room for one more in front: the part
    // at 0.2 h waits at the door, so the one due at 0.3 h only arrives once
    // that one got on, when the machine finished the first, at 1 h.
    let files = Files(&[("t.csv", "0\n0.1\n0.2\n0.3\n")]);
    let yaml = r#"
format: simulancer/0.1
name: held
entities:
  part: {}
sources:
  door: { creates: part, arrival_times: { file: t.csv, unit: h }, when_blocked: wait }
servers:
  machine: { process_time: "1 h" }
queues:
  q: { from: door, to: machine, capacity: 1 }
  out: { from: machine, to: done }
sinks:
  done: {}
experiment:
  replications: 1
  run_length: "1 d"
  seed: 1
"#;
    let spec = simulancer_model::load_with_data(yaml, &files).unwrap().spec;
    let mut seen = Arrivals::default();
    simulate(&spec, 1, &mut seen);
    let hours: Vec<f64> = seen.0.iter().map(|t| t.as_secs_f64() / 3600.0).collect();
    assert_eq!(hours, [0.0, 0.1, 0.2, 1.0]);
}

/// A production plan (#316): each row says when, which type, how many, and
/// the lot's due time, so one source replays it all.
mod from_a_plan {
    use super::Files;
    use simulancer_engine::{SimTime, TraceEvent, simulate};

    const PLAN: &str = "start,flavor,cases,due\n2,lime,3,10\n0,cola,2,4\n5,cola,0,9\n";

    fn yaml(source: &str) -> String {
        format!(
            r#"
format: simulancer/0.1
name: plan
entities: {{ cola: {{}}, lime: {{}} }}
attributes:
  due: {{ default: "0 h" }}
  cases_left: {{ default: 0 }}
sources:
  plan: {source}
queues:
  out: {{ from: plan, to: done }}
sinks:
  done: {{}}
experiment: {{ replications: 1, run_length: "1 d", seed: 1 }}
"#
        )
    }

    fn load(source: &str) -> Result<simulancer_engine::Spec, String> {
        simulancer_model::load_with_data(&yaml(source), &Files(&[("data/plan.csv", PLAN)]))
            .map(|m| m.spec)
            .map_err(|e| e.diagnostics()[0].message.clone())
    }

    #[test]
    fn each_row_gives_its_type_quantity_and_attributes() {
        let spec = load(
            r#"{ creates: [cola, lime], arrival_times: { file: data/plan.csv, column: start, unit: h, type: flavor, quantity: cases, attributes: { due: due } }, sets: { cases_left: "due / 1 h" } }"#,
        )
        .unwrap();
        let mut trace: Vec<(SimTime, TraceEvent)> = Vec::new();
        let r = simulate(&spec, 1, &mut trace);
        // Sorted by time: two colas at 0 h, three limes at 2 h, none at 5 h.
        let made: Vec<(f64, usize)> = trace
            .iter()
            .filter_map(|(t, e)| match e {
                TraceEvent::Created { entity, .. } => Some((t.as_secs_f64() / 3600.0, *entity)),
                _ => None,
            })
            .collect();
        assert_eq!(made, [(0.0, 0), (0.0, 0), (2.0, 1), (2.0, 1), (2.0, 1)]);
        assert_eq!(r.sinks[0].exited, 5);
        // The due time, in the file's unit, reaches the part; `sets` reads it.
        let lime = &r.sinks[0].by_type[1];
        assert_eq!(lime.exited, 3);
        assert_eq!(
            spec.sources[0].replay.as_ref().unwrap().attributes[0].1,
            [4.0 * 3600.0, 10.0 * 3600.0, 9.0 * 3600.0]
        );
    }

    #[test]
    fn plan_errors() {
        let base = r#"file: data/plan.csv, column: start, unit: h"#;
        let error = load(&format!(
            "{{ creates: cola, arrival_times: {{ {base}, type: flavor }} }}"
        ))
        .unwrap_err();
        assert!(
            error.contains("row 2's type `lime` isn't one the source creates"),
            "{error}"
        );
        let error = load(&format!(
            "{{ creates: [cola, lime], arrival_times: {{ {base}, type: taste }} }}"
        ))
        .unwrap_err();
        assert!(error.contains("has no column `taste`"), "{error}");
        let error = load(&format!(
            "{{ creates: cola, group: 2, arrival_times: {{ {base}, quantity: cases }} }}"
        ))
        .unwrap_err();
        assert!(error.contains("so it has no `group`"), "{error}");
        let error = load(&format!(
            "{{ creates: cola, arrival_times: {{ {base}, attributes: {{ priority: due }} }} }}"
        ))
        .unwrap_err();
        assert!(error.contains("`priority` isn't an attribute"), "{error}");
        let error = load(r#"{ creates: cola, arrival_times: { file: data/plan.csv, unit: h, quantity: cases } }"#).unwrap_err();
        assert!(error.contains("name the column of the times"), "{error}");
    }
}

/// Rates from a data file, the same every day or by weekday (#316).
mod rates_from_a_file {
    use super::{Files, arrival_hours, model};

    const RATES: &str = "hour,weekdays,saturday\n08:00-10:00,60,0\n10:00-12:00,120,30\n";

    fn load(arrivals: &str) -> Result<simulancer_engine::Spec, String> {
        simulancer_model::load_with_data(&model(arrivals, ""), &Files(&[("data/rates.csv", RATES)]))
            .map(|m| m.spec)
            .map_err(|e| e.diagnostics()[0].message.clone())
    }

    /// Arrivals per day of the week (0 = Monday), from 5 replications of 4 weeks.
    fn per_weekday(arrivals: &str) -> [f64; 7] {
        let mut days = [0.0; 7];
        for h in arrival_hours(&load(arrivals).unwrap()) {
            days[(h / 24.0) as usize % 7] += 1.0 / 20.0;
        }
        days
    }

    #[test]
    fn the_same_rates_every_day() {
        let file =
            r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, column: weekdays }"#;
        let inline = r#"arrivals_per_hour: { "08:00-10:00": 60, "10:00-12:00": 120 }"#;
        // The same profile as written out: the same arrivals.
        assert_eq!(
            arrival_hours(&load(file).unwrap()),
            arrival_hours(&load(inline).unwrap())
        );
    }

    #[test]
    fn a_column_for_each_weekday() {
        let days = per_weekday(
            r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, days: { mon: weekdays, tue: weekdays, wed: weekdays, thu: weekdays, fri: weekdays, sat: saturday } }"#,
        );
        // 360 a weekday, 60 on Saturday (only 10:00-12:00), none on Sunday.
        for (d, n) in days.iter().enumerate().take(5) {
            assert!((n - 360.0).abs() < 15.0, "day {d}: {n}");
        }
        assert!((days[5] - 60.0).abs() < 6.0, "saturday: {}", days[5]);
        assert_eq!(days[6], 0.0, "sunday");
    }

    #[test]
    fn mistakes_are_named() {
        let e =
            load(r#"arrivals_per_hour: { file: data/rates.csv, column: weekdays }"#).unwrap_err();
        assert!(e.contains("add `periods:`"), "{e}");
        let e = load(r#"arrivals_per_hour: { file: data/rates.csv, periods: hour }"#).unwrap_err();
        assert!(e.contains("add `column:`"), "{e}");
        let e =
            load(r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, column: sunday }"#)
                .unwrap_err();
        assert!(
            e.contains("no column `sunday`") && e.contains("weekdays, saturday"),
            "{e}"
        );
        let e = load(r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, days: { monday: weekdays } }"#).unwrap_err();
        assert!(e.contains("`monday` isn't a weekday"), "{e}");
        let e = load(r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, days: { sun: saturday }, rows: 2 }"#).unwrap_err();
        assert!(e.contains("`rows` isn't one of them"), "{e}");
        let e = load(r#"arrivals_per_hour: { "08:00-10:00": fast }"#).unwrap_err();
        assert!(e.contains("this is a number of arrivals per hour"), "{e}");
    }

    #[test]
    fn a_bad_row_names_its_period() {
        const BAD: &str = "hour,rate\n08:00-10:00,60\n10:00-12:00,lots\n";
        let e = simulancer_model::load_with_data(
            &model(
                r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, column: rate }"#,
                "",
            ),
            &Files(&[("data/rates.csv", BAD)]),
        )
        .map(|_| ())
        .unwrap_err()
        .diagnostics()[0]
            .message
            .clone();
        assert!(
            e.contains("the row for `10:00-12:00`") && e.contains("`lots`"),
            "{e}"
        );
        const LATE: &str = "hour,rate\n22:00-02:00,60\n";
        let e = simulancer_model::load_with_data(
            &model(r#"arrivals_per_hour: { file: data/rates.csv, periods: hour, days: { fri: rate } }"#, ""),
            &Files(&[("data/rates.csv", LATE)]),
        )
        .map(|_| ())
        .unwrap_err()
        .diagnostics()[0]
            .message
            .clone();
        assert!(e.contains("ends by midnight"), "{e}");
    }
}

/// Rates that change with the date: `experiment.starts_on` and a source's
/// `day_factor` (#316).
mod by_the_date {
    use super::{arrival_hours, model};

    /// The arrivals model, starting on Monday 2027-03-01.
    fn dated(arrivals: &str, starts_on: &str) -> Result<simulancer_engine::Spec, String> {
        let yaml = model(arrivals, "").replace(
            "run_length: \"28 d\"",
            &format!("run_length: \"28 d\"\n  starts_on: {starts_on}"),
        );
        simulancer_model::load_str(&yaml)
            .map(|m| m.spec)
            .map_err(|e| e.diagnostics()[0].message.clone())
    }

    const RATES: &str = r#"arrivals_per_hour: { "08:00-10:00": 60, "10:00-12:00": 120 }"#;

    #[test]
    fn a_payday_peak() {
        let spec = dated(
            &format!(r#"{RATES}, day_factor: "if(day_of_month <= 5, 2, 1)""#),
            "2027-03-01",
        )
        .unwrap();
        // 5 replications of 28 days, March 1 to 28: twice the 360 a day on the 1st to 5th.
        let mut days = [0.0; 28];
        for h in arrival_hours(&spec) {
            days[(h / 24.0) as usize] += 1.0 / 5.0;
        }
        for (d, n) in days.iter().enumerate() {
            let expected = if d < 5 { 720.0 } else { 360.0 };
            // 4 sd of a mean of 5 Poisson counts.
            let sd = (expected / 5.0_f64).sqrt();
            assert!((n - expected).abs() < 4.0 * sd, "March {}: {n}", d + 1);
        }
    }

    #[test]
    fn a_factor_of_one_changes_nothing() {
        let plain = dated(RATES, "2027-03-01").unwrap();
        let one = dated(&format!(r#"{RATES}, day_factor: 1"#), "2027-03-01").unwrap();
        assert_eq!(arrival_hours(&plain), arrival_hours(&one));
    }

    #[test]
    fn the_end_of_the_month_and_the_month() {
        // February 2027 has 28 days: from Monday 2027-02-01, the last three
        // days of the month are run days 25-27, and March starts on day 28.
        let spec = dated(
            &format!(
                r#"{RATES}, day_factor: "if(day_of_month > days_in_month - 3 and month == 2, 1, 0)""#
            ),
            "2027-02-01",
        )
        .unwrap();
        let hours = arrival_hours(&spec);
        assert!(!hours.is_empty());
        assert!(
            hours.iter().all(|h| (25.0..28.0).contains(&(h / 24.0))),
            "only on the 26th to the 28th of February"
        );
    }

    #[test]
    fn mistakes_are_named() {
        let e = dated(RATES, "2027-03-03").unwrap_err();
        assert!(
            e.contains("must be a Monday")
                && e.contains("Wednesday")
                && e.contains("2027-03-01 is the Monday before"),
            "{e}"
        );
        let e = dated(RATES, "2027-02-30").unwrap_err();
        assert!(e.contains("year-month-day"), "{e}");
        let e = dated(r#"interarrival: "1 min", day_factor: 2"#, "2027-03-01").unwrap_err();
        assert!(
            e.contains("multiplies the rates of `arrivals_per_hour`"),
            "{e}"
        );
        let e = dated(
            &format!(r#"{RATES}, day_factor: "if(time_of_day > 12:00, 2, 1)""#),
            "2027-03-01",
        )
        .unwrap_err();
        assert!(e.contains("once a day, at midnight"), "{e}");
        let e = dated(
            &format!(r#"{RATES}, day_factor: "uniform(1, 2)""#),
            "2027-03-01",
        )
        .unwrap_err();
        assert!(e.contains("can't draw at random"), "{e}");
        let e = dated(
            &format!(r#"{RATES}, day_factor: "day_of_month > 5""#),
            "2027-03-01",
        )
        .unwrap_err();
        assert!(e.contains("is a plain number"), "{e}");
        let yaml = model(
            &format!(r#"{RATES}, day_factor: "if(day_of_month <= 5, 2, 1)""#),
            "",
        );
        let e = simulancer_model::load_str(&yaml)
            .map(|_| ())
            .unwrap_err()
            .diagnostics()[0]
            .message
            .clone();
        assert!(e.contains("needs a date for the run to start on"), "{e}");
    }
}

/// The arrivals a waiting source held back (#318): expected at its rate
/// while it waited and was on shift.
mod held_back {
    use simulancer_engine::{NoTrace, simulate};

    fn run(arrivals: &str, schedule: &str) -> simulancer_engine::results::SourceResult {
        run_from(arrivals, schedule, "")
    }

    /// With `experiment` lines added, such as `starts_on`.
    fn run_from(
        arrivals: &str,
        schedule: &str,
        experiment: &str,
    ) -> simulancer_engine::results::SourceResult {
        let yaml = format!(
            r#"
format: simulancer/0.1
name: held_back
entities:
  part: {{}}
schedules:
  days: {{ shifts: ["08:00-16:00"] }}
sources:
  door: {{ creates: part, {arrivals}{schedule} }}
queues:
  q: {{ from: door, to: press, capacity: 1 }}
  done: {{ from: press, to: out }}
servers:
  press: {{ process_time: "2 min" }}
sinks:
  out: {{}}
experiment:
  replications: 1
  warmup: "1 d"
  run_length: "7 d"
{experiment}"#
        );
        let spec = simulancer_model::load_str(&yaml)
            .map_err(|e| e.render("test.yaml", &yaml))
            .unwrap()
            .spec;
        simulate(&spec, 1, &mut NoTrace).sources[0].clone()
    }

    #[test]
    fn what_came_and_what_was_held_back_add_up_to_the_rate() {
        // One a minute, served one every 2 minutes: half come, half are held back.
        let s = run(r#"interarrival: "1 min""#, "");
        let minutes = 7.0 * 24.0 * 60.0;
        assert!(
            (s.created as f64 + s.held_back - minutes).abs() < 3.0,
            "created {} + held back {} vs {minutes}",
            s.created,
            s.held_back
        );
        assert!((s.held_back - minutes / 2.0).abs() < 3.0, "{}", s.held_back);
    }

    #[test]
    fn only_while_it_could_have_arrived() {
        // 60 an hour from 08:00 to 16:00: 480 a day, of which the press takes 240.
        let rate = run(r#"arrivals_per_hour: { "08:00-16:00": 60 }"#, "");
        let per_day = (rate.created as f64 + rate.held_back) / 7.0;
        assert!((per_day - 480.0).abs() < 20.0, "{per_day}");
        // The same with a schedule: none held back off shift.
        let shifts = run(r#"interarrival: "1 min""#, ", schedule: days");
        let per_day = (shifts.created as f64 + shifts.held_back) / 7.0;
        assert!((per_day - 480.0).abs() < 3.0, "{per_day}");
    }

    #[test]
    fn at_each_days_factor() {
        // From Monday 2027-03-01, after a day of warmup: March 2 and 3 at
        // twice the 480 a day, March 4 to 8 at 480.
        let s = run_from(
            r#"arrivals_per_hour: { "08:00-16:00": 60 }, day_factor: "if(day_of_month <= 3, 2, 1)""#,
            "",
            "  starts_on: 2027-03-01\n",
        );
        let total = s.created as f64 + s.held_back;
        let expected = 2.0 * 960.0 + 5.0 * 480.0;
        assert!((total - expected).abs() < 60.0, "{total} vs {expected}");
    }
}

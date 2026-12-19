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

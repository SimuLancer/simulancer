//! Closing the doors but serving who's inside: `finish_work` on a schedule.

use simulancer_engine::{NoTrace, ReplicationResult, Spec, simulate};

fn spec(yaml: &str) -> Spec {
    match simulancer_model::load_str(yaml) {
        Ok(model) => model.spec,
        Err(err) => panic!("{}", err.render("test.yaml", yaml)),
    }
}

fn run(yaml: &str) -> ReplicationResult {
    simulate(&spec(yaml), 1, &mut NoTrace)
}

/// Customers come 09:00-17:00 at about the rate two desks in a row can
/// serve, so there's a line at closing; staff work the same hours.
fn bank(finish_work: bool, needs: &str) -> String {
    format!(
        r#"
format: simulancer/0.1
name: closing
entities:
  customer: {{}}
schedules:
  doors: {{ shifts: ["09:00-17:00"] }}
  staff: {{ shifts: ["09:00-17:00"], finish_work: {finish_work} }}
resources:
  clerk: {{ capacity: 1, schedule: staff }}
sources:
  door: {{ creates: customer, interarrival: "exponential(5 min)", schedule: doors }}
servers:
  desk: {{ process_time: "exponential(4.5 min)", schedule: staff{needs} }}
  cashier: {{ process_time: "exponential(4.5 min)", schedule: staff }}
queues:
  line: {{ from: door, to: desk }}
  next: {{ from: desk, to: cashier }}
  out: {{ from: cashier, to: exit }}
sinks:
  exit: {{}}
experiment:
  replications: 1
  run_length: "28 d"
  seed: 11
"#
    )
}

#[test]
fn everyone_inside_is_served_before_the_staff_go_home() {
    let r = run(&bank(true, ""));
    // Nobody waits overnight: the longest stay is a few hours at most.
    let longest = r.sinks[0].time_in_system.max;
    assert!(
        longest < 4.0 * 3600.0,
        "longest stay {} h",
        longest / 3600.0
    );
    // The cashier works past 17:00 more than the desk: it waits for the
    // desk's last customers too.
    let (desk, cashier) = (r.servers[0].overtime, r.servers[1].overtime);
    assert!(
        desk > 0.0 && cashier > desk,
        "desk {desk}, cashier {cashier}"
    );
    // Overtime is time on shift, not off: states still add up.
    let s = &r.servers[1];
    assert!((s.busy + s.blocked + s.failed + s.idle - 1.0).abs() < 1e-9);
}

#[test]
fn without_finish_work_the_line_waits_for_the_morning() {
    let r = run(&bank(false, ""));
    let longest = r.sinks[0].time_in_system.max;
    assert!(
        longest > 14.0 * 3600.0,
        "longest stay {} h",
        longest / 3600.0
    );
    assert_eq!(r.servers[0].overtime, 0.0);
}

#[test]
fn a_resource_on_the_schedule_keeps_working_too() {
    let r = run(&bank(true, ", needs: { clerk: 1 }"));
    let longest = r.sinks[0].time_in_system.max;
    assert!(
        longest < 4.0 * 3600.0,
        "longest stay {} h",
        longest / 3600.0
    );
    assert!(r.resources[0].overtime > 0.0);
}

/// One data file, for a source that replays arrival times.
struct OneFile(String);

impl simulancer_model::DataFiles for OneFile {
    fn read(&self, path: &str) -> Result<String, String> {
        if path == "data/arrivals.csv" {
            Ok(self.0.clone())
        } else {
            Err(format!("no data file `{path}`"))
        }
    }
}

#[test]
fn replayed_arrivals_dont_keep_the_staff_all_night() {
    // A customer every 5 min, 09:00-17:00, for a week; serving takes 5.5 min,
    // so there's a line at closing. The source has no shift (arrival times
    // can't have one), so only its next arrival says whether more is coming.
    let mut times = String::from("minute\n");
    for day in 0..7 {
        for k in 0..96 {
            times += &format!("{}\n", day * 1440 + 9 * 60 + k * 5);
        }
    }
    let yaml = r#"
format: simulancer/0.1
name: replayed
entities:
  customer: {}
schedules:
  staff: { shifts: ["09:00-17:00"], finish_work: true }
sources:
  door: { creates: customer, arrival_times: { file: data/arrivals.csv, unit: min } }
servers:
  desk: { process_time: "5.5 min", schedule: staff }
queues:
  line: { from: door, to: desk }
  out: { from: desk, to: exit }
sinks:
  exit: {}
experiment:
  replications: 1
  run_length: "7 d"
  seed: 1
"#;
    let spec = simulancer_model::load_with_data(yaml, &OneFile(times))
        .unwrap()
        .spec;
    let r = simulate(&spec, 1, &mut NoTrace);
    // The same customers from a source with doors open 09:00-17:00: the
    // staff stay exactly as long past closing.
    let doors = yaml
        .replace(
            "schedules:\n",
            "schedules:\n  doors: { shifts: [\"09:00-17:00\"] }\n",
        )
        .replace(
            "arrival_times: { file: data/arrivals.csv, unit: min }",
            "interarrival: \"5 min\", schedule: doors",
        );
    let reference = run(&doors);
    let (replayed, scheduled) = (r.servers[0].overtime, reference.servers[0].overtime);
    assert!(scheduled > 0.0, "{scheduled}");
    assert!(
        (replayed - scheduled).abs() < 1e-9,
        "overtime {replayed} replayed, {scheduled} with doors"
    );
    // Everyone arrived is served the same day.
    assert_eq!(r.sinks[0].exited, 7 * 96);
    assert_eq!(reference.sinks[0].exited, 7 * 96);
}

#[test]
fn a_rate_by_time_of_day_doesnt_keep_the_staff_all_night() {
    // The doors' schedule replaced by a rate that's zero outside 09:00-17:00
    // (a source without a schedule): the staff go home once the line is
    // empty, as with the schedule, not when the next morning's rate starts.
    let by_rate = bank(true, "").replace(
        "interarrival: \"exponential(5 min)\", schedule: doors",
        "arrivals_per_hour: { \"09:00-17:00\": 12 }",
    );
    let r = run(&by_rate);
    let with_doors = run(&bank(true, ""));
    let (rate, doors) = (r.servers[1].overtime, with_doors.servers[1].overtime);
    assert!(
        rate > 0.0 && rate < 3.0 * doors,
        "overtime by rate {rate}, with doors {doors}"
    );
}

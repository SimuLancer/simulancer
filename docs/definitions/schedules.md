# Schedules (`schedules`)

Working times that repeat every week; the simulation starts on Monday at 00:00. Sources, servers, resources and vehicles can follow one.

```yaml
schedules:
  two_shifts:
    shifts: ["06:00-14:00", "14:00-22:00"]   # a shift ending at or before its start ends the next day
    days: [mon, tue, wed, thu, fri]          # optional; every day when absent
servers:
  lathe: { process_time: "5 min", schedule: two_shifts }
resources:
  operator: { capacity: 2, schedule: two_shifts }
sources:
  arrivals: { creates: part, interarrival: "10 min", schedule: two_shifts }
```

- **Finishing the work in hand:** with `finish_work: true` on a schedule, servers and resources that follow it keep working after a shift ends while there's still work for them: parts in the server, on their way in, or still being worked on upstream. They stop once there's none left, and report *overtime per week*. Sources stop on time, so nobody new comes in: a bank closes its doors at 16:00 and its staff serve everyone inside, then go home. A source replaying `arrival_times` has no shift: it stops counting once its next arrival is later (or the file has no more), so arrivals the next morning don't keep the staff in overnight.

Schedules repeat every week, and the simulation starts on **Monday at 00:00** (`experiment.starts_on` names that Monday's date, for formulas that read the day of the month). Shifts are written in 24-hour clock time, from `00:00` to `24:00`; a night shift is written `22:00-06:00`. Overlapping shifts merge.

Off shift:

- **A server stops, as if it had failed.**
  - The part being processed pauses and resumes at the next shift.
  - Nothing is taken in or sent out.
  - Failure clocks pause.
  - A repair in progress carries on.
- **A resource hands out no units.** Units already in use finish their part first.
- **A source creates nothing.** The first part of each shift arrives at the shift's start.
- **Results over working time:** for servers and resources that follow a schedule, *busy*, *blocked*, *failed* and *idle* are shares of their working time, so a teller busy 54% of their shift reads 54%, not 12% of the week. *Off shift* is the share of the whole week they were off. While off shift a server counts as off, even if it's being repaired.

## Capacity by time of day

A server's or resource's `capacity` can change with the time of day, written like a source's `arrivals_per_hour`: periods of the day, each with a whole number.

```yaml
resources:
  teller:
    capacity: { "09:00-11:00": 3, "11:00-14:00": 5, "14:00-16:00": 2 }   # tellers on duty
    schedule: weekdays
servers:
  call_center:
    capacity: { "08:00-12:00": 6, "12:00-18:00": 9, "18:00-22:00": 4 }   # agents answering
    process_time: "exponential(4 min)"
```

- **The same every day.** Outside the periods the capacity is zero. A period can run past midnight (`"22:00-02:00"`). With a `schedule` too, it applies only on shift: the schedule says which days, the periods say how many.
- **When it drops,** nothing is interrupted: a slot or unit in use finishes its part first, and no new part starts until fewer are in use than the new capacity. When it rises, waiting parts start at once.
- **Finishing the work in hand:** after a shift with `finish_work: true`, a server or resource keeps the capacity it had at the shift's end until the work is done, even if its last period ends with the shift.
- **Results** are shares of the capacity on duty: *busy* is units (or slots) in use over those on duty, so a team of 5 at lunch isn't reported as half idle in the morning. *Off shift* is the share of the most it ever has (the largest period's) that wasn't on duty; a unit finishing a part after its period ended counts as on duty.
- **As a decision:** a period's number is a path like any other, so `path: resources.teller.capacity.11:00-14:00` makes the lunch staffing a decision on the Simulation page. A choice can swap the whole plan: `changes: { resources.teller.capacity: { "09:00-16:00": 4 } }`.
- **Not for** batch servers or a paced line's stations (their capacity is a number), and failure clocks don't pause when the capacity is zero: use a schedule for closed hours if the server has failures that wear by clock time.
- **In the animation,** a server is drawn with its largest capacity and a resource's people are all drawn; the closed ones just stay idle.

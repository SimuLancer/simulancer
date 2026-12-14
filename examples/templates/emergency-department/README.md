# Emergency department

A hospital emergency department, open around the clock. About 155 patients a day walk in or come by ambulance, busiest in the evening. A nurse triages each one with the Manchester scale, which gives five priorities, from red (immediate) to blue (not urgent), each with a maximum time to see a doctor. Doctors see the most urgent first, and a red patient takes a doctor from a less urgent one. Patients who need tests get a bed, go to the lab and imaging, and come back to the doctor, who sends them home, admits them to a ward or transfers them. Some patients wait too long and leave without being seen.

```
 walk-ins ──> triage ───┐                ┌─ red ─────┐
                        ├─> by priority ─┼─ orange ──┤
 ambulances ─> handover ┘                ├─ yellow ──┼─> doctors ──┬─> home
                                         ├─ green ───┤   ↑    │    ├─> ward (after waiting for a ward bed)
                                         ├─ blue ────┘   │    │    └─> another hospital
                                         └─ fast track (when open) ──> home
                                                         │    └─> bed ─> lab ─> imaging
                                                         └────── results ───────┘
```

**The question it answers:** how many doctors on each shift, and how many beds, does the department need to see each priority within its target time? And does a fast track for green and blue patients help, or is it just more staff?

**The numbers are illustrative.** They describe no real hospital: they're plausible values chosen so the trade-offs show. [Data and assumptions](docs/data-and-assumptions.md) lists every one, and how to replace them with a department's own data.

## What it shows

From the template's runs (30 replications of four weeks each, after a week of warm-up), with 4 doctors by day, 3 by night, 12 beds and no fast track:

- **Red patients** see a doctor in about 2 seconds on average: they take a doctor at once, about 36 times in four weeks.
- **93% of orange patients** are seen within 10 minutes. Orange is the hardest target: they can't take a doctor, and 10 minutes is short.
- **Yellow patients** wait 6 minutes on average, and 99.7% are seen within the hour.
- **Green and blue patients pay for it:** they wait behind everyone more urgent, so 7% of green and 28% of blue patients leave without being seen, mostly in the evening.
- **Beds** are 62% occupied, and seen patients wait 11 minutes for one; about 3 of the 12 beds are held, on average, by admitted patients waiting for a ward bed.

[Results and how to read them](docs/results.md) goes through every result.

## The pages

- [How it's modeled](docs/how-its-modeled.md): every object, and why it's built that way.
- [Data and assumptions](docs/data-and-assumptions.md): the numbers, the files in `data/`, and what to collect instead.
- [Results and how to read them](docs/results.md): what the Simulation page shows, and what the numbers mean.
- [Try this](docs/try-this.md): the decisions, and what each one teaches.
- [Not modeled](docs/not-modeled.md): what's left out, including what SimuLancer can't express yet.

## Try first

Open the Simulation page and make two scenarios: one with **4 doctors on the night shift** instead of 3, and one with the **fast track** open. Both add staff. The extra night doctor lifts orange to 96% within 10 minutes and cuts the blue patients who leave by half; the fast track lifts orange to 97% and nearly nobody leaves, but it costs 36 clinician hours a day against 12. [Try this](docs/try-this.md) compares them at the same hours.

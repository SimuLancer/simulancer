# Data and assumptions

All numbers here are **illustrative**: plausible for a washing machine line, not measured at any real factory. The template has no data files; every time is written in [the model](how-its-modeled.md). With real data, put the observed times in `data/` and point the stations at them, as in `process_time: "empirical(file: data/wiring.csv, column: minutes, unit: min)"`.

## Times and shares

| What | Value | Mean |
|---|---|---|
| Release | one machine every 2.5 min | 24 an hour |
| Model mix | standard 70%, premium 30%, at random | |
| [Frame](model:servers.frame) | triangular(1.8, 2, 2.4) min | 2.07 min |
| [Drum](model:servers.drum), standard | triangular(1.8, 2, 2.3) min | 2.03 min |
| [Drum](model:servers.drum), premium | triangular(2.2, 2.4, 2.8) min | 2.47 min |
| Drum jams | after exponential(4 h) of work, for triangular(5, 10, 30) min | every 4 h, 15 min |
| [Wiring](model:servers.wiring), standard | uniform(3.5, 4.5) min, on each of 2 stations | 4 min |
| [Wiring](model:servers.wiring), premium | uniform(4.5, 5.5) min | 5 min |
| [Test](model:servers.test) | triangular(1.5, 1.8, 2.2) min | 1.83 min |
| Test failures | 8% of tests | |
| [Rework](model:servers.rework) | uniform(8, 20) min, one technician each | 14 min |
| [Pack](model:servers.pack) | 1.5 min, plus 1.5 min when the model changes | |
| Conveyors | 4.6 m at 0.2 m/s, 1 m a machine | 4 machines, 23 s |
| Shifts | 06:00 to 22:00, Monday to Friday | 80 h a week |

A triangular distribution suits a station time studied by stopwatch: a usual value, a fastest and a slowest, with the long side towards slow. Uniform suits manual work where nobody knows the usual value, only the range. The jams are exponential because nothing about a jam says when the next one comes.

## What each station can do

Before running anything, divide: how many machines an hour can each station handle if it never waits? With the 70/30 mix:

| Station | Work per machine | Machines per working hour |
|---|---|---|
| Release (the plan) | | 24.0 |
| Frame | 2.07 min | 29.0 |
| Drum, without jams | 0.7 × 2.03 + 0.3 × 2.47 = 2.16 min | 27.7 |
| Drum, with jams | up 4 h of every 4 h 15 min: 94% | **26.1** |
| Wiring, 2 stations | 0.7 × 4 + 0.3 × 5 = 4.3 min, two at once | 27.9 |
| Test, with retests | 1.83 min × 1.08 tests a machine | 30.3 |
| Pack, with changeovers | 1.5 + 42% × 1.5 = 2.13 min | 28.2 |

The changeover share is the chance two machines in a row are different models: 2 × 0.7 × 0.3 = 42%.

Two things come out of this table. At 24 an hour every station has room, so the line should keep up, with the drum the busiest once its jams count. And the line can't go much past 26 an hour without making the drum faster or jam less, whatever happens at wiring. The runs confirm both: see [Results](results.md) and [Try this](try-this.md).

The rework load is small: 8% of 24 machines an hour is 1.9 machines, 14 minutes each, 27 minutes of work in every hour. One technician is busy 45% of the shift.

## Assumptions

- **Release is on time.** Nothing upstream of the line runs short; the release waits only for room on the first conveyor.
- **The mix is random,** each machine independent of the last. A planned sequence would change the packing changeovers, not the rest.
- **Retests fail as often as first tests,** 8%. Real rework usually fixes the fault it found, so a retest fails less; this makes scrap a little high.
- **Jams wear with work.** The drum's failure clock runs only while it's busy. A failure clock that ran all the time would put some jams in idle time and make them cost less.
- **Stations stop at 22:00 and resume at 06:00,** machines where they were. Nobody finishes the machine in hand.
- **Machines don't fall off the conveyors** and every station has its parts and its operator; see [Not modeled](not-modeled.md).

Next: [Results and how to read them](results.md).

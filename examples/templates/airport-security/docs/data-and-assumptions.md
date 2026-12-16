# Data and assumptions

Every number here is illustrative. It was chosen to look like a mid-sized airport's morning, not measured at one. Replace them with your own data before using the results for a real checkpoint.

## The flight schedule

22 departures between 06:00 and 11:00, with a bank of 12 flights from 06:00 to 07:50, the busiest part of the morning:

| Flight | Departure | Seats | Passengers | | Flight | Departure | Seats | Passengers |
|---|---|---|---|---|---|---|---|---|
| 1 | 06:00 | 180 | 143 | | 12 | 07:50 | 150 | 131 |
| 2 | 06:10 | 150 | 138 | | 13 | 08:05 | 180 | 161 |
| 3 | 06:20 | 186 | 160 | | 14 | 08:20 | 150 | 135 |
| 4 | 06:30 | 174 | 138 | | 15 | 08:40 | 186 | 156 |
| 5 | 06:40 | 150 | 137 | | 16 | 09:00 | 174 | 158 |
| 6 | 06:50 | 186 | 149 | | 17 | 09:20 | 150 | 126 |
| 7 | 07:00 | 220 | 197 | | 18 | 09:45 | 186 | 153 |
| 8 | 07:10 | 174 | 160 | | 19 | 10:05 | 150 | 123 |
| 9 | 07:20 | 150 | 123 | | 20 | 10:30 | 180 | 141 |
| 10 | 07:30 | 186 | 169 | | 21 | 10:50 | 150 | 128 |
| 11 | 07:40 | 174 | 141 | | 22 | 11:00 | 186 | 162 |

Each flight is 78% to 92% full (drawn once), 3,229 passengers in all.

## The arrival file: `data/passengers.csv`

One row per passenger, sorted by arrival:

| Column | What it is |
|---|---|
| `passenger` | 1, 2, 3...: the row's number, which the model finds each passenger by |
| `arrival` | when they reach security, in minutes from midnight (`180.000` is 03:00) |
| `departure` | their flight's departure, in minutes from midnight |
| `flight` | the flight's number in the table above |

How long before departure each passenger arrives was drawn once, when the file was made: at least 40 minutes, usually 70 to 130, rarely up to 3 hours (40 minutes plus a gamma distribution with shape 3 and scale 17 minutes, cut at 180). The mean is 91 minutes before departure. Times are to a thousandth of a minute, and two passengers never arrive at exactly the same time, so passenger *n* in time order is row *n*.

Arrivals per hour, by half hour, as the file has them:

| From | Per hour | | From | Per hour |
|---|---|---|---|---|
| 03:00 | 24 | | 07:00 | 424 |
| 03:30 | 78 | | 07:30 | 382 |
| 04:00 | 298 | | 08:00 | 388 |
| 04:30 | 646 | | 08:30 | 388 |
| **05:00** | **858** | | 09:00 | 384 |
| **05:30** | **852** | | 09:30 | 252 |
| 06:00 | 776 | | 10:00 | 46 |
| 06:30 | 662 | | | |

The peak, 05:00 to 06:00, is about an hour before the first bank of departures.

**With real data:** an airport usually has the schedule and the seats sold per flight, and often the times boarding passes were scanned at security. Those scans are the arrivals: put them in the `arrival` column with each passenger's departure, keep the file sorted, and the model reads them as they are. Without scans, draw the arrivals from the schedule as this file does, with a profile of minutes before departure from a survey or a day of scans.

## Passenger types

Drawn for each passenger as they arrive, the same mix all morning:

| Type | Share | Line | Divest | X-ray | Scanner | Reclaim |
|---|---|---|---|---|---|---|
| **Regular** | 72% | regular | 75 s (lognormal, sd 30 s) | 12 to 30 s, 18 most likely | 20 s (lognormal, sd 15 s) | 70 s (lognormal, sd 30 s) |
| **Fast track** | 15% | fast track | 55 s (sd 20 s) | as regular | as regular | as regular |
| **Families** | 10% | regular | 150 s (sd 60 s) | 20 to 50 s, 30 most likely | 35 s (sd 20 s) | 2 min (sd 1 min) |
| **Crew** | 3% | fast track | 20 to 40 s | 8 to 15 s, 10 most likely | as regular | 20 to 40 s |

Divest and reclaim times are per passenger at one of the lane's places; X-ray times are the time a passenger's trays hold the X-ray; the scanner's tail includes pat-downs after an alarm. A family counts as one passenger in the model: see [Not modeled](not-modeled.md).

The types are drawn, not read from the file, so that the [Fast-track share](model:decisions.fast_track_share) can be a decision. In a real study they'd be a column of the file too (booking class, crew lists), and then the shares would follow the flights.

## Other steps

- **Boarding-pass check:** 5 to 12 seconds (uniform) in the regular line, 5 to 10 in the fast-track line.
- **Bag search:** 12% of bags are pulled at each pass through the X-ray, so there are 0.136 searches per passenger on average (12% of passengers have at least one). A search takes 2 minutes on average (lognormal, sd 1 minute).

## Lanes and staff

| Period | Regular lanes | Fast-track lane | Extra lane | Screeners | Searchers |
|---|---|---|---|---|---|
| 03:00 to 04:30 | 2 | 1 | closed | 6 | 3 |
| 04:30 to 08:00 | 4 | 1 | open | 12 | 6 |
| 08:00 to 12:00 | 3 | 1 | closed (empties by 08:30) | 8 | 4 |

That's 83 screener hours and 41.5 searcher hours: 124.5 staff hours for the morning. Read as shifts: an early shift from 03:00 with 6 screeners and 3 searchers, a peak shift from 04:30 to 08:00 with 6 and 3 more, and a day shift from 08:00 to 12:00 with 8 and 4.

## Assumptions

- **At risk** means airside less than 30 minutes before departure: gates close 20 minutes before, and the walk to the gate takes up to 10. **Missed the gate** means airside less than 20 minutes before.
- **Nobody gives up** waiting, and nobody is taken to the front of the line because their flight is close. Both happen at real checkpoints: see [Try this](try-this.md) for the second.
- **Staff are where they're needed** the moment they're free, with no walking time and no breaks.

Next: [Results and how to read them](results.md).

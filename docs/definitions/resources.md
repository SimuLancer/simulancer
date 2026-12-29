# Resources (`resources`)

Operators, tools or fixtures that servers share. A server holds what it needs while it processes a part.

```yaml
resources:
  operator: { capacity: 2 }        # units available; or by time of day (see Schedules)
servers:
  lathe_a: { process_time: "30 s", needs: { operator: 1 } }
  lathe_b: { process_time: "30 s", needs: { operator: 1 } }
```

- **Starting:** a server starts a part only when it can take every unit it needs at once. It never holds some units while waiting for others, so servers can't deadlock over them.
- **Holding:** units are held while processing, including during a failure mid-part. They go back as soon as processing ends, even if the part then waits for room on its conveyor.
- **Waiting:** servers waiting for units are served first come, first served, including against the server that just gave them back.
- **Priority:** `order: [lathe_b, lathe_a]` serves the servers listed first, in that order, when several are waiting; servers not listed follow, first come, first served. A server that can't start (it needs more units than are free) doesn't hold back one behind it that can.
- **Breaks taken in turn:** `breaks: { at: ["10:00", "15:00"], duration: "15 min" }`. From each time, the first unit goes on break, then the next when it's back, until every unit has had one: with 3 operators, one is away from 10:00 to 10:45, and two are always on duty. The headcount stays a plain number, so it can be a [decision](../scenarios.md) and the breaks follow it. A unit busy when its turn comes finishes its part first, as when a capacity by time of day drops. A break is time off duty: it counts in *off shift*, not in *hours on duty*, and isn't charged at `per_hour`. Not with a capacity by time of day (leave the breaks out of its periods instead). On the Modeling page, the resource's *Breaks* section.
- **Repairs:** a server's failure can hold units for its repair (`needs` on the failure, see [Failures](../objects/servers.md#failures)); a waiting repair goes before parts.
- **Results:** each resource reports *busy*, the share of its units in use, repairs included (while on shift, if it has a schedule). A unit held off shift, by a part left on the bench when the shift ended, counts as off shift, not busy. With a schedule, a capacity by time of day or breaks, it also reports *off shift* and *hours on duty*: every unit's time on duty, overtime included, added up over the period measured (staff hours: 3 units for 8 hours is 24 h). Each server that needs resources reports *waiting for resources*, the share of its working time a part was ready but the units weren't. That time is part of *idle*. A server that needs or takes two or more resources splits it into *waiting only for* each one and *waiting for several at once*.

## Units that walk

```yaml
resources:
  operator:
    capacity: 2
    walks: { speed: "1.2 m/s", home: lathe_a, distances: { lathe_a: { lathe_b: "12 m", mill: "20 m" }, lathe_b: { mill: "9 m" } } }
```

Without `walks`, a unit is wherever it's needed the moment it's free. With it, each unit is at a server, and walking takes time:

- **Where they are:** every unit starts at `home` (a server). A unit stays where it finished its last part, until it's needed elsewhere.
- **Who goes:** when a server starts a part, it takes the nearest free units (on duty first). The part waits in its slot until the last of them gets there, at `speed`, then its setup and processing start. A batch waits once.
- **Distances:** between each pair of servers that need the resource, and its home, either way. Pairs not under `distances` take `distance` (`distance: "10 m"`); with neither, it's an error naming the missing pairs. On the Modeling page they come from the drawing (straight lines), and **Distances from the drawing** measures them again after objects move.
- **Results:** *busy* counts walking. *Walking* is the share of the units' time on shift spent walking, and *meters walked* is the distance over the measured period. The server waiting for a unit to walk there counts that time as *waiting for resources*, not busy. In the animation, drawn units walk at the model's speed and stay where they worked.
- **Not covered:** routes around obstacles (distances are as given), units carrying parts (that's a vehicle), and sequences of several tasks. A resource parts carry (`takes`) can't walk.

## Resources parts carry

```yaml
resources:
  cards: { capacity: 30 }                                  # at most 30 orders between release and ship (CONWIP)
servers:
  release: { process_time: "0 s", takes: { cards: 1 } }    # each part takes a card as it starts here...
  ship:    { process_time: "2 min", gives_back: [cards] }  # ...and gives it back when done here
```

- **`takes`** works like `needs` (all at once, together with `needs`; for a batch, for each part of it), but the part keeps the units after it leaves, until it's done at a server whose **`gives_back`** names the resource. The same model covers CONWIP and kanban cards, pallets and fixtures, and beds taken at admission and given back at discharge.
- **Carried along:** an assembled part carries what its components did; when a part is split, the first part made carries what it did. A part that gives up waiting in a queue gives back what it carries.
- **Checked when loading:** every resource parts take is given back somewhere, and no part can reach a sink still carrying it (each way from a `takes` passes a `gives_back`). A resource parts carry can't have a schedule. At most 4 resources can be carried.
- **Results:** *busy* is the share of units out, held by a server or carried by a part: for CONWIP cards, the work in process over the cap.

# Not modeled

What the model leaves out, and which way each gap pushes the answers. Most could be added with the format as it is; the note says how.

## Left out on purpose

- **Material supply.** Every station always has its parts: no kitting, no line-side stock running out, no supplier delays. A real line loses time to shortages, so the throughput here is an upper bound. To add it, feed a station from a queue of parts that a source restocks, as the warehouse template does with its racks.
- **Operators.** Only the rework [technician](model:resources.technician) is modeled. The operators at frame, drum, wiring, test and pack are part of the station: no breaks, absences or walking between stations. Breaks would cut working time by a few percent; a schedule with a break would show it.
- **A production sequence.** [Release](model:sources.release) draws each machine's model at random, 70/30. Real plans sequence models in blocks or in a fixed pattern, which changes the packing changeovers: blocks of ten would cut them from 42% of machines to about 10%. The format can't replay a sequence from a file; one source per model, each with its own schedule, can approximate blocks.
- **Rework that fixes the fault.** A reworked machine fails its retest as often as a new one (8%). Real rework mostly fixes what it found, so a retest fails less and scrap would be lower than the 0.67% here. A second outcome threshold for `tests >= 2` in [the test's](model:servers.test) routes would model it.
- **Different faults.** Every failure takes the same 8 to 20 minutes of rework. Process times follow part types, not attributes, so fault types with their own times would need a rework server for each, with the test routing to them by a drawn fault.
- **Other stations' failures.** Only the drum jams. Frame, wiring, test and pack never stop. Add a `failures` list to each with its own data to see whether the buffers are in the right places.
- **Finishing the machine in hand at 22:00.** Stations stop mid-machine and resume at 06:00. Real lines usually finish the machine or stop at a clean point. This mainly affects how many machines are on the line overnight, so the tail of lead time described in [Results](results.md). `finish_work: true` on [the schedule](model:schedules.two_shifts) goes further: the line works on until it's empty, and the report shows the overtime that takes.
- **Overtime and Saturday shifts.** The schedule is fixed. A third shift or overtime is a schedule change, and a good scenario to add next to the [release rate](model:decisions.release).

## Measures that would help

- **Lead time on working hours only.** The lead time counts nights and weekends, which is right for a customer but hides the line's own speed. A measure recording the time only for machines released and shipped the same day would split the two.
- **Technician busy.** The technician's *busy* in the report counts a rework left on the bench at 22:00 as busy overnight. Use the rework server's busy and *waiting for resources* instead; see [Results](results.md).

Back to the [home page](../README.md).

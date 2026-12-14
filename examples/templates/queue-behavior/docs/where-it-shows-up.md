# Where it shows up

Any queue of people, and plenty of queues of things that behave like people.

- **Call centers:** callers hang up after a while (reneging, the basis of the Erlang A model), and get a busy tone when every line is taken (balking). The industry's service levels, like "80% answered within 20 seconds", count only the calls answered, which is the trap [The concept](the-concept.md) describes: a center whose callers hang up sooner meets its target more easily. Report abandoned calls next to it.
- **Emergency departments:** triage is priority by a score, a resuscitation case takes the team from a routine one (preemption), and "left without being seen" is reneging, a number hospitals track for the reason this template shows.
- **Shops, restaurants and banks:** people who see a long line walk past (balking), and walk out of a slow one (reneging). Lost sales don't show in the waiting time.
- **Taxi ranks and ride hailing:** passengers and drivers wait for each other, the matching on the [In SimuLancer](in-simulancer.md) page. Whichever side is short decides who waits.
- **Kidney exchanges, dating and job markets:** matching by a value (blood type, preferences, skills), which `hold: { match, by }` models in its simplest form.
- **Factories, too:** perishable work in progress that has to be scrapped after a time is reneging; a rush order that takes a machine from a running job is preemption; a part that waits for its kit is a match.

## What to bring to a study

- **Patience** is hard to measure directly: you see when people left, not how long they would have waited. Fit it from abandoned calls or walk-outs and the waits of those served, together.
- **Count everyone who arrived,** not only who was served, or balking and reneging vanish from the data before the model ever sees them.
- **Report losses next to waits,** and per priority class, never one average.

Back to the [home page](../README.md).

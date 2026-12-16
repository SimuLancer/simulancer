# Washing machine assembly line

A factory assembles two models of washing machine, standard (70%) and premium (30%), on one line of six stations. The line runs two shifts, 06:00 to 22:00, Monday to Friday. Every machine is tested at the end; 8% fail and go to a technician for rework, and a machine that fails a second time is scrapped.

```
release → frame → drum → wiring → test → pack → shipping
                                   ↑  ↓ 8%  ↘
                                  rework     scrap (failed again)
```

## The question

The plan releases one machine every 2.5 minutes, 24 an hour. **Does the line keep up with that plan, and what would it take to release 11% more?** The obvious answers are the wiring stations (the longest step) and more rework technicians. The model shows that neither is what limits the line, and which station is.

From the template's runs (20 replications of four weeks each):

- **The line keeps up:** 23.67 ± 0.03 machines shipped per working hour, out of 24 released. The difference is the 0.6% of time release waits for room and the machines scrapped.
- **At one machine every 2.25 minutes** it ships 25.80 ± 0.07, not 26.7: the drum station, with its jams, is the limit, and a third wiring station adds nothing.
- **A machine takes about 20 minutes** from release to shipping on a normal day, but the mean lead time is 46 minutes because the machines on the line at 22:00 wait for the morning, or for Monday.

## The pages

- **[How it's modeled](docs/how-its-modeled.md):** each object, what it does and why it's built that way.
- **[Data and assumptions](docs/data-and-assumptions.md):** every time and share in the model, and what each station can do per hour.
- **[Results and how to read them](docs/results.md):** the numbers from the template's runs, and the traps in reading them.
- **[Try this](docs/try-this.md):** each decision on the Simulation page, what it changes and what it teaches.
- **[Not modeled](docs/not-modeled.md):** what the model leaves out, and what that does to the answers.

The times are illustrative, not measured at any real factory. Replace them with your own time studies and failure records before you trust the answers.

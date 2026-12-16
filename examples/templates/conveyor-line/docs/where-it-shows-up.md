# Where it shows up

Any line where machines stop has blocking and starving, and buffers placed to absorb them. Two of SimuLancer's complete templates are built around it.

## The bottling plant

A bottling line is the classic case. Bottles go through a filler, a capper, a labeler, a packer and a palletizer on conveyors, and the filler is the key machine: the most expensive one, the one the line is designed around. The line is built as a V: the machines get faster the farther they are from the filler, and the conveyors between them are sized in minutes of the filler's output, so that a jam at the labeler doesn't stop the filler.

Everything on this template's pages carries over, with five machines instead of two:

- the [V-graph](in-simulancer.md#the-v-graph) has the filler at its tip;
- each buffer protects the filler from the stops of the machines on its side, upstream by being full, downstream by having room;
- a buffer that covers the average stop can still fall behind when the machine beside it is barely faster than the filler.

The command line's examples also have a bottling line (`examples/bottling-line.yaml`), five machines around the filler, if you want to see its V-graph without the rest of the plant.

## The assembly line

The washing machine assembly line has six stations linked by accumulating conveyors, each with room for 4 machines. The drum station jams every few hours, and a jam blocks the stations before it once the conveyor fills, and starves the ones after it once theirs empties. Its slowest step, wiring, is the bottleneck, and its results show the blocked and idle shares of each station, read exactly as here.

In it, the buffers are only one of the things that stop the line: there are shifts, two models, rework and a changeover at packing. Start from this template to recognise which part of the waiting comes from the buffers.

Back to [the concept](the-concept.md).

# Where it shows up

Almost every model has a line in front of something. This template's queue is the simplest of them, and what it teaches carries over: waits depend on utilization far more than on anything else, the last few points of utilization are the expensive ones, pooled servers wait less than separate ones, and variation costs as much as capacity.

## In the other templates

- **The bank:** its tellers are this queue with what real branches add: arrivals that change through the day, lognormal service times, priority customers who go first, customers who give up after a while, and opening hours. None of those has a simple formula, which is why the bank is a simulation. Its *Served by a teller within 5 minutes* is this template's *Served within 5 minutes*.
- **Any machine in a line** is a server with one slot. A machine 85% busy makes parts wait about 5.7 times its cycle time, if its arrivals and cycles are as random as here; that's the case for buffers and for not loading a bottleneck to 100%.

## In the real world

- **Counters, desks and checkouts:** one line for several counters (a bank, an airport check-in, a post office) is M/M/c. Separate lines for each checkout wait longer at the same staffing, since a customer can be waiting while another checkout is idle.
- **Call centers** staff with Erlang C: the share of calls answered within 20 seconds, from the call rate, the mean call length and the number of agents. Callers who hang up need Erlang A instead.
- **Hospitals:** beds, operating rooms and doctors are servers; emergency departments add priorities and arrivals that change by the hour.
- **Computers:** requests to a web server or jobs on a cluster wait the same way, which is why systems are kept well below 100% busy.

## Before using the formulas on a real system

Check what this template assumes: arrivals that don't depend on each other at a steady rate, service times about as variable as an exponential, one line, nobody leaving, and a steady state. Real arrivals change with the time of day, real servers take breaks, real customers give up. A formula then is a quick first estimate, and a model of the real system is the answer.

Back to [the home page](../README.md), or to [The concept](the-concept.md).

# Experiments

Every number here comes from the template's own runs: 20 replications of 80 hours after an 8-hour warm-up, the same random numbers for every option. ± is the 95% confidence interval. Change one decision at a time, from the current setup.

## How new parts are sent to the mills

[The decision](model:decisions.arrival_routing), with everything else as it is:

| Rule | Lead time | Late parts | Shipped | Mill A busy | Mill B busy | Through A | Through B |
|---|---|---|---|---|---|---|---|
| Shortest queue (current) | 8.0 ± 0.4 min | 9.8 per h | 60.2 per h | 92% | 59% | 4.7 min | 6.1 min |
| First available | 23.4 ± 0.2 min | 46.1 per h | 60.1 per h | 100% | 50% | 26.8 min | 9.1 min |
| Round robin | 11.6 ± 0.6 min | 16.2 per h | 58.5 per h | 73% | 73% | 2.8 min | 15.5 min |
| Probability (half and half) | 12.9 ± 0.5 min | 18.9 per h | 57.9 per h | 72% | 73% | 4.1 min | 16.7 min |
| By type | 10.7 ± 0.4 min | 16.8 per h | 59.9 per h | 89% | 60% | 7.9 min | 8.9 min |
| By condition | 12.7 ± 0.5 min | 17.7 per h | 58.0 per h | 72% | 73% | 4.0 min | 16.4 min |

*Busy* is the share of the time the mill was working; mill B is also down 12% to 18% of the time. *Through A* and *Through B* are the measures `cell_a_time` and `cell_b_time`: from getting on the mill's conveyor until leaving the mill, of which 18.6 s is the trip and 1.5 min the milling.

What to read in it:

- **Shortest queue does best** although it loads mill A to 92% and B to 59%. It doesn't balance the mills: it balances the conveyors, and ties go to A. What it does well is avoid a mill that is down: when B stops, its conveyor fills and new parts go to A.
- **First available is the worst by far.** Mill A works all the time, and each part waits behind the 18 on A's conveyor: 26.8 minutes through A, while mill B is idle a third of the time. Almost every part is late.
- **Round robin and probability balance the mills exactly** (73% each) and still do worse than shortest queue: they keep sending half the parts to mill B while it's down. Through B takes 15.5 and 16.7 minutes. B's conveyor fills, the source waits, and about 2 fewer parts arrive an hour. Round robin beats probability because taking turns spaces the parts more evenly than drawing at random.
- **By type sends the same 60/40 split as shortest queue** (35.8 parts an hour to A, 24.1 to B, against 36.6 and 23.6) and takes 2.7 minutes longer. The average split is the same; what differs is that it doesn't react when B stops, or when A has a line.
- **By condition is a random split in disguise:** `due` is drawn at random, so half the parts go each way, as with probability, and the lead time is the same (12.7 against 12.9 minutes). Sending the urgent parts to the mill that never breaks down saves about one late part an hour (17.7 against 18.9), which is within the noise of 20 replications. Routing by what the part is decides who gets which path, not how long the paths are.

**Without breakdowns** (delete mill B's failure on the Modeling page), round robin is a little better than shortest queue: 5.3 ± 0.1 minutes against 5.5 ± 0.1, with probability at 6.4 ± 0.2. Shortest queue's edge in the current setup comes from steering around mill B's repairs.

## Repairs on mill B

[Repairs on mill B](model:decisions.mill_b_repairs): with the faster crew (3 to 8 minutes), mill B is down 5% of the time instead of 15%. The lead time falls from 8.0 to 6.0 ± 0.2 minutes, and late parts from 9.8 to 4.6 an hour. The rule matters less the shorter the stops: with the faster crew, round robin takes 6.2 ± 0.2 minutes, close to shortest queue.

## Which part inspection takes next

[The decision](model:decisions.inspection_order), with shortest queue at the source:

| Rule | Lead time | Late parts | From mill A to the end of inspection | From mill B |
|---|---|---|---|---|
| First come (current) | 7.96 min | 9.8 per h | 2.4 min | 2.6 min |
| Priority to mill A | 7.96 min | 9.8 per h | 1.4 min | 4.2 min |
| Round robin | 7.96 min | 9.8 per h | 2.5 min | 2.6 min |
| Lowest due | 7.96 min | 9.3 per h | 2.3 min | 2.8 min |

The lead time is the same to the second under every rule: inspection works whenever a part waits, and each part takes the same time whatever the order, so the total waiting doesn't change. Priority moves it: mill A's parts wait about a minute less, mill B's about 1.6 minutes more (fewer of them come from B, so B's parts lose more than A's gain). Taking the part due first saves about half a late part an hour, within the noise. In a line where some parts matter more than others, this is the decision that says which.

## Inspectors

[Inspectors](model:decisions.inspectors): with two, inspection is busy 42% of the time instead of 84%, and the lead time falls from 8.0 to 6.6 ± 0.3 minutes. A part now goes from either mill to the end of inspection in 1.1 minutes: 17.8 s on the conveyor and 50 s of inspection, with almost no wait. The input rule stops mattering: with two inspectors, priority to mill A gives exactly the same results as first come. A third inspector changes nothing more. A merging rule only decides something when parts wait at the merge.

## Things to try

- **Probability with other weights:** on the Modeling page, give `c_a` 0.6 and `c_b` 0.4 in the source's rule. That is about the split shortest queue makes, and the lead time is 10.8 ± 0.4 minutes, like by type: the same split, drawn blindly.
- **A shorter conveyor in front of mill A:** with first available and `c_a` 3 m long (6 parts), the lead time falls from 23.4 to 11.4 ± 0.3 minutes, since fewer parts wait in front of A before B gets any. Mill A is still busy all the time.
- **Another condition:** `when: "type == flange or due - now < 8 min"` mixes type and urgency in one route. It sends about half the parts each way, and gives 13.1 ± 0.6 minutes: the condition still doesn't look at the mills.

[Where it shows up](where-it-shows-up.md) lists the complete templates that use these rules.

# The concept

A simulation is only as good as the times it draws. This page is about the road from a column of measured times to a model whose results you can defend: what to put in the model, how to check it against reality, what to do about the inputs nobody measured, and how much a finite sample leaves unknown. [In SimuLancer](in-simulancer.md) shows each step on this template's model.

## Why the average alone is wrong

The 300 logged service times have a mean of 8.18 minutes. A model that serves every customer in exactly 8.18 minutes has the same workload: the two clerks are busy 82% of the time either way. But the queue is different. Queues come from variation: a few long services in a row and the line builds up; a run of short ones and a clerk sits idle, time that can't be saved for later.

For a queue like this one (random arrivals, several servers), the mean wait grows roughly with (1 + c²) / 2, where c is the service time's standard deviation over its mean. The logged times have a standard deviation of 5.01 minutes, so c² = 0.37. A constant time has c² = 0: it would predict waits about a quarter shorter than the same mean with the real spread, and the tail of long waits, which is what customers remember, would shrink with them. In this template's runs, a constant 8.18 minutes gives a mean wait of 8.45 minutes against 11.47 with the logged times as they are (120 replications each, ± 0.6 and ± 1.0 minutes): 26% shorter.

So a model needs the **distribution** of the times, not only their average. There are two ways to give it one.

## Fitted against empirical

- **A fitted distribution** picks a family (lognormal, gamma, Weibull...) and estimates its parameters from the data. It smooths the sample's accidents, extends a little beyond the values seen, and is written in one line. Its risk is the family itself: if the real process doesn't have that shape, the fitted one is wrong everywhere, and more data won't fix it.
- **The empirical distribution** uses the observed values as they are: every draw falls between two of them. It keeps whatever shape the data has, two humps included. Its risks are the sample's: it can't draw anything longer than the longest value observed, and with few values its shape is mostly noise.

How to choose: plot the data, then compare the fits with a goodness-of-fit measure. SimuLancer ranks them by the Kolmogorov-Smirnov distance D, the largest gap between the fitted distribution and the data's. Two things to keep in mind:

- **With few values, everything fits.** A test can only reject a family when the sample is big enough to show the difference. Here, a lognormal fits the 30 stopwatch times very well (D = 0.124, p = 0.72) and is clearly rejected by the 300 logged times (D = 0.096, p = 0.007): the same process, the same family, and only the larger sample can tell it's the wrong shape.
- **The tail matters most.** The lognormal fitted to the 300 logged times has a standard deviation of 4.38 minutes where the data has 5.01: it gives too few long services, and long services are what make queues. [Experiments](experiments.md#fitted-against-as-they-are) shows what that does to the wait.

When no family fits and there is plenty of data, use the empirical distribution. When data is scarce, a fitted distribution is usually safer, chosen as much for how the process works (a manual task is skewed: lognormal or gamma) as for its D.

## Validating against the real system

A model that runs and looks right can still be wrong about the real system. **Validation** compares its results with what the real system did, measured the same way: here, six weekly mean waits from the ticket system, six weekly means of the time from ticket to receipt, and one week of work sampling that found the cashier busy 50% of the time.

Two rules make the comparison fair:

- **Compare like with like.** A replication is one week of the model (40 opening hours), so it compares with weekly values. A week is a noisy thing: the real weekly mean waits range from 9.6 to 13.4 minutes, so a single week can't be compared with the model's long-run confidence interval, only with how much single weeks vary.
- **Several weeks have a mean of their own.** With six values, the question becomes whether the real mean and the model's differ by more than both have uncertainty. That's Welch's test, and SimuLancer answers it with *consistent*, *close* or *off*.

Agreement on one result isn't validation of everything. In this model the wait at the desk agrees with reality from the first run, while the guess for the cashier is less than half the real time: the wait at the desk doesn't depend on the cashier at all. Each observed result validates the parts of the model that move it.

## Calibrating what nobody measured

Some inputs are never measured: here, how long the cashier takes. The model starts with a guess of 1 minute. Its results are then *off* on two observed values: the time from ticket to receipt is 2 minutes short, and the cashier is busy 20% of the time where the work sampling found 50%.

**Calibration** searches for the value of the unknown input that brings the model's results closest to the observed ones. It's a fit like any other, with the same danger: a model tuned to six weeks will agree with those six weeks, even if it's wrong for another reason. Two safeguards:

- **Calibrate only what's genuinely unknown.** The desk's times were measured, so they stay as measured even if nudging them would bring the results a little closer.
- **Keep some periods out,** then check the calibrated model on them. Here weeks 7 and 8 were left out of the model on purpose; [Experiments](experiments.md#checking-the-calibration-on-weeks-left-out) checks the calibrated model against them.

A constant stands in for the unknown time because a single number is what the observed values can pin down: a mean. The shape of the cashier's time stays an assumption, which matters little here because the cashier is far from busy enough for a queue to form.

## Input uncertainty

A model's confidence intervals come from its replications: run more, and they narrow. They say nothing about the data the model was built from. The 300 logged times are one sample of the desk; another 300 customers would have had a slightly different mean (the standard error of the mean is 5.01 / √300 = 0.29 minutes, about 3.5%).

Near capacity, small differences in the input make large differences in the results. The clerks are busy about 82% of the time, and a 3.5% longer mean service time takes them to 85%, where the queue is much longer. So the wait at the desk is uncertain mostly because of the data, not because of the simulation: in this template's run, 98% of the uncertainty about the mean wait comes from the 300 logged times (see [In SimuLancer](in-simulancer.md#input-uncertainty)).

That uncertainty shrinks roughly with the square root of the sample size: four times the data for half the uncertainty, as long as the system is not so close to capacity that some plausible samples overload it. With 30 values, some do: the run can't even tell whether the clerks keep up.

The practical consequence: **more replications can't fix a small sample.** When most of the uncertainty comes from the data, collect more data on the inputs that move the results, or report the wider interval.

## Where this data comes from

Everything here is synthetic, generated with fixed seeds so that the right answers are known:

- **The "true" desk:** 80% of requests are routine, with a lognormal service time of mean 6.5 minutes and standard deviation 2.5 minutes; 20% are longer, a lognormal of mean 15 minutes and standard deviation 5 minutes. The overall mean is 8.2 minutes, and the mix of two kinds is why no single family fits 300 values well.
- **The samples:** 300 times for the ticket system's log and an independent 30 for the stopwatch study, rounded to 0.1 minutes, drawn with seed 7. By chance, the 30 have a mean of 8.84 minutes, 8% above the truth: an ordinary amount for a sample of 30 with this spread.
- **The cashier:** uniform between 1.5 and 3.5 minutes, a mean of 2.5.
- **The observed weeks:** a SimuLancer run of the true desk (the mixture, read from 20,000 draws, and the true cashier), eight replications of a 40-hour week after the same 16-hour warm-up, seed 90210. Weeks 1 to 6 are in the model; weeks 7 and 8 are kept for checking.

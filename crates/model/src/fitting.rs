//! Fitting distributions to observed durations, for `simulancer fit`, the
//! Modeling page's "Fit from data…" and a distribution fitted when the
//! model loads (`lognormal(fit: data/x.csv, column: minutes)`, #324). Each
//! candidate is fitted by maximum likelihood (uniform and triangular by
//! their range, PERT and beta by the data's range, mean and sd, a fixed time
//! added by the Anderson-Darling distance), ranked by the Kolmogorov-Smirnov
//! distance between its CDF and the data's, and written as the expression a
//! model takes.
//!
//! The p-values use Stephens' approximation of the Kolmogorov distribution.
//! They're optimistic, since the parameters come from the same data (Law,
//! *Simulation Modeling and Analysis*, §6.6): read them as a ranking aid, not
//! a test.

use simulancer_engine::spec::pert_shapes;
use simulancer_engine::stats::{incomplete_beta, ln_gamma, normal_cdf};

/// A CDF of a fitted distribution.
type Cdf = Box<dyn Fn(f64) -> f64>;

/// A distribution fitted to the data: its expression, CDF, mean and sd.
type Fitted = (String, Cdf, f64, f64);

/// A fitted candidate.
pub struct Candidate {
    /// The model expression, in the data's unit: `gamma(2.1, 3.4 min)`.
    pub expression: String,
    /// Kolmogorov-Smirnov distance to the data.
    pub ks: f64,
    /// Approximate p-value (optimistic: parameters were estimated).
    pub p: f64,
    pub mean: f64,
    pub sd: f64,
}

/// The candidates to suggest for the data, best (smallest KS distance) first.
/// `unit` is appended to times in the expressions.
///
/// Those with more parameters come near most data, so they have to earn their
/// place. One with a fixed time added is suggested when it's clearly closer
/// than the best of the others: at most [`CLEARLY_CLOSER`] of its distance. A
/// beta, only when nothing else fits (p below 0.05): with few values it would
/// often come before the gamma or the lognormal they came from, and cut their
/// tail.
pub fn fit(values: &[f64], unit: &str) -> Vec<Candidate> {
    let mut candidates = fit_every(values, unit);
    let beta = |c: &Candidate| c.expression.starts_with("beta(");
    let mut data = values.to_vec();
    data.sort_by(f64::total_cmp);
    let best = candidates.iter().find(|c| !beta(c)).map_or(0.0, |c| c.ks);
    let shifted = ranked(with_a_fixed_time(&data, unit), &data);
    candidates.extend(
        shifted
            .into_iter()
            .filter(|c| c.ks <= CLEARLY_CLOSER * best),
    );
    candidates.sort_by(|a, b| a.ks.total_cmp(&b.ks));
    if candidates.iter().any(|c| !beta(c) && c.p >= 0.05) {
        candidates.retain(|c| !beta(c));
    }
    candidates
}

/// Measured on generated data: 88% of the samples of 200 values from
/// `5 min + gamma(2, 1 min)` get it suggested, and at most 6% of those of 20
/// values or more from distributions that start at zero.
const CLEARLY_CLOSER: f64 = 2.0 / 3.0;

/// Every candidate without a fixed time added that the data allow, best first.
pub fn fit_every(values: &[f64], unit: &str) -> Vec<Candidate> {
    let mut data = values.to_vec();
    data.sort_by(f64::total_cmp);
    let n = data.len() as f64;
    let mean = data.iter().sum::<f64>() / n;
    let (min, max) = (data[0], data[data.len() - 1]);
    let mut out: Vec<Fitted> = from_zero(&data, unit);
    let apart = apart(min, max);
    if apart {
        let (a, b) = (min, max);
        let t = |v: f64| format!("{} {unit}", within(v, b - a));
        out.push((
            format!("uniform({}, {})", t(a), t(b)),
            Box::new(move |x| ((x - a) / (b - a)).clamp(0.0, 1.0)),
            (a + b) / 2.0,
            (b - a) / 12f64.sqrt(),
        ));
        // The mode that matches the mean, kept inside the range.
        let c = (3.0 * mean - a - b).clamp(a, b);
        let tri_mean = (a + b + c) / 3.0;
        let tri_var = (a * a + b * b + c * c - a * b - a * c - b * c) / 18.0;
        out.push((
            format!("triangular({}, {}, {})", t(a), t(c), t(b)),
            Box::new(move |x| triangular_cdf(x, a, c, b)),
            tri_mean,
            tri_var.sqrt(),
        ));
    }
    let sd = (data.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n).sqrt();
    if apart {
        // A PERT rarely gets near its ends, so its range is the data's made
        // wider on both sides until its sd, √((mean − a)(b − mean) / 7), is
        // the data's. Its mean is (a + 4c + b) / 6.
        let short_of = 7.0 * sd * sd - (mean - min) * (max - mean);
        let range = max - min;
        let wider = (((range * range + 4.0 * short_of).max(0.0).sqrt() - range) / 2.0).max(0.0);
        let (a, b) = ((min - wider).max(0.0), max + wider);
        let c = ((6.0 * mean - a - b) / 4.0).clamp(a, b);
        let (alpha, beta) = pert_shapes(a, c, b);
        let pert_mean = (a + 4.0 * c + b) / 6.0;
        let t = |v: f64| format!("{} {unit}", within(v, b - a));
        out.push((
            format!("pert({}, {}, {})", t(a), t(c), t(b)),
            Box::new(move |x| incomplete_beta(alpha, beta, (x - a) / (b - a))),
            pert_mean,
            ((pert_mean - a) * (b - pert_mean) / 7.0).sqrt(),
        ));
    }
    // The range a little wider than the data's, since the ends of what's
    // possible are rarely seen; then the shapes that match the mean and sd.
    if apart {
        let wider = (max - min) / n;
        let (a, b) = ((min - wider).max(0.0), max + wider);
        let m = (mean - a) / (b - a);
        let spread = m * (1.0 - m) / (sd / (b - a)).powi(2) - 1.0;
        let (alpha, beta) = (m * spread, (1.0 - m) * spread);
        let t = |v: f64| format!("{} {unit}", within(v, b - a));
        if alpha > 0.0 && beta > 0.0 {
            out.push((
                format!(
                    "beta({}, {}, {}, {})",
                    short(alpha),
                    short(beta),
                    t(a),
                    t(b)
                ),
                Box::new(move |x| incomplete_beta(alpha, beta, (x - a) / (b - a))),
                mean,
                sd,
            ));
        }
    }
    // A normal only where the cut at zero barely touches it: closer to zero,
    // the data are skewed, and the cut would move the mean away from the data's.
    if apart && mean >= 3.0 * sd {
        // Cut at zero, as the model draws it.
        let (mu, sigma) = (mean, sd);
        let below = normal_cdf(-mu / sigma);
        out.push((
            format!(
                "normal(mean: {} {unit}, sd: {} {unit})",
                within(mu, sigma),
                short(sigma)
            ),
            Box::new(move |x| ((normal_cdf((x - mu) / sigma) - below) / (1.0 - below)).max(0.0)),
            simulancer_engine::spec::Distribution::Normal {
                mean: mu,
                sd: sigma,
            }
            .mean(),
            sigma,
        ));
    }
    ranked(out, &data)
}

/// The fitted distributions with their distances to the sorted data, best first.
fn ranked(fitted: Vec<Fitted>, data: &[f64]) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = fitted
        .into_iter()
        .map(|(expression, cdf, mean, sd)| {
            let ks = ks_distance(data, &*cdf);
            Candidate {
                expression,
                ks,
                p: ks_p_value(ks, data.len()),
                mean,
                sd,
            }
        })
        .collect();
    candidates.sort_by(|a, b| a.ks.total_cmp(&b.ks));
    candidates
}

/// The distributions that start at zero and have no max, fitted by maximum
/// likelihood to `data`, sorted.
fn from_zero(data: &[f64], unit: &str) -> Vec<Fitted> {
    let t = |v: f64| format!("{} {unit}", short(v));
    let n = data.len() as f64;
    let mean = data.iter().sum::<f64>() / n;
    let (min, max) = (data[0], data[data.len() - 1]);
    let mut out: Vec<Fitted> = Vec::new();
    if mean > 0.0 {
        out.push((
            format!("exponential({})", t(mean)),
            Box::new(move |x| 1.0 - (-x / mean).exp()),
            mean,
            mean,
        ));
    }
    // The rest need every value above zero.
    if min <= 0.0 || !apart(min, max) {
        return out;
    }
    let logs: Vec<f64> = data.iter().map(|x| x.ln()).collect();
    let mean_log = logs.iter().sum::<f64>() / n;
    let sd_log = (logs.iter().map(|l| (l - mean_log).powi(2)).sum::<f64>() / n).sqrt();
    if sd_log > 0.0 {
        let (mu, sigma) = (mean_log, sd_log);
        let ln_mean = (mu + sigma * sigma / 2.0).exp();
        let ln_sd = ln_mean * (sigma * sigma).exp_m1().sqrt();
        out.push((
            format!(
                "lognormal(mean: {} {unit}, sd: {} {unit})",
                within(ln_mean, ln_sd),
                short(ln_sd)
            ),
            Box::new(move |x| normal_cdf((x.ln() - mu) / sigma)),
            ln_mean,
            ln_sd,
        ));
    }
    if let Some(shape) = gamma_shape(mean, mean_log) {
        let scale = mean / shape;
        out.push((
            format!("gamma({}, {})", short(shape), t(scale)),
            Box::new(move |x| gamma_p(shape, x / scale)),
            shape * scale,
            shape.sqrt() * scale,
        ));
    }
    if let Some((shape, scale)) = weibull(data, mean_log) {
        let m = scale * ln_gamma(1.0 + 1.0 / shape).exp();
        let m2 = scale * scale * ln_gamma(1.0 + 2.0 / shape).exp();
        out.push((
            format!("weibull({}, {})", short(shape), t(scale)),
            Box::new(move |x| 1.0 - (-(x / scale).powf(shape)).exp()),
            m,
            (m2 - m * m).max(0.0).sqrt(),
        ));
    }
    out
}

/// The distributions of [`from_zero`] with a fixed time added, as in
/// `5 min + gamma(2, 1 min)`: each with the fixed time that brings it closest
/// to the data, among times above zero and below the shortest.
///
/// Closest by the Anderson-Darling distance, which weighs both ends. The usual
/// shortcuts, taking the shortest time or a little less, put the minimum of a
/// lognormal too high, since few of its times come near it; and the maximum
/// likelihood has no maximum when the shape is below 1.
fn with_a_fixed_time(data: &[f64], unit: &str) -> Vec<Fitted> {
    let n = data.len();
    let mean = data.iter().sum::<f64>() / n as f64;
    let min = data[0];
    if min <= 0.0 || data[n - 1] <= min {
        return Vec::new();
    }
    let sd = (data.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64).sqrt();
    // Evenly spaced values stand in for a long column while searching.
    let few = n.min(MOST_SEARCHED);
    let sample: Vec<f64> = (0..few).map(|i| data[i * (n - 1) / (few - 1)]).collect();
    let above =
        |values: &[f64], fixed: f64| -> Vec<f64> { values.iter().map(|x| x - fixed).collect() };
    // By name, the closest fixed time so far: (distance, fixed time).
    let mut closest: Vec<(String, f64, f64)> = Vec::new();
    let mut below = 0.001;
    // From just below the shortest time down to zero, or to far enough below.
    while below < 20.0 {
        let fixed = min - below * (mean - min);
        below *= 1.25;
        if fixed <= 0.0 {
            break;
        }
        let rest = above(&sample, fixed);
        for (expression, cdf, ..) in from_zero(&rest, unit) {
            let distance = anderson_darling(&rest, &*cdf);
            let name = name_of(&expression);
            match closest.iter_mut().find(|(n, ..)| n == name) {
                Some(best) if distance < best.1 => (best.1, best.2) = (distance, fixed),
                Some(_) => {}
                None => closest.push((name.to_string(), distance, fixed)),
            }
        }
    }
    let mut out = Vec::new();
    for (name, _, fixed) in closest {
        // As precise as the spread asks for: 1000.3 min matters when the
        // times go from 1000.4 to 1002.
        let written = format!("{fixed:.*}", decimals(sd));
        let fixed: f64 = written.parse().expect("a number just written");
        if fixed <= 0.0 || fixed >= min {
            continue;
        }
        let fits = from_zero(&above(data, fixed), unit);
        for (expression, cdf, mean, sd) in fits {
            if name_of(&expression) == name {
                out.push((
                    format!("{} {unit} + {expression}", trimmed(&written)),
                    Box::new(move |x| cdf(x - fixed)) as Cdf,
                    fixed + mean,
                    sd,
                ));
            }
        }
    }
    out
}

/// The most values looked at while searching for a fixed time.
const MOST_SEARCHED: usize = 1000;

/// The distribution's name in `gamma(2, 1 min)`.
fn name_of(expression: &str) -> &str {
    expression.split('(').next().unwrap_or(expression)
}

/// Anderson-Darling distance between sorted data and `cdf`.
fn anderson_darling(data: &[f64], cdf: &dyn Fn(f64) -> f64) -> f64 {
    let n = data.len();
    let u: Vec<f64> = data
        .iter()
        .map(|x| cdf(*x).clamp(1e-12, 1.0 - 1e-12))
        .collect();
    let sum: f64 = (0..n)
        .map(|i| (2 * i + 1) as f64 * (u[i].ln() + (1.0 - u[n - 1 - i]).ln()))
        .sum();
    -sum / n as f64
}

/// Four significant digits, no trailing zeros.
pub fn short(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    trimmed(&format!("{v:.*}", decimals(v))).to_string()
}

/// `v` as [`short`] writes it, with more digits when a `spread` around it is
/// much smaller: 100000.1 and 100000.3 are apart, and `short` would write
/// 100000 for both. The rounding is at most 0.5% of the spread.
fn within(v: f64, spread: f64) -> String {
    let digits = decimals(v).max(decimals(spread).saturating_sub(1));
    trimmed(&format!("{v:.digits$}")).to_string()
}

/// Whether the shortest and the longest value differ once written: by less
/// than that, the values are all the same.
fn apart(min: f64, max: f64) -> bool {
    max > min && within(min, max - min) != within(max, max - min)
}

/// The decimals that give `v` four significant digits; none for zero.
fn decimals(v: f64) -> usize {
    if v == 0.0 {
        return 0;
    }
    (3 - v.abs().log10().floor() as i32).clamp(0, 10) as usize
}

/// Without the zeros after the decimal point that say nothing.
fn trimmed(number: &str) -> &str {
    if number.contains('.') {
        number.trim_end_matches('0').trim_end_matches('.')
    } else {
        number
    }
}

fn triangular_cdf(x: f64, a: f64, c: f64, b: f64) -> f64 {
    if x <= a {
        0.0
    } else if x >= b {
        1.0
    } else if x <= c {
        (x - a).powi(2) / ((b - a) * (c - a))
    } else {
        1.0 - (b - x).powi(2) / ((b - a) * (b - c))
    }
}

/// Largest gap between the data's step CDF and `cdf`; `data` is sorted.
fn ks_distance(data: &[f64], cdf: &dyn Fn(f64) -> f64) -> f64 {
    let n = data.len() as f64;
    data.iter()
        .enumerate()
        .map(|(i, x)| {
            let f = cdf(*x);
            (f - i as f64 / n).max((i + 1) as f64 / n - f)
        })
        .fold(0.0, f64::max)
}

/// P(D > d) for n values, by Stephens' approximation of Kolmogorov's distribution.
fn ks_p_value(d: f64, n: usize) -> f64 {
    let rn = (n as f64).sqrt();
    let lambda = (rn + 0.12 + 0.11 / rn) * d;
    if lambda < 0.2 {
        return 1.0;
    }
    let mut sum = 0.0;
    for j in 1..=100 {
        let j = j as f64;
        let term = 2.0
            * (if j % 2.0 == 1.0 { 1.0 } else { -1.0 })
            * (-2.0 * j * j * lambda * lambda).exp();
        sum += term;
        if term.abs() < 1e-12 {
            break;
        }
    }
    sum.clamp(0.0, 1.0)
}

/// Gamma shape by maximum likelihood: solves ln k − ψ(k) = ln(mean) − mean(ln x)
/// by Newton's method from Minka's starting point.
fn gamma_shape(mean: f64, mean_log: f64) -> Option<f64> {
    let s = mean.ln() - mean_log;
    if s <= 0.0 || !s.is_finite() {
        return None;
    }
    let mut k = (3.0 - s + ((s - 3.0).powi(2) + 24.0 * s).sqrt()) / (12.0 * s);
    for _ in 0..50 {
        let f = k.ln() - digamma(k) - s;
        let step = f / (1.0 / k - trigamma(k));
        let next = (k - step).max(k / 10.0);
        if (next - k).abs() < 1e-12 * k {
            return Some(next);
        }
        k = next;
    }
    k.is_finite().then_some(k)
}

/// Weibull shape and scale by maximum likelihood: the shape solves
/// Σ xᵏ ln x / Σ xᵏ − 1/k − mean(ln x) = 0 (increasing in k), by bisection.
fn weibull(data: &[f64], mean_log: f64) -> Option<(f64, f64)> {
    // Scaled by the largest value, so xᵏ can't overflow.
    let top = data[data.len() - 1];
    let g = |k: f64| {
        let (mut sum, mut weighted) = (0.0, 0.0);
        for x in data {
            let y = (x / top).powf(k);
            sum += y;
            weighted += y * x.ln();
        }
        weighted / sum - 1.0 / k - mean_log
    };
    let (mut lo, mut hi) = (0.02, 200.0);
    if g(lo) > 0.0 || g(hi) < 0.0 {
        return None;
    }
    for _ in 0..200 {
        let mid = (lo * hi).sqrt();
        if g(mid) < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi / lo < 1.0 + 1e-12 {
            break;
        }
    }
    let k = (lo * hi).sqrt();
    let mean_pow = data.iter().map(|x| (x / top).powf(k)).sum::<f64>() / data.len() as f64;
    Some((k, top * mean_pow.powf(1.0 / k)))
}

fn digamma(mut x: f64) -> f64 {
    let mut result = 0.0;
    while x < 6.0 {
        result -= 1.0 / x;
        x += 1.0;
    }
    let f = 1.0 / (x * x);
    result + x.ln()
        - 0.5 / x
        - f * (1.0 / 12.0 - f * (1.0 / 120.0 - f * (1.0 / 252.0 - f * (1.0 / 240.0 - f / 132.0))))
}

fn trigamma(mut x: f64) -> f64 {
    let mut result = 0.0;
    while x < 6.0 {
        result += 1.0 / (x * x);
        x += 1.0;
    }
    let f = 1.0 / (x * x);
    result
        + 1.0 / x
        + f / 2.0
        + f / x * (1.0 / 6.0 - f * (1.0 / 30.0 - f * (1.0 / 42.0 - f / 30.0)))
}

/// Regularized lower incomplete gamma P(a, x): a series below a + 1, a
/// continued fraction above (Numerical Recipes, §6.2).
fn gamma_p(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let front = (-x + a * x.ln() - ln_gamma(a)).exp();
    if x < a + 1.0 {
        let (mut term, mut sum, mut ap) = (1.0 / a, 1.0 / a, a);
        for _ in 0..1000 {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * 1e-15 {
                break;
            }
        }
        (sum * front).clamp(0.0, 1.0)
    } else {
        let tiny = 1e-300;
        let mut b = x + 1.0 - a;
        let mut c = 1.0 / tiny;
        let mut d = 1.0 / b;
        let mut h = d;
        for i in 1..1000 {
            let an = -(i as f64) * (i as f64 - a);
            b += 2.0;
            d = an * d + b;
            if d.abs() < tiny {
                d = tiny;
            }
            c = b + an / c;
            if c.abs() < tiny {
                c = tiny;
            }
            d = 1.0 / d;
            let delta = d * c;
            h *= delta;
            if (delta - 1.0).abs() < 1e-15 {
                break;
            }
        }
        (1.0 - front * h).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simulancer_engine::rng::Rng;
    use simulancer_engine::spec::Distribution;

    fn draws(d: &Distribution, n: usize) -> Vec<f64> {
        let mut rng = Rng::from_seed(20261127);
        (0..n).map(|_| rng.sample(d)).collect()
    }

    fn number_in(expression: &str, prefix: &str) -> f64 {
        let rest = &expression[expression.find(prefix).unwrap() + prefix.len()..];
        let end = rest.find([',', ' ', ')']).unwrap();
        rest[..end].parse().unwrap()
    }

    #[test]
    fn recovers_the_distribution_that_made_the_data() {
        let gamma = draws(
            &Distribution::Gamma {
                shape: 3.0,
                scale: 2.0,
            },
            5000,
        );
        let best = &fit(&gamma, "min")[0];
        assert!(best.expression.starts_with("gamma("), "{}", best.expression);
        assert!((number_in(&best.expression, "gamma(") - 3.0).abs() < 0.15);

        let weibull = draws(
            &Distribution::Weibull {
                shape: 2.5,
                scale: 10.0,
            },
            5000,
        );
        let best = &fit(&weibull, "min")[0];
        assert!(
            best.expression.starts_with("weibull("),
            "{}",
            best.expression
        );
        assert!((number_in(&best.expression, "weibull(") - 2.5).abs() < 0.1);

        let lognormal = draws(&Distribution::Lognormal { mean: 5.0, sd: 4.0 }, 5000);
        assert!(
            fit(&lognormal, "min")[0]
                .expression
                .starts_with("lognormal(")
        );

        let exponential = draws(&Distribution::Exponential { mean: 4.0 }, 5000);
        let fits = fit(&exponential, "min");
        let e = fits
            .iter()
            .find(|c| c.expression.starts_with("exponential("))
            .unwrap();
        assert!(e.p > 0.05, "{}", e.p);
        // Gamma and Weibull nest the exponential, so one of the three wins.
        assert!(
            ["exponential(", "gamma(", "weibull("]
                .iter()
                .any(|p| fits[0].expression.starts_with(p))
        );

        let uniform = draws(&Distribution::Uniform { min: 2.0, max: 6.0 }, 5000);
        assert!(fit(&uniform, "min")[0].expression.starts_with("uniform("));

        let normal = draws(
            &Distribution::Normal {
                mean: 50.0,
                sd: 5.0,
            },
            5000,
        );
        let best = &fit(&normal, "s")[0];
        assert!(
            best.expression.starts_with("normal("),
            "{}",
            best.expression
        );
        assert!((number_in(&best.expression, "mean: ") - 50.0).abs() < 0.5);
    }

    #[test]
    fn a_pert_and_a_beta_are_recovered() {
        let pert = draws(
            &Distribution::Pert {
                min: 1.0,
                mode: 2.0,
                max: 6.0,
            },
            5000,
        );
        let best = &fit(&pert, "min")[0];
        assert!(best.expression.starts_with("pert("), "{}", best.expression);
        let parameters: Vec<f64> = best.expression[5..]
            .split(',')
            .map(|p| p.trim().split(' ').next().unwrap().parse().unwrap())
            .collect();
        for (got, wanted) in parameters.iter().zip([1.0, 2.0, 6.0]) {
            assert!((got - wanted).abs() < 0.35, "{}", best.expression);
        }
        // Most at the ends: only a beta does that.
        let ends = draws(
            &Distribution::Beta {
                alpha: 0.6,
                beta: 0.8,
                min: 1.0,
                max: 6.0,
            },
            1000,
        );
        let best = &fit(&ends, "min")[0];
        assert!(best.expression.starts_with("beta("), "{}", best.expression);
        assert!((number_in(&best.expression, "beta(") - 0.6).abs() < 0.08);
    }

    /// A beta gets close to anything, so it's suggested only for want of
    /// something simpler; asked for by name (`fit:`), it's always there.
    #[test]
    fn a_beta_gives_way() {
        let gamma = Distribution::Gamma {
            shape: 3.0,
            scale: 2.0,
        };
        let data = draws(&gamma, 40);
        let has = |fits: Vec<Candidate>| fits.iter().any(|c| c.expression.starts_with("beta("));
        assert!(!has(fit(&data, "min")));
        assert!(has(fit_every(&data, "min")));
        // Two values, or all but one the same, still give something to draw from.
        for data in [&[1.0, 2.0][..], &[0.0, 0.0, 0.0, 0.0, 9.0]] {
            for c in fit_every(data, "min") {
                let read = crate::expr::parse_time_distribution(&c.expression, &Default::default());
                assert!(read.is_ok(), "{}: {read:?}", c.expression);
                assert!(c.ks.is_finite() && c.sd.is_finite(), "{}", c.expression);
            }
        }
    }

    /// Times that never go below 5 min: the others can't follow them, and the
    /// fixed time found is close to the one that made the data.
    #[test]
    fn a_fixed_time_is_found() {
        let above_five = |drawn: Distribution, n| {
            let d = Distribution::Shifted {
                fixed: 5.0,
                drawn: Box::new(drawn),
            };
            fit(&draws(&d, n), "min")
        };
        let fixed_in = |c: &Candidate| -> f64 {
            let (fixed, _) = c.expression.split_once(" min + ").expect("a fixed time");
            fixed.parse().unwrap()
        };
        let gamma = Distribution::Gamma {
            shape: 2.0,
            scale: 1.0,
        };
        let best = &above_five(gamma, 1000)[0];
        assert!((fixed_in(best) - 5.0).abs() < 0.2, "{}", best.expression);
        assert!((best.mean - 7.0).abs() < 0.2, "{}", best.mean);
        let lognormal = Distribution::Lognormal { mean: 2.0, sd: 1.5 };
        let best = &above_five(lognormal, 1000)[0];
        assert!(best.expression.contains(" + lognormal("));
        assert!((fixed_in(best) - 5.0).abs() < 0.2, "{}", best.expression);
        // What's printed is what was fitted, and the model reads it.
        let read = crate::expr::parse_time_distribution(&best.expression, &Default::default());
        let mean = read.unwrap().mean() / 60.0;
        assert!((mean - best.mean).abs() < 0.01, "{mean} vs {}", best.mean);
    }

    /// Times that start at zero, or a few values, don't get one for nothing.
    #[test]
    fn a_fixed_time_earns_its_place() {
        let gamma = Distribution::Gamma {
            shape: 2.0,
            scale: 1.0,
        };
        let exponential = Distribution::Exponential { mean: 4.0 };
        let normal = Distribution::Normal {
            mean: 50.0,
            sd: 5.0,
        };
        for d in [gamma, exponential, normal] {
            for n in [30, 200, 3000] {
                let fits = fit(&draws(&d, n), "min");
                assert!(
                    fits.iter().all(|c| !c.expression.contains('+')),
                    "{n} of {d:?}: {}",
                    fits[0].expression
                );
            }
        }
        for data in [&[1.0, 2.0][..], &[0.0, 1.0, 2.0], &[3.0, 3.0, 3.0, 3.1]] {
            for c in fit(data, "min") {
                let read = crate::expr::parse_time_distribution(&c.expression, &Default::default());
                assert!(read.is_ok(), "{}: {read:?}", c.expression);
            }
        }
    }

    /// Values close to each other and far from zero keep apart when written:
    /// the model reads back what was fitted.
    #[test]
    fn nearly_equal_values_are_fitted() {
        let data: Vec<f64> = (0..15).map(|i| 100_000.1 + 0.1 * (i % 3) as f64).collect();
        let fits = fit_every(&data, "s");
        for name in [
            "uniform",
            "triangular",
            "pert",
            "beta",
            "normal",
            "lognormal",
        ] {
            let c = fits
                .iter()
                .find(|c| name_of(&c.expression) == name)
                .unwrap_or_else(|| panic!("no {name}"));
            let read = crate::expr::parse_time_distribution(&c.expression, &Default::default());
            let mean = read
                .unwrap_or_else(|e| panic!("{}: {e}", c.expression))
                .mean();
            assert!((mean - 100_000.2).abs() < 0.001, "{}: {mean}", c.expression);
        }
        // Apart by less than any time a model takes: the same value, as far as
        // a range goes, so none is suggested rather than one the model refuses.
        for data in [&[0.3, 0.1 + 0.2][..], &[5.0, 5.0 + 1e-14]] {
            for c in fit_every(data, "s") {
                let read = crate::expr::parse_time_distribution(&c.expression, &Default::default());
                assert!(read.is_ok(), "{}: {read:?}", c.expression);
            }
        }
    }

    #[test]
    fn special_functions() {
        // P(1, x) is the exponential CDF; P(a, x) for a = 2.5 at x = 2.5 is 0.584.
        assert!((gamma_p(1.0, 2.0) - (1.0 - (-2.0f64).exp())).abs() < 1e-12);
        assert!((gamma_p(2.5, 2.5) - 0.584_119_4).abs() < 1e-6);
        assert!((gamma_p(3.0, 10.0) - 0.997_230_3).abs() < 1e-6);
        assert!((normal_cdf(1.96) - 0.975).abs() < 1e-4);
        assert!((normal_cdf(-1.0) - 0.158_655_25).abs() < 1e-6);
        assert!((digamma(1.0) + std::f64::consts::EULER_GAMMA).abs() < 1e-9);
        assert!((trigamma(1.0) - std::f64::consts::PI.powi(2) / 6.0).abs() < 1e-9);
        assert!((ks_p_value(0.0, 100) - 1.0).abs() < 1e-12);
        // λ ≈ 1.36 gives p ≈ 0.05.
        assert!((ks_p_value(1.358 / (10.0 + 0.12 + 0.011), 100) - 0.05).abs() < 0.002);
    }

    #[test]
    fn short_numbers() {
        assert_eq!(short(2.71234), "2.712");
        assert_eq!(short(1234.6), "1235");
        assert_eq!(short(0.012345), "0.01235");
        assert_eq!(short(2.0), "2");
        // As `short`, unless the spread needs more.
        assert_eq!(within(52.3456, 20.0), "52.35");
        assert_eq!(within(1234.6, 300.0), "1235");
        assert_eq!(within(100_000.1, 0.2), "100000.1");
    }
}

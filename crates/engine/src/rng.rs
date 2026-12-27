//! Random numbers, implemented here rather than taken from a crate so that a
//! seed produces the same results forever, independent of dependency versions.
//!
//! Generator: xoshiro256++. Every random input of the model (a source's
//! arrivals, a server's process times, each failure's uptimes and downtimes)
//! gets its own stream, derived from the experiment seed, the replication
//! number and the input's name. Changing one input therefore doesn't shift
//! the random numbers of the others (common random numbers across scenarios).

use std::f64::consts::TAU;

use crate::spec::{Count, Distribution, pert_shapes};

#[derive(Debug, Clone)]
pub struct Rng {
    s: [u64; 4],
}

/// SplitMix64 finalizer: a fast, well-mixed 64-bit hash.
fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// FNV-1a, to turn stream names into numbers.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xCBF2_9CE4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01B3)
    })
}

impl Rng {
    pub fn from_seed(seed: u64) -> Rng {
        let mut s = [0; 4];
        let mut state = seed;
        for word in &mut s {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            *word = mix(state);
        }
        if s == [0; 4] {
            s[0] = 1; // the one state xoshiro can't leave
        }
        Rng { s }
    }

    /// The stream for one named random input in one replication.
    pub fn stream(seed: u64, replication: u32, name: &str) -> Rng {
        Rng::from_seed(mix(mix(mix(seed) ^ u64::from(replication)) ^ fnv1a(name)))
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.s;
        let result = s[0].wrapping_add(s[3]).rotate_left(23).wrapping_add(s[0]);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// Uniform in (0, 1]. Never 0, so `ln` is always finite.
    pub fn open01(&mut self) -> f64 {
        1.0 - (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// Draws a value in seconds. Inverse-transform sampling wherever there's a
    /// closed form, so each draw uses exactly one number from the stream.
    /// A whole number of parts.
    pub fn count(&mut self, count: &Count) -> u32 {
        match *count {
            Count::Fixed(n) => n,
            Count::Uniform { min, max } => {
                let span = f64::from(max - min + 1);
                let k = ((1.0 - self.open01()) * span).floor() as u32; // [0, span)
                min + k.min(max - min)
            }
            Count::Discrete {
                ref values,
                ref cumulative,
            } => values[self.pick(cumulative)],
        }
    }

    /// An index by cumulative probabilities (rising to 1), from one number.
    fn pick(&mut self, cumulative: &[f64]) -> usize {
        let u = 1.0 - self.open01(); // [0, 1)
        cumulative
            .partition_point(|c| *c <= u)
            .min(cumulative.len() - 1)
    }

    pub fn sample(&mut self, distribution: &Distribution) -> f64 {
        match *distribution {
            Distribution::Constant(value) => value,
            Distribution::Exponential { mean } => -mean * self.open01().ln(),
            Distribution::Uniform { min, max } => max - (max - min) * self.open01(),
            Distribution::Triangular { min, mode, max } => {
                let u = 1.0 - self.open01(); // [0, 1)
                let split = (mode - min) / (max - min);
                if u < split {
                    min + (u * (max - min) * (mode - min)).sqrt()
                } else {
                    max - ((1.0 - u) * (max - min) * (max - mode)).sqrt()
                }
            }
            Distribution::Pert { min, mode, max } => {
                let (alpha, beta) = pert_shapes(min, mode, max);
                self.between(min, max, alpha, beta)
            }
            Distribution::Beta {
                alpha,
                beta,
                min,
                max,
            } => self.between(min, max, alpha, beta),
            Distribution::Normal { mean, sd } => loop {
                // Truncated at zero by drawing again: with `mean` positive, at
                // least half the draws are kept.
                let x = mean + sd * self.standard_normal();
                if x >= 0.0 {
                    break x;
                }
            },
            Distribution::Lognormal { mean, sd } => {
                let sigma2 = (1.0 + (sd * sd) / (mean * mean)).ln();
                let mu = mean.ln() - sigma2 / 2.0;
                (mu + sigma2.sqrt() * self.standard_normal()).exp()
            }
            Distribution::Weibull { shape, scale } => {
                scale * (-self.open01().ln()).powf(1.0 / shape)
            }
            Distribution::Gamma { shape, scale } => scale * self.standard_gamma(shape),
            Distribution::Empirical { ref points } => {
                let p = (1.0 - self.open01()) * (points.len() - 1) as f64; // [0, n - 1)
                let i = (p.floor() as usize).min(points.len() - 2);
                points[i] + (p - i as f64) * (points[i + 1] - points[i])
            }
            Distribution::Discrete {
                ref values,
                ref cumulative,
            } => values[self.pick(cumulative)],
            Distribution::Shifted { fixed, ref drawn } => fixed + self.sample(drawn),
        }
    }

    /// Beta(alpha, beta) over `min` to `max`, from two gammas.
    fn between(&mut self, min: f64, max: f64, alpha: f64, beta: f64) -> f64 {
        let x = self.standard_gamma(alpha);
        let sum = x + self.standard_gamma(beta);
        let share = if sum > 0.0 && sum.is_finite() {
            x / sum
        } else if self.open01() * (alpha + beta) <= alpha {
            // Shapes so close to zero that both gammas are: one end or the other.
            1.0
        } else {
            0.0
        };
        (min + share * (max - min)).min(max)
    }

    /// Gamma(shape, 1) by Marsaglia & Tsang (2000). A rejection method, so the
    /// number of draws from the stream varies (about 2.1 to 2.6 on average).
    fn standard_gamma(&mut self, shape: f64) -> f64 {
        if shape < 1.0 {
            // Gamma(a) = Gamma(a + 1) × U^(1/a)
            let u = self.open01();
            return self.standard_gamma(shape + 1.0) * u.powf(1.0 / shape);
        }
        let d = shape - 1.0 / 3.0;
        let c = 1.0 / (9.0 * d).sqrt();
        loop {
            let x = self.standard_normal();
            let v = 1.0 + c * x;
            if v <= 0.0 {
                continue;
            }
            let v = v * v * v;
            if self.open01().ln() < 0.5 * x * x + d - d * v + d * v.ln() {
                return d * v;
            }
        }
    }

    /// Box-Muller, using one of the pair. Two numbers from the stream per draw.
    fn standard_normal(&mut self) -> f64 {
        let r = (-2.0 * self.open01().ln()).sqrt();
        r * (TAU * self.open01()).cos()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xoshiro_reference_output() {
        // Reference implementation, state {1, 2, 3, 4}: first output is
        // rotl(1 + 4, 23) + 1.
        let mut rng = Rng { s: [1, 2, 3, 4] };
        assert_eq!(rng.next_u64(), 41_943_041);
    }

    #[test]
    fn streams_are_reproducible_and_distinct() {
        let a = Rng::stream(7, 1, "server/lathe/process").next_u64();
        assert_eq!(a, Rng::stream(7, 1, "server/lathe/process").next_u64());
        assert_ne!(a, Rng::stream(7, 2, "server/lathe/process").next_u64());
        assert_ne!(a, Rng::stream(7, 1, "server/mill/process").next_u64());
        assert_ne!(a, Rng::stream(8, 1, "server/lathe/process").next_u64());
    }

    /// Sample mean and standard deviation.
    fn moments(distribution: &Distribution) -> (f64, f64) {
        let mut rng = Rng::from_seed(42);
        let n = 400_000;
        let draws: Vec<f64> = (0..n).map(|_| rng.sample(distribution)).collect();
        let mean = draws.iter().sum::<f64>() / n as f64;
        let var = draws.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
        (mean, var.sqrt())
    }

    fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
        assert!(
            (actual - expected).abs() <= tolerance * expected.abs(),
            "{what}: got {actual}, expected {expected}"
        );
    }

    #[test]
    fn distribution_moments() {
        // (distribution, mean, sd)
        let cases = [
            (Distribution::Exponential { mean: 60.0 }, 60.0, 60.0),
            (
                Distribution::Uniform {
                    min: 4.0,
                    max: 12.0,
                },
                8.0,
                8.0 / 12f64.sqrt(),
            ),
            (
                Distribution::Triangular {
                    min: 30.0,
                    mode: 48.0,
                    max: 72.0,
                },
                50.0,
                ((30f64 * 30.0 + 48.0 * 48.0 + 72.0 * 72.0
                    - 30.0 * 48.0
                    - 30.0 * 72.0
                    - 48.0 * 72.0)
                    / 18.0)
                    .sqrt(),
            ),
            // A PERT's variance is (mean − min)(max − mean) / 7.
            (
                Distribution::Pert {
                    min: 30.0,
                    mode: 48.0,
                    max: 72.0,
                },
                49.0,
                (19.0f64 * 23.0 / 7.0).sqrt(),
            ),
            // The most likely time can be the shortest.
            (
                Distribution::Pert {
                    min: 30.0,
                    mode: 30.0,
                    max: 72.0,
                },
                37.0,
                (7.0f64 * 35.0 / 7.0).sqrt(),
            ),
            // A beta's variance is αβ / ((α + β)² (α + β + 1)), over [0, 1].
            (
                Distribution::Beta {
                    alpha: 2.0,
                    beta: 5.0,
                    min: 10.0,
                    max: 24.0,
                },
                14.0,
                14.0 * (10.0f64 / (49.0 * 8.0)).sqrt(),
            ),
            (
                Distribution::Beta {
                    alpha: 0.5,
                    beta: 0.5,
                    min: 0.0,
                    max: 8.0,
                },
                4.0,
                8.0 * (0.125f64).sqrt(),
            ),
            (
                Distribution::Lognormal {
                    mean: 600.0,
                    sd: 240.0,
                },
                600.0,
                240.0,
            ),
            // Piecewise linear over [1, 2], [2, 4], [4, 8], each 1/3 likely:
            // mean (1.5 + 3 + 6) / 3; E[X²] = Σ (a² + ab + b²) / 3 / 3 = 147 / 9.
            (
                Distribution::Empirical {
                    points: vec![1.0, 2.0, 4.0, 8.0].into(),
                },
                3.5,
                (147.0f64 / 9.0 - 3.5 * 3.5).sqrt(),
            ),
            // 2, 5, 9 with 20%, 50%, 30%: mean 5.6, E[X²] 37.6.
            (
                Distribution::Discrete {
                    values: vec![2.0, 5.0, 9.0].into(),
                    cumulative: vec![0.2, 0.7, 1.0].into(),
                },
                5.6,
                (37.6f64 - 5.6 * 5.6).sqrt(),
            ),
            (
                Distribution::Shifted {
                    fixed: 300.0,
                    drawn: Box::new(Distribution::Gamma {
                        shape: 4.0,
                        scale: 60.0,
                    }),
                },
                540.0,
                120.0,
            ),
        ];
        for (distribution, mean, sd) in cases {
            assert_close(
                distribution.mean(),
                mean,
                1e-12,
                &format!("{distribution:?} exact mean"),
            );
            let (m, s) = moments(&distribution);
            assert_close(m, mean, 0.01, &format!("{distribution:?} mean"));
            assert_close(s, sd, 0.02, &format!("{distribution:?} sd"));
        }
    }

    /// The normal is cut at zero by drawing again. With the mean far from
    /// zero it's the normal itself; at mean = sd, the cut raises the mean to
    /// μ + σλ and narrows the sd to σ√(1 + αλ − λ²), with α = −1 and
    /// λ = φ(1) / Φ(1) = 0.287600.
    #[test]
    fn the_normal_is_cut_at_zero() {
        let lambda: f64 = 0.241_970_72 / 0.841_344_75;
        let cases = [
            (50.0, 5.0, 50.0, 5.0),
            (
                60.0,
                60.0,
                60.0 + 60.0 * lambda,
                60.0 * (1.0 - lambda - lambda * lambda).sqrt(),
            ),
        ];
        for (mu, sigma, mean, sd) in cases {
            let distribution = Distribution::Normal {
                mean: mu,
                sd: sigma,
            };
            assert_close(
                distribution.mean(),
                mean,
                1e-6,
                &format!("{distribution:?} exact mean"),
            );
            let (m, s) = moments(&distribution);
            assert_close(m, mean, 0.01, &format!("{distribution:?} mean"));
            assert_close(s, sd, 0.02, &format!("{distribution:?} sd"));
        }
        let mut rng = Rng::from_seed(9);
        let cut = Distribution::Normal { mean: 1.0, sd: 3.0 };
        assert!((0..100_000).all(|_| rng.sample(&cut) >= 0.0));
    }

    #[test]
    fn discrete_counts_follow_their_probabilities() {
        let mut rng = Rng::from_seed(3);
        let count = Count::Discrete {
            values: vec![1, 2, 4].into(),
            cumulative: vec![0.25, 0.75, 1.0].into(),
        };
        assert!((count.mean() - 2.25).abs() < 1e-12);
        let n = 200_000;
        let mut seen = [0usize; 5];
        for _ in 0..n {
            seen[rng.count(&count) as usize] += 1;
        }
        assert_eq!(seen[0] + seen[3], 0);
        for (value, p) in [(1, 0.25), (2, 0.5), (4, 0.25)] {
            let share = seen[value] as f64 / n as f64;
            assert!((share - p).abs() < 0.005, "{value}: {share}");
        }
    }

    #[test]
    fn empirical_stays_within_the_observations() {
        let mut rng = Rng::from_seed(5);
        let d = Distribution::Empirical {
            points: vec![3.0, 3.5, 10.0].into(),
        };
        let draws: Vec<f64> = (0..100_000).map(|_| rng.sample(&d)).collect();
        assert!(draws.iter().all(|x| (3.0..=10.0).contains(x)));
        // Half the draws fall in each gap.
        let low = draws.iter().filter(|x| **x < 3.5).count() as f64 / draws.len() as f64;
        assert!((low - 0.5).abs() < 0.01, "{low}");
    }

    #[test]
    fn samples_stay_in_range() {
        let mut rng = Rng::from_seed(1);
        let tri = Distribution::Triangular {
            min: 1.0,
            mode: 2.0,
            max: 5.0,
        };
        let uni = Distribution::Uniform { min: 3.0, max: 4.0 };
        let pert = Distribution::Pert {
            min: 1.0,
            mode: 5.0,
            max: 5.0,
        };
        // Shapes near zero and huge ones are still numbers in the range.
        let betas =
            [(1e-6, 1e-6), (1e-3, 40.0), (1e12, 1e12), (1e308, 1e308)].map(|(alpha, beta)| {
                Distribution::Beta {
                    alpha,
                    beta,
                    min: 1.0,
                    max: 5.0,
                }
            });
        for _ in 0..100_000 {
            let t = rng.sample(&tri);
            assert!((1.0..=5.0).contains(&t), "{t}");
            let u = rng.sample(&uni);
            assert!((3.0..=4.0).contains(&u), "{u}");
            for d in betas.iter().chain([&pert]) {
                let x = rng.sample(d);
                assert!((1.0..=5.0).contains(&x), "{d:?}: {x}");
            }
            assert!(rng.sample(&Distribution::Exponential { mean: 1.0 }) >= 0.0);
        }
    }
}

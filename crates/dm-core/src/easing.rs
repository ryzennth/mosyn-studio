use serde::{Deserialize, Serialize};

/// All 9 easing curve types matching the motion editor feature specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Easing {
    Linear,
    CubicBezier {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    },
    Step {
        steps: u32,
        hold_start: bool,
    },
    Bounce {
        bounces: u32,
        damping: f32,
    },
    Elastic {
        amplitude: f32,
        period: f32,
    },
    ElasticStep {
        amplitude: f32,
        period: f32,
        steps: u32,
    },
    Cyclic {
        cycles: f32,
        phase: f32,
    },
    Random {
        seed: u64,
        smoothness: f32,
    },
    Reversed {
        inner: Box<Easing>,
    },
}

impl Default for Easing {
    fn default() -> Self {
        Self::Linear
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Smoothing {
    #[default]
    None,
    Auto,
    Continuous,
}

impl Easing {
    pub const EASE_IN: Self = Self::CubicBezier {
        x1: 0.42,
        y1: 0.0,
        x2: 1.0,
        y2: 1.0,
    };

    pub const EASE_OUT: Self = Self::CubicBezier {
        x1: 0.0,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };

    pub const EASE_IN_OUT: Self = Self::CubicBezier {
        x1: 0.42,
        y1: 0.0,
        x2: 0.58,
        y2: 1.0,
    };

    /// Evaluates the easing function for normalized progress `t` in `[0, 1]`.
    pub fn evaluate(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }

        match self {
            Self::Linear => t,
            Self::CubicBezier { x1, y1, x2, y2 } => eval_cubic_bezier(*x1, *y1, *x2, *y2, t),
            Self::Step { steps, hold_start } => {
                let n = (*steps).max(1) as f32;
                if *hold_start {
                    (t * n).floor() / n
                } else {
                    (t * n).ceil() / n
                }
            }
            Self::Bounce { bounces, damping } => {
                let b = (*bounces).max(1) as f32;
                let decay = (*damping).clamp(0.01, 0.99).powf(t * b);
                let wave = (t * b * std::f32::consts::PI).cos().abs();
                1.0 - wave * decay * (1.0 - t)
            }
            Self::Elastic { amplitude, period } => {
                let a = (*amplitude).max(1.0);
                let p = (*period).max(0.05);
                let s = p / (2.0 * std::f32::consts::PI) * (1.0 / a).asin();
                a * 2.0_f32.powf(-10.0 * t)
                    * ((t - s) * (2.0 * std::f32::consts::PI) / p).sin()
                    + 1.0
            }
            Self::ElasticStep {
                amplitude,
                period,
                steps,
            } => {
                let n = (*steps).max(1) as f32;
                let st = (t * n).floor() / n;
                Self::Elastic {
                    amplitude: *amplitude,
                    period: *period,
                }
                .evaluate(st)
            }
            Self::Cyclic { cycles, phase } => {
                let angle = (t * *cycles + *phase) * 2.0 * std::f32::consts::PI;
                0.5 - 0.5 * angle.cos()
            }
            Self::Random { seed, smoothness } => {
                let s = (*smoothness).clamp(0.0, 1.0);
                let steps = (12.0 * (1.0 - s * 0.75)).round().max(2.0);
                let scaled = t * steps;
                let idx = scaled.floor() as u64;
                let frac = scaled - scaled.floor();
                let r0 = hash_unit(*seed ^ idx);
                let r1 = hash_unit(*seed ^ (idx + 1));
                let blend = frac * frac * (3.0 - 2.0 * frac);
                let raw = r0 + (r1 - r0) * blend;
                // Anchor endpoints softly toward 0 and 1.
                t * (1.0 - s * 0.5) + raw * (s * 0.5)
            }
            Self::Reversed { inner } => 1.0 - inner.evaluate(1.0 - t),
        }
    }

    /// Splits a `CubicBezier` curve into two sub-curves at parameter `t` using De Casteljau's algorithm.
    /// Returns `None` for non-Bezier curves.
    pub fn split_bezier(&self, t: f32) -> Option<(Self, Self)> {
        let Self::CubicBezier { x1, y1, x2, y2 } = *self else {
            return None;
        };
        let t = t.clamp(0.001, 0.999);
        let lerp = |a: f32, b: f32| a + (b - a) * t;

        let p01 = (lerp(0.0, x1), lerp(0.0, y1));
        let p12 = (lerp(x1, x2), lerp(y1, y2));
        let p23 = (lerp(x2, 1.0), lerp(y2, 1.0));
        let p012 = (lerp(p01.0, p12.0), lerp(p01.1, p12.1));
        let p123 = (lerp(p12.0, p23.0), lerp(p12.1, p23.1));
        let p0123 = (lerp(p012.0, p123.0), lerp(p012.1, p123.1));

        let sx = p0123.0.max(1e-5);
        let sy = p0123.1.abs().max(1e-5) * p0123.1.signum().max(1.0);
        let left = Self::CubicBezier {
            x1: p01.0 / sx,
            y1: if p0123.1.abs() > 1e-5 { p01.1 / p0123.1 } else { p01.1 / sy },
            x2: p012.0 / sx,
            y2: if p0123.1.abs() > 1e-5 { p012.1 / p0123.1 } else { p012.1 / sy },
        };

        let rx = (1.0 - p0123.0).max(1e-5);
        let ry = 1.0 - p0123.1;
        let right = Self::CubicBezier {
            x1: (p123.0 - p0123.0) / rx,
            y1: if ry.abs() > 1e-5 { (p123.1 - p0123.1) / ry } else { p123.1 - p0123.1 },
            x2: (p23.0 - p0123.0) / rx,
            y2: if ry.abs() > 1e-5 { (p23.1 - p0123.1) / ry } else { p23.1 - p0123.1 },
        };
        Some((left, right))
    }
}

fn eval_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, target_x: f32) -> f32 {
    let x1 = x1.clamp(0.0, 1.0);
    let x2 = x2.clamp(0.0, 1.0);
    // Solve B_x(u) = target_x using safeguarded Newton-Raphson.
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut u = target_x;
    for _ in 0..8 {
        let bx = sample_bezier(x1, x2, u) - target_x;
        if bx.abs() < 1e-6 {
            break;
        }
        if bx < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx = sample_bezier_deriv(x1, x2, u);
        if dx.abs() > 1e-6 {
            let next = u - bx / dx;
            u = if next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        } else {
            u = 0.5 * (lo + hi);
        }
    }
    sample_bezier(y1, y2, u)
}

#[inline]
fn sample_bezier(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn sample_bezier_deriv(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

fn hash_unit(mut x: u64) -> f32 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    ((x >> 40) as f32) / ((1_u32 << 24) as f32)
}

use serde::{Deserialize, Serialize};

use crate::keyframe::Keyable;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReTimingMethod {
    Stretch,
    Freeze,
    Loop,
    LoopStretch,
    Blank,
    #[default]
    Off,
}

/// Maps local element playback time into source media / nested scene time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimeMapping {
    pub method: ReTimingMethod,
    pub in_mark_ms: f64,
    pub out_mark_ms: f64,
    pub adapt_frame_rate: bool,
}

impl Default for TimeMapping {
    fn default() -> Self {
        Self {
            method: ReTimingMethod::Off,
            in_mark_ms: 0.0,
            out_mark_ms: 0.0,
            adapt_frame_rate: false,
        }
    }
}

impl TimeMapping {
    /// Returns mapped source timestamp in milliseconds, or `None` when `Blank` hides the frame.
    pub fn map_time(
        &self,
        local_time_ms: f64,
        element_duration_ms: f64,
        source_duration_ms: f64,
        speed_map: Option<&Keyable<f32>>,
    ) -> Option<f64> {
        if source_duration_ms <= 0.0 {
            return Some(local_time_ms.max(0.0));
        }
        let t = match speed_map {
            Some(sm) if sm.is_animated() => integrate_speed(sm, local_time_ms, 32),
            Some(sm) => local_time_ms * f64::from(sm.value.max(0.0)),
            None => local_time_ms,
        };

        match self.method {
            ReTimingMethod::Off => Some(t.clamp(0.0, source_duration_ms)),
            ReTimingMethod::Freeze => {
                if t <= source_duration_ms {
                    Some(t.max(0.0))
                } else {
                    Some(source_duration_ms)
                }
            }
            ReTimingMethod::Blank => {
                if t < 0.0 || t > source_duration_ms {
                    None
                } else {
                    Some(t)
                }
            }
            ReTimingMethod::Loop => Some(t.rem_euclid(source_duration_ms)),
            ReTimingMethod::Stretch => {
                if element_duration_ms <= 0.0 {
                    Some(0.0)
                } else {
                    let ratio = (t / element_duration_ms).clamp(0.0, 1.0);
                    Some(ratio * source_duration_ms)
                }
            }
            ReTimingMethod::LoopStretch => {
                let start = self.in_mark_ms.clamp(0.0, source_duration_ms);
                let end = if self.out_mark_ms > start {
                    self.out_mark_ms.min(source_duration_ms)
                } else {
                    source_duration_ms
                };
                let loop_len = end - start;
                if loop_len <= 1e-6 {
                    Some(start)
                } else {
                    Some(start + (t - start).max(0.0).rem_euclid(loop_len))
                }
            }
        }
    }
}

/// Trapezoidal numerical integration of a speed multiplier curve from `0` to `end_ms`.
fn integrate_speed(speed_map: &Keyable<f32>, end_ms: f64, steps: usize) -> f64 {
    if end_ms <= 0.0 || steps == 0 {
        return 0.0;
    }
    let dt = end_ms / steps as f64;
    let mut sum = 0.0;
    let mut prev = f64::from(speed_map.evaluate(0.0).max(0.0));
    for i in 1..=steps {
        let cur = f64::from(speed_map.evaluate(dt * i as f64).max(0.0));
        sum += 0.5 * (prev + cur) * dt;
        prev = cur;
    }
    sum
}

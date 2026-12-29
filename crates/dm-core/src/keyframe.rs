use serde::{Deserialize, Serialize};

use crate::easing::{Easing, Smoothing};
use crate::error::CoreError;
use crate::math::Lerp;

/// Single keyframe storing a value at normalized or millisecond timestamp `time`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyframe<T> {
    pub value: T,
    /// Time in milliseconds relative to element `start_time` (or scene time when global).
    pub time_ms: f64,
    /// Easing curve from this keyframe toward the next keyframe.
    pub easing: Easing,
    pub smoothing: Smoothing,
}

impl<T> Keyframe<T> {
    pub fn new(value: T, time_ms: f64) -> Self {
        Self {
            value,
            time_ms,
            easing: Easing::Linear,
            smoothing: Smoothing::None,
        }
    }

    pub fn with_easing(mut self, easing: Easing) -> Self {
        self.easing = easing;
        self
    }
}

/// Property that holds either a constant value or a sorted list of keyframes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Keyable<T> {
    pub value: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<Keyframe<T>>,
}

impl<T: Default> Default for Keyable<T> {
    fn default() -> Self {
        Self::constant(T::default())
    }
}

impl<T> Keyable<T> {
    pub fn constant(value: T) -> Self {
        Self {
            value,
            keyframes: Vec::new(),
        }
    }

    pub fn is_animated(&self) -> bool {
        !self.keyframes.is_empty()
    }

    /// Inserts a keyframe (or replaces one within `epsilon_ms`), keeping keyframes sorted by time.
    pub fn set_keyframe(
        &mut self,
        kf: Keyframe<T>,
        epsilon_ms: f64,
    ) -> Result<(), CoreError> {
        if !kf.time_ms.is_finite() {
            return Err(CoreError::InvalidTime(kf.time_ms));
        }
        if let Some(existing) = self
            .keyframes
            .iter_mut()
            .find(|k| (k.time_ms - kf.time_ms).abs() <= epsilon_ms)
        {
            *existing = kf;
        } else {
            self.keyframes.push(kf);
            self.keyframes
                .sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
        }
        Ok(())
    }

    pub fn remove_keyframe_at(&mut self, index: usize) -> Result<Keyframe<T>, CoreError> {
        let len = self.keyframes.len();
        if index >= len {
            return Err(CoreError::IndexOutOfBounds { index, len });
        }
        Ok(self.keyframes.remove(index))
    }

    /// Shifts every keyframe time by `delta_ms` (e.g., `Shift+Drag` in desktop preview).
    pub fn shift_all_keyframes(&mut self, delta_ms: f64) -> Result<(), CoreError> {
        if !delta_ms.is_finite() {
            return Err(CoreError::InvalidTime(delta_ms));
        }
        for kf in &mut self.keyframes {
            kf.time_ms += delta_ms;
        }
        Ok(())
    }

    /// Copies the given easing curve to every keyframe interval.
    pub fn paste_easing_to_all(&mut self, easing: Easing) {
        for kf in &mut self.keyframes {
            kf.easing = easing.clone();
        }
    }

    /// Evaluates the animated value at `time_ms`.
    pub fn evaluate(&self, time_ms: f64) -> T
    where
        T: Lerp,
    {
        if self.keyframes.is_empty() {
            return self.value.clone();
        }
        let first = &self.keyframes[0];
        if time_ms <= first.time_ms || self.keyframes.len() == 1 {
            return first.value.clone();
        }
        let last = &self.keyframes[self.keyframes.len() - 1];
        if time_ms >= last.time_ms {
            return last.value.clone();
        }

        // Find enclosing pair `[a, b]`.
        for pair in self.keyframes.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            if time_ms >= a.time_ms && time_ms <= b.time_ms {
                let span = b.time_ms - a.time_ms;
                if span <= 1e-9 {
                    return b.value.clone();
                }
                let raw_t = ((time_ms - a.time_ms) / span) as f32;
                let eased_t = a.easing.evaluate(raw_t);
                return a.value.lerp(&b.value, eased_t);
            }
        }
        last.value.clone()
    }
}

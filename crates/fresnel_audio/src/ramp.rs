//! Values the mixer changes smoothly, frame by frame: a volume jumping from one buffer to the next clicks.

/// A value moving linearly to its target over a number of frames.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ramp {
    value: f32,
    target: f32,
    /// What the value moves by at each frame.
    step: f32,
    /// Frames left before the value reaches its target.
    remaining: u32,
}

impl Ramp {
    /// A value standing at `value`.
    pub(crate) const fn new(value: f32) -> Self {
        Self {
            value,
            target: value,
            step: 0.0,
            remaining: 0,
        }
    }

    /// Moves the value to `target` over `frames` frames; at once if `frames` is zero.
    pub(crate) fn set(&mut self, target: f32, frames: u32) {
        self.target = target;
        self.remaining = frames;
        if frames == 0 {
            self.value = target;
            self.step = 0.0;
        } else {
            self.step = (target - self.value) / frames as f32;
        }
    }

    /// The value for the next frame.
    pub(crate) fn next(&mut self) -> f32 {
        if self.remaining > 0 {
            self.remaining -= 1;
            // The last step lands exactly on the target, whatever the rounding of the steps before.
            self.value = if self.remaining == 0 {
                self.target
            } else {
                self.value + self.step
            };
        }
        self.value
    }

    /// Whether the value stands at its target.
    pub(crate) fn is_settled(&self) -> bool {
        self.remaining == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ramp_reaches_its_target_after_its_frames_and_stays() {
        let mut ramp = Ramp::new(0.0);
        ramp.set(1.0, 4);
        let values: Vec<f32> = (0..6).map(|_| ramp.next()).collect();
        assert_eq!(values, [0.25, 0.5, 0.75, 1.0, 1.0, 1.0]);
        assert!(ramp.is_settled());
    }

    #[test]
    fn a_ramp_of_no_frame_jumps() {
        let mut ramp = Ramp::new(0.5);
        ramp.set(0.0, 0);
        assert!(ramp.is_settled());
        assert_eq!(ramp.next(), 0.0);
    }
}

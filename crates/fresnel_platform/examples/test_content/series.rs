//! The steps of a measurement series, frame by frame: each step is ordered (the demo sets what it measures),
//! settles for a number of warm-up frames, then is measured for a number of frames or seconds. What the measuring
//! demos share; each keeps its own figures.

/// How long a step is measured.
#[allow(
    dead_code,
    reason = "each demo including this module is built on its own, and measures with one of the lengths"
)]
#[derive(Clone, Copy, Debug)]
pub enum Length {
    /// This many frames, however long they take.
    Frames(u32),
    /// This many seconds of frames, however many: the same stretch of a scene that moves with time.
    Secs(f32),
}

/// What is left of a step's measure.
#[derive(Clone, Copy, Debug)]
enum Left {
    Frames(u32),
    Secs(f32),
}

impl Left {
    /// Takes a frame of `frame_secs` off; returns whether nothing is left.
    fn take(&mut self, frame_secs: f32) -> bool {
        match self {
            Self::Frames(frames) => {
                *frames = frames.saturating_sub(1);
                *frames == 0
            }
            Self::Secs(secs) => {
                *secs -= frame_secs;
                *secs <= 0.0
            }
        }
    }
}

impl From<Length> for Left {
    fn from(length: Length) -> Self {
        match length {
            Length::Frames(frames) => Self::Frames(frames),
            Length::Secs(secs) => Self::Secs(secs),
        }
    }
}

/// Where the series stands.
#[derive(Clone, Copy, Debug, Default)]
enum Stage {
    #[default]
    Idle,
    /// Step `step` is to be ordered.
    Order { step: usize },
    /// Step `step` settles for `frames_left` more frames.
    WarmUp { step: usize, frames_left: u32 },
    /// Step `step` is measured for what is `left`.
    Measure { step: usize, left: Left },
}

/// What a frame is for, in the series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// No series under way.
    Idle,
    /// Set what step `step` measures.
    Order { step: usize },
    /// Nothing: the step settles.
    WarmUp,
    /// Measure the frame, of step `step`; `is_last` when the step ends with it (the series ends after the last
    /// step's).
    Measure { step: usize, is_last: bool },
}

/// A series of `steps` steps, each `warmup_frames` frames of warm-up then measured for its `length`.
#[derive(Clone, Copy, Debug)]
pub struct Steps {
    steps: usize,
    warmup_frames: u32,
    length: Length,
    stage: Stage,
}

impl Steps {
    pub const fn new(steps: usize, warmup_frames: u32, length: Length) -> Self {
        Self {
            steps,
            warmup_frames,
            length,
            stage: Stage::Idle,
        }
    }

    /// The step under way, if any.
    pub fn current(&self) -> Option<usize> {
        match self.stage {
            Stage::Idle => None,
            Stage::Order { step } | Stage::WarmUp { step, .. } | Stage::Measure { step, .. } => {
                Some(step)
            }
        }
    }

    /// Starts from the first step, unless a series is under way.
    pub fn start(&mut self) {
        if self.current().is_none() {
            self.stage = Stage::Order { step: 0 };
        }
    }

    /// Stops the series under way; returns whether one was.
    pub fn stop(&mut self) -> bool {
        let was_running = self.current().is_some();
        self.stage = Stage::Idle;
        was_running
    }

    /// Moves on by a frame that lasted `frame_secs`: what this frame is for.
    pub fn advance(&mut self, frame_secs: f32) -> Progress {
        match &mut self.stage {
            Stage::Idle => Progress::Idle,
            Stage::Order { step } => {
                let step = *step;
                self.stage = Stage::WarmUp {
                    step,
                    frames_left: self.warmup_frames,
                };
                Progress::Order { step }
            }
            Stage::WarmUp { step, frames_left } => {
                *frames_left = frames_left.saturating_sub(1);
                if *frames_left == 0 {
                    self.stage = Stage::Measure {
                        step: *step,
                        left: self.length.into(),
                    };
                }
                Progress::WarmUp
            }
            Stage::Measure { step, left } => {
                let step = *step;
                let is_last = left.take(frame_secs);
                if is_last {
                    self.stage = match step + 1 {
                        next if next < self.steps => Stage::Order { step: next },
                        _ => Stage::Idle,
                    };
                }
                Progress::Measure { step, is_last }
            }
        }
    }
}

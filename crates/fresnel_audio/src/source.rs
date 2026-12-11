//! Where a voice reads its frames from: a sound decoded ahead of time, or a stream.

use std::sync::Arc;

use crate::sound::{Frame, SoundData};
use crate::streaming::StreamReader;

/// The outcome of asking a source for its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Pull {
    /// The next frame.
    Frame(Frame),
    /// A stream whose decoder is behind: no frame yet, more later.
    Starved,
    /// The sound is over.
    Ended,
}

/// The frames a voice plays, one after the other.
pub(crate) enum Source {
    /// A sound decoded ahead of time.
    Decoded {
        data: Arc<SoundData>,
        /// The index of the next frame.
        next: usize,
        is_looping: bool,
    },
    /// A sound decoded while it plays.
    Streamed(StreamReader),
}

impl Source {
    /// The frames of `data`, from its first, played once or looping.
    pub(crate) fn decoded(data: Arc<SoundData>, is_looping: bool) -> Self {
        Self::Decoded {
            data,
            next: 0,
            is_looping,
        }
    }

    /// The next frame.
    pub(crate) fn pull(&mut self) -> Pull {
        match self {
            Self::Decoded {
                data,
                next,
                is_looping,
            } => {
                if *next == data.frame_count() {
                    // An empty sound ends even when it loops.
                    if !*is_looping || *next == 0 {
                        return Pull::Ended;
                    }
                    *next = 0;
                }
                let frame = data.frame(*next);
                *next += 1;
                Pull::Frame(frame)
            }
            Self::Streamed(reader) => reader.pull(),
        }
    }

    /// Whether `frames` frames can be read now, or the sound ends before: a sound decoded ahead always can.
    pub(crate) fn has_frames(&mut self, frames: usize) -> bool {
        match self {
            Self::Decoded { .. } => true,
            Self::Streamed(reader) => reader.has_frames(frames),
        }
    }

    /// Frames per second.
    pub(crate) fn sample_rate(&self) -> u32 {
        match self {
            Self::Decoded { data, .. } => data.sample_rate(),
            Self::Streamed(reader) => reader.sample_rate(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Channels;

    fn source(samples: &[f32], is_looping: bool) -> Source {
        let data =
            SoundData::new(samples.into(), Channels::Mono, 8_000).expect("the sound is valid");
        Source::decoded(Arc::new(data), is_looping)
    }

    #[test]
    fn a_sound_played_once_ends_after_its_last_frame() {
        let mut source = source(&[0.5], false);
        assert_eq!(source.pull(), Pull::Frame([0.5, 0.5]));
        assert_eq!(source.pull(), Pull::Ended);
    }

    #[test]
    fn a_looping_sound_starts_over_unless_it_is_empty() {
        let mut looping = source(&[0.5, 0.25], true);
        let frames: Vec<Pull> = (0..3).map(|_| looping.pull()).collect();
        assert_eq!(frames[2], Pull::Frame([0.5, 0.5]));
        assert_eq!(source(&[], true).pull(), Pull::Ended);
    }
}

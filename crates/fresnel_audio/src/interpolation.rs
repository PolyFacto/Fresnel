//! Reading a sound between its frames: at another sample rate than the output's, or at another pitch.

use crate::sound::Frame;

/// The sound at `t` (from 0 to 1) between `frames[1]` and `frames[2]`, `frames[0]` and `frames[3]` being their
/// neighbors: a cubic Hermite (Catmull-Rom) curve, which keeps the high frequencies that a straight line
/// between two frames dulls, for a few more operations.
pub(crate) fn hermite(frames: &[Frame; 4], t: f32) -> Frame {
    let [before, from, to, after] = frames;
    std::array::from_fn(|channel| {
        let (p0, p1, p2, p3) = (before[channel], from[channel], to[channel], after[channel]);
        let c1 = 0.5 * (p2 - p0);
        let c2 = p0 - 2.5 * p1 + 2.0 * p2 - 0.5 * p3;
        let c3 = 0.5 * (p3 - p0) + 1.5 * (p1 - p2);
        ((c3 * t + c2) * t + c1) * t + p1
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_passes_through_the_frames() {
        let frames = [[0.0, 1.0], [0.5, -0.5], [1.0, 0.25], [0.0, 0.0]];
        assert_eq!(hermite(&frames, 0.0), frames[1]);
        assert_eq!(hermite(&frames, 1.0), frames[2]);
    }

    #[test]
    fn a_straight_line_stays_straight() {
        let frames = [[0.0, 0.0], [1.0, -1.0], [2.0, -2.0], [3.0, -3.0]];
        assert_eq!(hermite(&frames, 0.5), [1.5, -1.5]);
    }
}

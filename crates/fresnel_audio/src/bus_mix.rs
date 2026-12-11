//! The buses on the audio thread: a buffer each, which its voices add into, then each flows into its parent at
//! its gain, and the root into the output.

use crate::bus_layout::{BusLayout, MAX_BUSES};
use crate::mixer::CHUNK_FRAMES;
use crate::ramp::Ramp;
use crate::sound::Frame;

/// A chunk of frames of one bus.
type Buffer = [Frame; CHUNK_FRAMES];

/// The buses' buffers and gains, allocated once.
pub(crate) struct BusMix {
    layout: BusLayout,
    /// By bus.
    gains: [Ramp; MAX_BUSES],
    /// By bus.
    buffers: Box<[Buffer]>,
    /// What the root bus sends to the output.
    output: Box<Buffer>,
}

impl BusMix {
    /// One bus, the root, at full gain.
    pub(crate) fn new() -> Self {
        Self {
            layout: BusLayout::default(),
            gains: [Ramp::new(1.0); MAX_BUSES],
            buffers: vec![[[0.0; 2]; CHUNK_FRAMES]; MAX_BUSES].into_boxed_slice(),
            output: Box::new([[0.0; 2]; CHUNK_FRAMES]),
        }
    }

    /// How many buses there are.
    pub(crate) fn count(&self) -> usize {
        self.layout.count()
    }

    /// Replaces the tree, each bus at its gain at once.
    pub(crate) fn set_layout(&mut self, layout: BusLayout, gains: &[f32; MAX_BUSES]) {
        self.layout = layout;
        for (ramp, &gain) in self.gains.iter_mut().zip(gains) {
            ramp.set(gain, 0);
        }
    }

    /// Moves the gain of `bus` to `gain` over `frames` frames.
    pub(crate) fn set_gain(&mut self, bus: usize, gain: f32, frames: u32) {
        if bus < self.count() {
            self.gains[bus].set(gain, frames);
        }
    }

    /// Silences the first `frames` frames of every bus, for a new chunk.
    pub(crate) fn clear(&mut self, frames: usize) {
        let count = self.count();
        for buffer in &mut self.buffers[..count] {
            buffer[..frames].fill([0.0; 2]);
        }
    }

    /// The buffer that voices of `bus` add into: the root's for a bus the tree no longer has.
    pub(crate) fn input(&mut self, bus: usize) -> &mut Buffer {
        let bus = if bus < self.count() {
            bus
        } else {
            self.layout.root()
        };
        &mut self.buffers[bus]
    }

    /// Flows each bus into its parent at its gain, children first, then the root into the output, clipped to the
    /// range the speakers play: the mix of the chunk's first `frames` frames.
    pub(crate) fn mix(&mut self, frames: usize) -> &[Frame] {
        let root = self.layout.root();
        for bus in self.layout.order() {
            let gain = &mut self.gains[bus];
            if bus == root {
                for (out, frame) in self.output[..frames].iter_mut().zip(&self.buffers[bus]) {
                    let gain = gain.next();
                    *out = frame.map(|sample| (sample * gain).clamp(-1.0, 1.0));
                }
            } else {
                let parent = self.layout.parent(bus);
                for index in 0..frames {
                    let gain = gain.next();
                    let [left, right] = self.buffers[bus][index];
                    let into = &mut self.buffers[parent][index];
                    into[0] += left * gain;
                    into[1] += right * gain;
                }
            }
        }
        &self.output[..frames]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn children_flow_into_their_parent_at_their_gain() {
        let mut buses = BusMix::new();
        let mut gains = [1.0; MAX_BUSES];
        gains[1] = 0.5;
        gains[2] = 0.25;
        // 0 is the root; 1 flows into it; 2 into 1.
        buses.set_layout(BusLayout::from_parents(&[0, 0, 1]), &gains);
        buses.clear(1);
        buses.input(2)[0] = [1.0, 1.0];
        buses.input(1)[0] = [0.5, 0.0];
        let mixed = buses.mix(1);
        assert_eq!(mixed, [[0.375, 0.125]]);
    }

    #[test]
    fn the_output_is_clipped() {
        let mut buses = BusMix::new();
        buses.clear(1);
        buses.input(0)[0] = [3.0, -3.0];
        assert_eq!(buses.mix(1), [[1.0, -1.0]]);
    }
}

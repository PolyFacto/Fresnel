//! What the game asks of the audio thread, sent through a lock-free queue.

use crate::bus_layout::{BusLayout, MAX_BUSES};
use crate::playback::VoiceStart;
use crate::source::Source;
use crate::voices::Voice;

/// One request of the game to the mixer. Every value it holds that owns memory is also kept by the game until
/// the audio thread is done with it, so dropping a command there never frees memory.
pub(crate) enum Command {
    /// Plays `source` in the voice's slot.
    Play {
        voice: Voice,
        source: Source,
        start: VoiceStart,
    },
    /// Moves a voice's volume over a time.
    SetVolume {
        voice: Voice,
        volume: f32,
        secs: f32,
    },
    /// Moves a voice's pitch over a time.
    SetPitch { voice: Voice, pitch: f32, secs: f32 },
    /// Moves a voice between the ears over a time: from -1 (left) to 1 (right).
    SetPan { voice: Voice, pan: f32, secs: f32 },
    /// Fades a voice out over a time, then ends it.
    Stop { voice: Voice, fade_out_secs: f32 },
    /// Moves a bus's gain: its volume, the player's, and its mute together.
    SetBusGain { bus: usize, gain: f32 },
    /// Replaces the tree of the buses, the settings having changed.
    SetLayout(LayoutChange),
}

/// A new tree of buses, copied whole into its command.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LayoutChange {
    pub(crate) layout: BusLayout,
    /// Each new bus's gain, by bus.
    pub(crate) gains: [f32; MAX_BUSES],
    /// Each old bus's new index, by old bus: where the voices playing on it go.
    pub(crate) moves: [u8; MAX_BUSES],
}

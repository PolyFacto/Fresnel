//! The mixer, on the audio thread: applies the game's commands, plays every voice into its bus, and mixes the
//! buses into the output, one chunk of frames at a time. It never allocates, never frees and never locks
//! (ADR 0062).

use std::sync::Arc;

use crate::bus_mix::BusMix;
use crate::command::{Command, LayoutChange};
use crate::playback::Playback;
use crate::queue::Consumer;
use crate::shared::Shared;
use crate::sound::Frame;
use crate::voices::Voice;

/// Frames mixed at once: the output's buffers are mixed in chunks of at most this many frames, so that the
/// mixer's buffers are allocated once, whatever the device asks for.
pub(crate) const CHUNK_FRAMES: usize = 256;
/// The shortest time a volume, a pitch or a bus's gain moves over, in seconds: a jump would click.
pub(crate) const SMOOTHING_SECS: f32 = 0.005;

/// `secs` seconds as frames at `rate` frames per second, rounded.
pub(crate) fn seconds_to_frames(secs: f32, rate: u32) -> u32 {
    (secs * rate as f32).round() as u32
}

/// The mixer of the audio thread.
pub(crate) struct Mixer {
    commands: Consumer<Command>,
    /// By voice slot.
    slots: Box<[Option<SlotVoice>]>,
    buses: BusMix,
    /// The output's frames per second.
    output_rate: u32,
    shared: Arc<Shared>,
}

/// The voice playing in a slot.
struct SlotVoice {
    generation: u32,
    playback: Playback,
}

impl Mixer {
    /// A mixer of `slots` voice slots taking the game's `commands`, mixing at `output_rate` frames per second.
    pub(crate) fn new(
        commands: Consumer<Command>,
        slots: usize,
        output_rate: u32,
        shared: Arc<Shared>,
    ) -> Self {
        Self {
            commands,
            slots: (0..slots).map(|_| None).collect(),
            buses: BusMix::new(),
            output_rate,
            shared,
        }
    }

    /// The output now plays `output_rate` frames per second: a new device.
    pub(crate) fn set_output_rate(&mut self, output_rate: u32) {
        self.output_rate = output_rate;
        for voice in self.slots.iter_mut().flatten() {
            voice.playback.set_output_rate(output_rate);
        }
        self.shared.set_output_rate(output_rate);
    }

    /// The output's frames per second.
    pub(crate) fn output_rate(&self) -> u32 {
        self.output_rate
    }

    /// Mixes the next `frames` frames, at most [`CHUNK_FRAMES`], after applying the commands sent since the
    /// previous chunk.
    pub(crate) fn render(&mut self, frames: usize) -> &[Frame] {
        debug_assert!(frames <= CHUNK_FRAMES);
        while let Some(command) = self.commands.pop() {
            self.apply(command);
        }
        self.buses.clear(frames);
        let mut playing = 0;
        let mut starved_frames = 0;
        for (slot, voice) in self.slots.iter_mut().enumerate() {
            let Some(active) = voice else {
                continue;
            };
            let input = self.buses.input(active.playback.bus());
            let rendered = active.playback.render(&mut input[..frames]);
            starved_frames += rendered.starved_frames;
            if rendered.is_playing {
                playing += 1;
            } else {
                let generation = active.generation;
                // Dropping the voice frees nothing: the game keeps what it reads until it sees it finished.
                *voice = None;
                self.shared.finish(slot, generation);
            }
        }
        self.shared.record_chunk(frames, playing, starved_frames);
        self.buses.mix(frames)
    }

    fn apply(&mut self, command: Command) {
        let rate = self.output_rate;
        let smoothed = |secs: f32| seconds_to_frames(secs.max(SMOOTHING_SECS), rate);
        match command {
            Command::Play {
                voice,
                source,
                start,
            } => {
                self.slots[voice.slot()] = Some(SlotVoice {
                    generation: voice.generation(),
                    playback: Playback::new(source, &start, rate),
                });
            }
            Command::SetVolume {
                voice,
                volume,
                secs,
            } => {
                if let Some(playback) = self.playback(voice) {
                    playback.set_volume(volume, smoothed(secs));
                }
            }
            Command::SetPitch { voice, pitch, secs } => {
                if let Some(playback) = self.playback(voice) {
                    playback.set_pitch(pitch, smoothed(secs));
                }
            }
            Command::SetPan { voice, pan, secs } => {
                if let Some(playback) = self.playback(voice) {
                    playback.set_pan(pan, smoothed(secs));
                }
            }
            Command::Stop {
                voice,
                fade_out_secs,
            } => {
                if let Some(playback) = self.playback(voice) {
                    playback.stop(smoothed(fade_out_secs));
                }
            }
            Command::SetBusGain { bus, gain } => {
                self.buses.set_gain(bus, gain, smoothed(0.0));
            }
            Command::SetLayout(change) => self.set_layout(&change),
        }
    }

    /// The playback of `voice`, unless it ended (its slot may play another voice since).
    fn playback(&mut self, voice: Voice) -> Option<&mut Playback> {
        self.slots[voice.slot()]
            .as_mut()
            .filter(|active| active.generation == voice.generation())
            .map(|active| &mut active.playback)
    }

    fn set_layout(&mut self, change: &LayoutChange) {
        self.buses.set_layout(change.layout, &change.gains);
        for active in self.slots.iter_mut().flatten() {
            let bus = active.playback.bus();
            active.playback.set_bus(usize::from(change.moves[bus]));
        }
    }
}

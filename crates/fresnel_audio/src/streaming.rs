//! Streamed sounds on their way to their voice: decoded on the device thread, a little ahead, into a queue that
//! the voice reads on the audio thread (ADR 0062).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use crate::queue::{Consumer, KeptQueue, Producer, queue};
use crate::sound::{Channels, Frame, SoundProblem};
use crate::source::Pull;
use crate::streamed_sound::StreamedSound;
use crate::vorbis::StreamDecoder;

/// Frames decoded ahead of a streamed voice: about 0.7 s at 48 kHz, far more than the device thread's wait
/// between two refills, even at the highest pitch.
const STREAM_BUFFER_FRAMES: usize = 32_768;

/// What the two sides of a stream tell each other.
#[derive(Debug, Default)]
struct StreamFlags {
    /// The decoder pushed its last frame: the stream ends once they are read.
    is_finished: AtomicBool,
    /// The voice is gone: the decoder stops.
    is_abandoned: AtomicBool,
}

/// The voice's side of a stream, on the audio thread.
pub(crate) struct StreamReader {
    frames: Consumer<Frame>,
    flags: Arc<StreamFlags>,
    /// Frames per second.
    sample_rate: u32,
}

impl StreamReader {
    /// The next frame, if the decoder is ahead.
    pub(crate) fn pull(&mut self) -> Pull {
        if let Some(frame) = self.frames.pop() {
            return Pull::Frame(frame);
        }
        if self.flags.is_finished.load(Ordering::Acquire) {
            // Frames pushed before the flag was raised are visible now: read them before ending.
            return self.frames.pop().map_or(Pull::Ended, Pull::Frame);
        }
        Pull::Starved
    }

    /// Whether `frames` frames can be read now, or the stream is finished: a voice starts once it is, so that it
    /// does not start starved.
    pub(crate) fn has_frames(&mut self, frames: usize) -> bool {
        self.frames.len() >= frames || self.flags.is_finished.load(Ordering::Acquire)
    }

    /// Frames per second.
    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

impl Drop for StreamReader {
    fn drop(&mut self) {
        self.flags.is_abandoned.store(true, Ordering::Release);
    }
}

/// The decoder's side of a stream, on the device thread.
pub(crate) struct StreamWriter {
    frames: Producer<Frame>,
    flags: Arc<StreamFlags>,
    decoder: StreamDecoder,
    /// The sound, to decode again from its start when it loops.
    sound: StreamedSound,
    is_looping: bool,
    channels: Channels,
    /// The samples of the latest packet, interleaved.
    packet: Vec<f32>,
    /// The first sample of `packet` not pushed yet.
    packet_position: usize,
    /// Frames pushed since the sound last started: a looping sound that has none stops instead of looping
    /// forever on nothing.
    frames_since_start: usize,
}

/// What a writer does after a refill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refill {
    /// The queue is full: refill it later.
    Continue,
    /// The stream is over, or its voice is gone.
    Done,
}

impl StreamWriter {
    /// Decodes into the queue until it is full, or the stream is over.
    fn refill(&mut self) -> Refill {
        if self.flags.is_abandoned.load(Ordering::Acquire) {
            return Refill::Done;
        }
        let frame_len = self.channels.count();
        loop {
            while self.packet_position < self.packet.len() {
                if self.frames.free_len() == 0 {
                    return Refill::Continue;
                }
                let samples = &self.packet[self.packet_position..self.packet_position + frame_len];
                // There is room: `free_len` said so, and only this writer pushes.
                let _ = self.frames.push(self.channels.frame(samples));
                self.packet_position += frame_len;
                self.frames_since_start += 1;
            }
            match self.next_packet() {
                Ok(true) => {}
                Ok(false) => return self.finish(),
                Err(problem) => {
                    fresnel_core::error!("a streamed sound stops: {problem}");
                    return self.finish();
                }
            }
        }
    }

    /// Decodes the next packet into `packet`, starting over at the end of a looping sound; `false` at the end
    /// of the stream.
    fn next_packet(&mut self) -> Result<bool, SoundProblem> {
        loop {
            if let Some(packet) = self.decoder.next_packet()? {
                self.packet = packet;
                self.packet_position = 0;
                return Ok(true);
            }
            if !self.is_looping || self.frames_since_start == 0 {
                return Ok(false);
            }
            self.decoder = self.sound.decoder()?;
            self.frames_since_start = 0;
        }
    }

    fn finish(&mut self) -> Refill {
        self.flags.is_finished.store(true, Ordering::Release);
        Refill::Done
    }
}

/// Keeps a stream's shared memory alive while its reader or writer may still use it, so that neither frees it
/// when dropped: the reader is dropped on the audio thread, which must never free memory.
pub(crate) struct KeptStream {
    frames: KeptQueue<Frame>,
    flags: Arc<StreamFlags>,
}

impl KeptStream {
    /// Whether the reader or the writer is still alive.
    pub(crate) fn is_in_use(&self) -> bool {
        self.frames.is_in_use() || Arc::strong_count(&self.flags) > 1
    }
}

/// A new stream of `sound` from its start: its reader, for a voice; its writer, for the device thread; and what
/// keeps its memory for the game.
pub(crate) fn open_stream(
    sound: &StreamedSound,
    is_looping: bool,
) -> Result<(StreamReader, StreamWriter, KeptStream), SoundProblem> {
    let decoder = sound.decoder()?;
    let (producer, consumer) = queue(STREAM_BUFFER_FRAMES);
    let flags = Arc::new(StreamFlags::default());
    let kept = KeptStream {
        frames: consumer.keep_alive(),
        flags: Arc::clone(&flags),
    };
    let reader = StreamReader {
        frames: consumer,
        flags: Arc::clone(&flags),
        sample_rate: sound.sample_rate(),
    };
    let writer = StreamWriter {
        frames: producer,
        flags,
        channels: decoder.channels(),
        decoder,
        sound: sound.clone(),
        is_looping,
        packet: Vec::new(),
        packet_position: 0,
        frames_since_start: 0,
    };
    Ok((reader, writer, kept))
}

/// The writers of the streams playing, refilled by the device thread.
pub(crate) struct Streamer {
    /// New streams, from the game.
    incoming: Receiver<StreamWriter>,
    playing: Vec<StreamWriter>,
}

impl Streamer {
    pub(crate) fn new(incoming: Receiver<StreamWriter>) -> Self {
        Self {
            incoming,
            playing: Vec::new(),
        }
    }

    /// Takes the new streams, then decodes ahead in each until its queue is full; drops those that are over.
    pub(crate) fn refill(&mut self) {
        fresnel_core::profile_scope!("audio.stream");
        self.playing.extend(self.incoming.try_iter());
        self.playing
            .retain_mut(|writer| writer.refill() == Refill::Continue);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::tones;

    /// Every frame of a reader, until it ends, refilling from the writer whenever it starves.
    fn read_all(reader: &mut StreamReader, writer: &mut StreamWriter) -> Vec<Frame> {
        let mut frames = Vec::new();
        loop {
            match reader.pull() {
                Pull::Frame(frame) => frames.push(frame),
                Pull::Starved => {
                    writer.refill();
                }
                Pull::Ended => return frames,
            }
        }
    }

    #[test]
    fn a_stream_reads_the_same_frames_as_the_decoded_sound() {
        let (mut reader, mut writer, _kept) =
            open_stream(&tones().streamed, false).expect("the test file is valid");
        let frames = read_all(&mut reader, &mut writer);
        let decoded = tones().decoded;
        let data = decoded.data();
        assert_eq!(frames.len(), data.frame_count());
        assert!(
            frames
                .iter()
                .enumerate()
                .all(|(index, &frame)| frame == data.frame(index))
        );
    }

    #[test]
    fn a_looping_stream_starts_over() {
        let (mut reader, mut writer, _kept) =
            open_stream(&tones().streamed, true).expect("the test file is valid");
        let length = tones().decoded.data().frame_count();
        let mut read = 0;
        while read <= length + 1 {
            match reader.pull() {
                Pull::Frame(_) => read += 1,
                Pull::Starved => assert_eq!(writer.refill(), Refill::Continue),
                Pull::Ended => panic!("a looping stream never ends"),
            }
        }
    }

    #[test]
    fn a_dropped_reader_stops_its_writer_and_frees_the_stream() {
        let (reader, mut writer, kept) =
            open_stream(&tones().streamed, true).expect("the test file is valid");
        drop(reader);
        assert_eq!(writer.refill(), Refill::Done);
        assert!(kept.is_in_use());
        drop(writer);
        assert!(!kept.is_in_use());
    }
}

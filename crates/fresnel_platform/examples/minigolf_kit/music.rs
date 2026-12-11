//! The hole's music, made by code: a calm loop of soft chords, a slow bell melody over them. It loops without a
//! seam: every note is a function of the time since it started, taken around the loop, so the loop's end runs on
//! into its start.

use fresnel_audio::SoundData;

use crate::sounds::{decay, peaking};
use crate::synth::{samples, sine};

/// How long each chord lasts, in seconds, and how long it fades into the next.
const CHORD_SECS: f32 = 8.0;
const CHORD_FADE_SECS: f32 = 3.0;
/// The chords, as MIDI notes (60 is the middle C): F major 7, A minor 7, D minor 7, C major 7.
const CHORDS: [[u8; 4]; 4] = [
    [41, 48, 52, 57],
    [45, 52, 55, 60],
    [50, 53, 57, 60],
    [48, 55, 59, 64],
];
/// How much a pad note's second voice is out of tune, as a ratio of frequencies: a slow beating, warmer than one
/// pure tone.
const DETUNE: f32 = 1.003;
/// The melody's bells, as MIDI notes, one every [`BELL_EVERY_SECS`], over the whole loop.
const MELODY: [u8; 16] = [
    69, 72, 76, 74, 69, 72, 67, 69, 74, 77, 76, 72, 72, 67, 71, 72,
];
const BELL_EVERY_SECS: f32 = 2.0;
/// How long a bell rings, in seconds, and how fast it dies away.
const BELL_SECS: f32 = 3.0;
const BELL_DECAY_SECS: f32 = 0.5;
/// How loud the bells are against the chords.
const BELL_LEVEL: f32 = 0.35;
/// How loud a bell's octave is against its tone.
const BELL_OCTAVE_LEVEL: f32 = 0.25;
/// MIDI's reference: note 69 is the A at 440 Hz.
const A4_NOTE: f32 = 69.0;
const A4_HZ: f32 = 440.0;
const SEMITONES_PER_OCTAVE: f32 = 12.0;

/// The music's loop, as long as its chords.
pub fn music() -> SoundData {
    let loop_secs = CHORD_SECS * CHORDS.len() as f32;
    // The time since `start`, around the loop: what a note started at `start` plays at `t`.
    let since = |t: f32, start: f32| (t - start).rem_euclid(loop_secs);
    peaking(samples(loop_secs, |t| {
        let chords: f32 = CHORDS
            .iter()
            .enumerate()
            .map(|(index, notes)| {
                // Each chord starts fading in before its turn, and fades out into the next.
                let local = since(t, index as f32 * CHORD_SECS - CHORD_FADE_SECS / 2.0);
                let envelope = chord_envelope(local);
                if envelope == 0.0 {
                    return 0.0;
                }
                envelope
                    * notes
                        .iter()
                        .map(|&note| pad(note_hz(note), local))
                        .sum::<f32>()
            })
            .sum();
        let bells: f32 = MELODY
            .iter()
            .enumerate()
            .map(|(index, &note)| {
                let local = since(t, index as f32 * BELL_EVERY_SECS);
                if local >= BELL_SECS {
                    return 0.0;
                }
                bell(note_hz(note), local)
            })
            .sum();
        chords + BELL_LEVEL * bells
    }))
}

/// How loud a chord is `local` seconds after it starts fading in: rising then falling over [`CHORD_FADE_SECS`]
/// along a half cosine, silent past its end.
fn chord_envelope(local: f32) -> f32 {
    let length = CHORD_SECS + CHORD_FADE_SECS;
    let edge = local.min(length - local);
    if edge <= 0.0 {
        0.0
    } else if edge >= CHORD_FADE_SECS {
        1.0
    } else {
        0.5 - 0.5 * (std::f32::consts::PI * edge / CHORD_FADE_SECS).cos()
    }
}

/// A soft pad note of `hz` at `t`: two slightly detuned sines.
fn pad(hz: f32, t: f32) -> f32 {
    sine(hz, t) + sine(hz * DETUNE, t)
}

/// A bell note of `hz`, `t` seconds after it was struck: its tone and a fainter octave, dying away.
fn bell(hz: f32, t: f32) -> f32 {
    decay(t, BELL_DECAY_SECS) * (sine(hz, t) + BELL_OCTAVE_LEVEL * sine(2.0 * hz, t))
}

/// The frequency of MIDI note `note`, in hertz.
fn note_hz(note: u8) -> f32 {
    A4_HZ * 2.0_f32.powf((f32::from(note) - A4_NOTE) / SEMITONES_PER_OCTAVE)
}

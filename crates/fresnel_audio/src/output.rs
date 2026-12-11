//! The output device, through `cpal`: opened on the system's default device, opened again when it is lost or
//! the default changes, and replaced by a silent output while there is none (ADR 0062).

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceId, ErrorKind, FromSample, Sample, SampleFormat, SizedSample, StreamConfig};

use crate::mixer::{CHUNK_FRAMES, Mixer};
use crate::shared::Shared;
use crate::sound::Frame;

/// Interval between two checks of the system's default device, and between two attempts to open one when there
/// is none.
const DEVICE_CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// The most the silent output mixes at once: after a longer pause of its thread, the time missed is skipped.
const MAX_SILENT_CATCH_UP: Duration = Duration::from_millis(100);

/// The output of the mix: a device, or silence.
pub(crate) struct Output {
    host: cpal::Host,
    /// Locked by the device's callback, and by this thread only while no device plays: never contended.
    mixer: Arc<Mutex<Mixer>>,
    shared: Arc<Shared>,
    connection: Option<Connection>,
    /// When to check the default device next, or try to open one.
    next_check: Instant,
    /// Up to when the silent output mixed, while no device plays.
    silent_until: Instant,
    /// Whether the lack of a device was reported since the last one played.
    has_reported_no_device: bool,
}

/// A device playing the mix.
struct Connection {
    /// Plays while it lives.
    _stream: cpal::Stream,
    device_id: Option<DeviceId>,
    /// Raised by the device's error callback when the stream no longer plays.
    is_broken: Arc<AtomicBool>,
}

impl Output {
    /// The output of `mixer`, no device open yet.
    pub(crate) fn new(mixer: Arc<Mutex<Mixer>>, shared: Arc<Shared>, now: Instant) -> Self {
        Self {
            host: cpal::default_host(),
            mixer,
            shared,
            connection: None,
            next_check: now,
            silent_until: now,
            has_reported_no_device: false,
        }
    }

    /// Opens a device if there is none, or again if it was lost or the default changed; mixes silently up to
    /// `now` while there is none.
    pub(crate) fn maintain(&mut self, now: Instant) {
        if let Some(connection) = &self.connection {
            if connection.is_broken.load(Ordering::Acquire) {
                fresnel_core::info!("the audio device stopped playing: looking for another");
                self.disconnect(now);
            } else if now >= self.next_check {
                self.next_check = now + DEVICE_CHECK_INTERVAL;
                if self.default_device_id() != connection.device_id {
                    fresnel_core::info!("the default audio device changed");
                    self.disconnect(now);
                }
            }
        }
        if self.connection.is_none() && now >= self.next_check {
            self.next_check = now + DEVICE_CHECK_INTERVAL;
            match self.connect() {
                Ok(connection) => {
                    self.connection = Some(connection);
                    self.has_reported_no_device = false;
                }
                Err(problem) => {
                    if !self.has_reported_no_device {
                        fresnel_core::warn!(
                            "no audio output ({problem}): the game plays silently, and looks for a device every \
                             second"
                        );
                        self.has_reported_no_device = true;
                    }
                }
            }
        }
        if self.connection.is_none() {
            self.mix_silently(now);
        }
    }

    /// Closes the device, and looks for another at once.
    fn disconnect(&mut self, now: Instant) {
        self.connection = None;
        self.next_check = now;
        self.silent_until = now;
    }

    fn default_device_id(&self) -> Option<DeviceId> {
        self.host.default_output_device()?.id().ok()
    }

    /// Opens the default device at its own format, and starts it playing the mix.
    fn connect(&mut self) -> Result<Connection, OutputProblem> {
        let device = self
            .host
            .default_output_device()
            .ok_or(OutputProblem::NoDevice)?;
        let supported = device.default_output_config()?;
        let config = supported.config();
        self.lock_mixer().set_output_rate(config.sample_rate);
        let is_broken = Arc::new(AtomicBool::new(false));
        let stream = match supported.sample_format() {
            SampleFormat::F32 => self.build::<f32>(&device, &config, &is_broken),
            SampleFormat::F64 => self.build::<f64>(&device, &config, &is_broken),
            SampleFormat::I16 => self.build::<i16>(&device, &config, &is_broken),
            SampleFormat::I32 => self.build::<i32>(&device, &config, &is_broken),
            SampleFormat::U16 => self.build::<u16>(&device, &config, &is_broken),
            SampleFormat::U8 => self.build::<u8>(&device, &config, &is_broken),
            format => Err(OutputProblem::UnsupportedFormat(format)),
        }?;
        stream.play()?;
        let name = device.description().map_or_else(
            |_| "unnamed device".to_owned(),
            |description| description.name().to_owned(),
        );
        fresnel_core::info!(
            "audio output: {name}, {} Hz, {} channels, {:?} samples",
            config.sample_rate,
            config.channels,
            supported.sample_format()
        );
        Ok(Connection {
            _stream: stream,
            device_id: device.id().ok(),
            is_broken,
        })
    }

    /// A stream of `device` writing the mix as samples of type `T`.
    fn build<T: SizedSample + FromSample<f32>>(
        &self,
        device: &cpal::Device,
        config: &StreamConfig,
        is_broken: &Arc<AtomicBool>,
    ) -> Result<cpal::Stream, OutputProblem> {
        let writer = OutputWriter {
            mixer: Arc::clone(&self.mixer),
            shared: Arc::clone(&self.shared),
            channels: usize::from(config.channels),
            sample_rate: config.sample_rate,
        };
        let shared = Arc::clone(&self.shared);
        let is_broken = Arc::clone(is_broken);
        let stream = device.build_output_stream::<T, _, _>(
            *config,
            move |out: &mut [T], _: &cpal::OutputCallbackInfo| writer.write(out),
            move |error: cpal::Error| match error.kind() {
                ErrorKind::Xrun => shared.record_late_buffer(),
                // The stream plays on: rerouted by the system, or at a lower priority.
                ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied => {}
                _ => is_broken.store(true, Ordering::Release),
            },
            None,
        )?;
        Ok(stream)
    }

    /// Mixes the time passed since the silent output last did, into nothing: sounds play and end on time
    /// without a device.
    fn mix_silently(&mut self, now: Instant) {
        let behind = now.saturating_duration_since(self.silent_until);
        if behind > MAX_SILENT_CATCH_UP {
            self.silent_until = now - MAX_SILENT_CATCH_UP;
        }
        let mut mixer = self.lock_mixer();
        let rate = mixer.output_rate();
        let frames = (now
            .saturating_duration_since(self.silent_until)
            .as_secs_f64()
            * f64::from(rate)) as usize;
        let mut left = frames;
        while left > 0 {
            let chunk = left.min(CHUNK_FRAMES);
            mixer.render(chunk);
            left -= chunk;
        }
        drop(mixer);
        self.silent_until += Duration::from_secs_f64(frames as f64 / f64::from(rate));
    }

    fn lock_mixer(&self) -> std::sync::MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the device's callback needs to write the mix.
struct OutputWriter {
    mixer: Arc<Mutex<Mixer>>,
    shared: Arc<Shared>,
    /// The device's channels.
    channels: usize,
    /// The device's frames per second.
    sample_rate: u32,
}

impl OutputWriter {
    /// Fills `out`, a buffer of the device, with the next frames of the mix; silence if the mixer is busy (the
    /// stream of a lost device still finishing its last buffer).
    fn write<T: Sample + FromSample<f32>>(&self, out: &mut [T]) {
        let started = Instant::now();
        let Ok(mut mixer) = self.mixer.try_lock() else {
            out.fill(T::EQUILIBRIUM);
            return;
        };
        for chunk in out.chunks_mut(CHUNK_FRAMES * self.channels) {
            let frames = chunk.len() / self.channels;
            let mixed = mixer.render(frames);
            for (samples, &frame) in chunk.chunks_exact_mut(self.channels).zip(mixed) {
                write_frame(samples, frame);
            }
        }
        drop(mixer);
        let spent = started.elapsed();
        let plays_secs = (out.len() / self.channels) as f64 / f64::from(self.sample_rate);
        self.shared
            .record_buffer(spent.as_nanos() as u64, spent.as_secs_f64() > plays_secs);
    }
}

/// Writes `frame` into the samples of one frame of the device: both ears averaged for one channel, left and
/// right into the first two of more, silence in the others.
fn write_frame<T: Sample + FromSample<f32>>(samples: &mut [T], frame: Frame) {
    let [left, right] = frame;
    match samples {
        [mono] => *mono = T::from_sample(0.5 * (left + right)),
        [first, second, others @ ..] => {
            *first = T::from_sample(left);
            *second = T::from_sample(right);
            others.fill(T::EQUILIBRIUM);
        }
        [] => {}
    }
}

/// Why no device plays the mix.
#[derive(Debug)]
enum OutputProblem {
    /// The system has no output device.
    NoDevice,
    /// The device's default sample format is not one the engine writes.
    UnsupportedFormat(SampleFormat),
    /// The device refused.
    Device(cpal::Error),
}

impl From<cpal::Error> for OutputProblem {
    fn from(error: cpal::Error) -> Self {
        Self::Device(error)
    }
}

impl fmt::Display for OutputProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDevice => write!(f, "the system has no output device"),
            Self::UnsupportedFormat(format) => {
                write!(f, "the device's samples, {format:?}, are not supported")
            }
            Self::Device(error) => write!(f, "{error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_channel_averages_both_ears_and_more_channels_get_silence() {
        let mut mono = [0.0_f32];
        write_frame(&mut mono, [1.0, 0.0]);
        assert_eq!(mono, [0.5]);
        let mut surround = [1.0_f32; 4];
        write_frame(&mut surround, [0.25, -0.25]);
        assert_eq!(surround, [0.25, -0.25, 0.0, 0.0]);
    }

    #[test]
    fn integer_devices_get_integer_samples() {
        let mut samples = [0_i16; 2];
        write_frame(&mut samples, [1.0, -1.0]);
        assert_eq!(samples, [i16::MAX, i16::MIN]);
    }
}

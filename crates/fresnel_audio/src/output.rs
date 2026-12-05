//! Where the mix goes: the audio device, or nowhere, at the pace of the game.

use std::time::Duration;

use kira::backend::mock::{MockBackend, MockBackendSettings};
use kira::listener::ListenerHandle;
use kira::track::{TrackBuilder, TrackHandle};
use kira::{AudioManager, AudioManagerSettings, Decibels, DefaultBackend, Tween};

/// The sample rate of the silent output. It only advances the sounds, so it is kept low: a frame
/// of the game mixes few samples.
const SILENT_SAMPLE_RATE_HZ: u32 = 1_000;

/// The frames of a buffer of the silent output: 16 ms, about a frame of the game, the step at
/// which its sounds advance.
const SILENT_BUFFER_FRAMES: usize = 16;

/// The mixer of kira, and the output it mixes for.
#[expect(
    clippy::large_enum_variant,
    reason = "an audio holds a single output, which is never moved once made"
)]
pub(crate) enum Output {
    /// The default audio device of the system.
    Device(AudioManager<DefaultBackend>),
    /// No device: the mix is computed at the pace of the game, then dropped.
    Silent {
        manager: AudioManager<MockBackend>,
        /// The time given to [`Output::advance`] not mixed yet, shorter than a buffer.
        pending: Duration,
        /// How long a buffer of the mixer lasts.
        buffer: Duration,
    },
}

impl Output {
    /// The output of the default audio device, or the silent one if it cannot be opened.
    pub(crate) fn device() -> Self {
        match AudioManager::<DefaultBackend>::new(AudioManagerSettings::default()) {
            Ok(manager) => Self::Device(manager),
            Err(error) => {
                fresnel_log::warn!(
                    "the audio device cannot be opened, the game is silent: {error}"
                );
                Self::silent()
            }
        }
    }

    /// The silent output.
    pub(crate) fn silent() -> Self {
        let settings = AudioManagerSettings::<MockBackend> {
            backend_settings: MockBackendSettings {
                sample_rate: SILENT_SAMPLE_RATE_HZ,
            },
            internal_buffer_size: SILENT_BUFFER_FRAMES,
            ..AudioManagerSettings::default()
        };
        let buffer_frames = u32::try_from(settings.internal_buffer_size)
            .expect("the buffer of the mixer holds less than `u32::MAX` frames");
        let buffer = Duration::from_secs(1) * buffer_frames / SILENT_SAMPLE_RATE_HZ;
        // The mock backend never fails.
        let manager = AudioManager::new(settings).expect("the silent output always opens");
        Self::Silent {
            manager,
            pending: Duration::ZERO,
            buffer,
        }
    }

    /// Whether the mix is dropped instead of played on a device.
    pub(crate) fn is_silent(&self) -> bool {
        matches!(self, Self::Silent { .. })
    }

    /// Adds a track to the main track of the mixer.
    ///
    /// # Panics
    ///
    /// Panics if the mixer holds as many tracks as it can.
    pub(crate) fn add_track(&mut self) -> TrackHandle {
        let track = match self {
            Self::Device(manager) => manager.add_sub_track(TrackBuilder::new()),
            Self::Silent { manager, .. } => manager.add_sub_track(TrackBuilder::new()),
        };
        track.expect("the mixer holds fewer groups than its capacity of tracks")
    }

    /// Adds the listener, at the origin of the world.
    pub(crate) fn add_listener(
        &mut self,
        position: mint::Vector3<f32>,
        orientation: mint::Quaternion<f32>,
    ) -> ListenerHandle {
        let listener = match self {
            Self::Device(manager) => manager.add_listener(position, orientation),
            Self::Silent { manager, .. } => manager.add_listener(position, orientation),
        };
        // The capacity of listeners is far above the one listener of the audio.
        listener.expect("the mixer holds a listener")
    }

    /// Sets the volume of the main track, in decibels.
    pub(crate) fn set_main_volume(&mut self, decibels: Decibels) {
        match self {
            Self::Device(manager) => manager.main_track().set_volume(decibels, Tween::default()),
            Self::Silent { manager, .. } => {
                manager.main_track().set_volume(decibels, Tween::default());
            }
        }
    }

    /// Lets `elapsed` pass: the silent output mixes the buffers it lasts, so that the sounds
    /// advance as they would on a device. A device mixes on its own.
    pub(crate) fn advance(&mut self, elapsed: Duration) {
        let Self::Silent {
            manager,
            pending,
            buffer,
        } = self
        else {
            return;
        };
        *pending += elapsed;
        while *pending >= *buffer {
            let backend = manager.backend_mut();
            backend.on_start_processing();
            backend.process();
            *pending -= *buffer;
        }
    }
}

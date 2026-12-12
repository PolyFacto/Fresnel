//! The game's handle on the audio: plays sounds, changes them while they play, and sets the buses.

use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::time::Duration;

use fresnel_core::log::Level;
use fresnel_core::math::Vec3;
use fresnel_ecs::{Entity, Resource};

use crate::Error;
use crate::buses::Buses;
use crate::command::Command;
use crate::device::DeviceThread;
use crate::keeper::Keeper;
use crate::mix_report::MixReport;
use crate::mixer::Mixer;
use crate::mixer_settings::{MAX_VOICE_LIMIT, MixerProblem, MixerSettings};
use crate::offline::OfflineOutput;
use crate::playback::VoiceStart;
use crate::queue::{Producer, queue};
use crate::shared::Shared;
use crate::sound::Sound;
use crate::source::Source;
use crate::spatial::{Attenuation, Listener, Place, PlacedStart, PlacedVoices, Placement};
use crate::streamed_sound::StreamedSound;
use crate::streaming::{StreamWriter, Streamer, open_stream};
use crate::voices::{Allocation, Voice, VoiceTable};

/// The priority of a voice that does not say: halfway.
pub const DEFAULT_PRIORITY: u8 = 128;
/// The lowest pitch a voice plays at: three octaves down.
pub const MIN_PITCH: f32 = 0.125;
/// The highest pitch a voice plays at: three octaves up.
pub const MAX_PITCH: f32 = 8.0;
/// Voice slots of the mixer: twice the most voices that play at once, so that voices cut to make room fade out
/// in slots of their own while the new ones start.
const VOICE_SLOTS: usize = 2 * MAX_VOICE_LIMIT as usize;
/// How long a voice cut to make room for another fades out, in seconds: short, but long enough not to click.
const CUT_FADE_OUT_SECS: f32 = 0.01;
/// Commands the game can send ahead of the audio thread: far more than a frame sends.
const COMMAND_CAPACITY: usize = 1_024;
/// Frames per second of the output until a device is open.
pub(crate) const DEFAULT_OUTPUT_RATE: u32 = 48_000;
/// Interval between two reports of the same problem playing sounds, which may repeat every frame.
const REPORT_INTERVAL: Duration = Duration::from_secs(1);

/// How a sound plays: on which bus, how loud, how high, how much it matters, and where in the world.
///
/// ```
/// use fresnel_audio::{Attenuation, PlaySettings, Place};
/// use fresnel_core::math::Vec3;
///
/// let music = PlaySettings {
///     is_looping: true,
///     priority: 255,
///     fade_in_secs: 2.0,
///     ..PlaySettings::new("Music")
/// };
/// let knock = PlaySettings {
///     place: Place::At(Vec3::new(3.0, 1.0, 0.0)),
///     attenuation: Attenuation { near_m: 1.0, far_m: 15.0 },
///     ..PlaySettings::new("SFX")
/// };
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaySettings<'a> {
    /// The bus it plays on, by name; the bus that goes to the speakers if the mixer has none of that name.
    pub bus: &'a str,
    /// Its volume, as an amplitude: 1 plays it as recorded, 0.5 lowers it by 6 dB.
    pub volume: f32,
    /// Its pitch, from [`MIN_PITCH`] to [`MAX_PITCH`]: 2 plays it an octave higher, and twice as fast.
    pub pitch: f32,
    /// Whether it starts over at its end, until stopped.
    pub is_looping: bool,
    /// How much it matters: when the mixer's voice limit is reached, the voice of lowest priority is cut for a
    /// new one (the quietest among them, then the oldest), unless every voice playing matters more than the new
    /// one, which is then not played. Music and voices the player must hear go high; a crowd's footsteps low.
    pub priority: u8,
    /// Seconds its volume rises over from silence; 0 starts it at once.
    pub fade_in_secs: f32,
    /// Where it is heard from: everywhere, or a place of the world, heard from the [`Listener`].
    pub place: Place,
    /// How it fades with its distance to the listener, when it has a place in the world.
    pub attenuation: Attenuation,
}

impl<'a> PlaySettings<'a> {
    /// A sound played once on `bus`, as recorded, at [`DEFAULT_PRIORITY`], heard everywhere.
    #[must_use]
    pub const fn new(bus: &'a str) -> Self {
        Self {
            bus,
            volume: 1.0,
            pitch: 1.0,
            is_looping: false,
            priority: DEFAULT_PRIORITY,
            fade_in_secs: 0.0,
            place: Place::Everywhere,
            attenuation: Attenuation::DEFAULT,
        }
    }
}

/// The audio of the game, a resource of the presentation (`add_audio` inserts it): plays sounds on the mixer's
/// buses, changes their volume and pitch while they play, and sets the buses' volumes. Sounds placed in the world
/// fade with their distance to the [`Listener`] the game places, and are heard on their side of it; those
/// following an entity move with it (`add_audio`'s systems move them once per frame).
///
/// Everything it asks takes effect on the audio thread within a few milliseconds, without ever waiting for it.
/// A voice ([`Voice`]) names a sound playing; once it is over it names nothing, and what is asked of it does
/// nothing. Values out of range are brought back into it: a negative volume is silence, a pitch is clamped.
///
/// Without an audio device (none plugged, or a machine without sound), everything works the same, silently:
/// sounds play and end on time, and the device is used as soon as one appears.
pub struct Audio {
    commands: Producer<Command>,
    shared: Arc<Shared>,
    voices: VoiceTable,
    placed: PlacedVoices,
    buses: Buses,
    keeper: Keeper,
    /// New streams, to the thread that decodes them.
    streams: Sender<StreamWriter>,
    report: MixReport,
    /// The thread that drives the device; `None` with an offline output.
    device: Option<DeviceThread>,
}

impl Resource for Audio {}

/// The game's side of the audio, and what the output's side needs: its mixer, and the decoder of streams.
type Parts = (Audio, Mixer, Streamer);

impl Audio {
    /// The audio of the game, playing through the system's default output device, which it follows when it
    /// changes (headphones plugged in), and survives losing.
    ///
    /// # Errors
    ///
    /// [`Error::Thread`] if the system cannot start the thread that drives the device.
    pub fn new() -> Result<Self, Error> {
        let (mut audio, mixer, streamer) = Self::parts(DEFAULT_OUTPUT_RATE);
        audio.device = Some(DeviceThread::spawn(
            mixer,
            Arc::clone(&audio.shared),
            streamer,
        )?);
        Ok(audio)
    }

    /// The audio of the game, mixed into an [`OfflineOutput`] at `output_rate` frames per second instead of a
    /// device: for tests, tools rendering sounds to files, and benchmarks.
    ///
    /// # Panics
    ///
    /// If `output_rate` is zero.
    #[must_use]
    pub fn with_offline_output(output_rate: u32) -> (Self, OfflineOutput) {
        assert!(output_rate > 0, "the output plays frames");
        let (audio, mixer, streamer) = Self::parts(output_rate);
        (audio, OfflineOutput::new(mixer, streamer))
    }

    fn parts(output_rate: u32) -> Parts {
        let (commands, consumer) = queue(COMMAND_CAPACITY);
        let shared = Arc::new(Shared::new(VOICE_SLOTS, output_rate));
        let (streams, incoming) = mpsc::channel();
        let buses = Buses::new();
        let audio = Self {
            commands,
            shared: Arc::clone(&shared),
            voices: VoiceTable::new(VOICE_SLOTS, buses.settings().voice_limit as usize),
            placed: PlacedVoices::new(VOICE_SLOTS),
            buses,
            keeper: Keeper::default(),
            streams,
            report: MixReport::default(),
            device: None,
        };
        let mixer = Mixer::new(consumer, VOICE_SLOTS, output_rate, shared);
        (audio, mixer, Streamer::new(incoming))
    }

    /// Plays `sound` as `settings` say: its voice, or `None` if every voice playing matters more
    /// ([`PlaySettings::priority`]).
    pub fn play(&mut self, sound: &Sound, settings: &PlaySettings<'_>) -> Option<Voice> {
        self.keeper.keep_sound(sound.shared());
        let source = Source::decoded(Arc::clone(sound.shared()), settings.is_looping);
        self.start(source, settings)
    }

    /// Plays `sound`, decoding it while it plays, as `settings` say: its voice, or `None` if every voice
    /// playing matters more, or if its file cannot be decoded (an error is logged).
    pub fn play_streamed(
        &mut self,
        sound: &StreamedSound,
        settings: &PlaySettings<'_>,
    ) -> Option<Voice> {
        let (reader, writer, kept) = match open_stream(sound, settings.is_looping) {
            Ok(stream) => stream,
            Err(problem) => {
                fresnel_core::error!("a streamed sound cannot play: {problem}");
                return None;
            }
        };
        self.keeper.keep_stream(kept);
        let voice = self.start(Source::Streamed(reader), settings)?;
        // The writer stops by itself if the voice is gone, so a failed send loses nothing.
        let _ = self.streams.send(writer);
        if let Some(device) = &self.device {
            device.wake();
        }
        Some(voice)
    }

    /// Starts a voice reading `source`.
    fn start(&mut self, source: Source, settings: &PlaySettings<'_>) -> Option<Voice> {
        let volume = sanitize_volume(settings.volume);
        let heard = self.placed.hear(settings.place, &settings.attenuation);
        let heard_volume = volume * heard.gain;
        let (voice, cut) = match self.voices.allocate(settings.priority, heard_volume) {
            Allocation::Voice(voice) => (voice, None),
            Allocation::Cutting { voice, cut } => (voice, Some(cut)),
            Allocation::Refused => {
                fresnel_core::profile_count!("audio.voices_refused", 1);
                return None;
            }
        };
        if let Some(cut) = cut {
            fresnel_core::profile_count!("audio.voices_cut", 1);
            self.send(Command::Stop {
                voice: cut,
                fade_out_secs: CUT_FADE_OUT_SECS,
            });
        }
        self.placed.start(
            voice,
            PlacedStart {
                place: settings.place,
                attenuation: settings.attenuation,
                volume,
                heard,
            },
        );
        let start = VoiceStart {
            bus: self.bus_index(settings.bus),
            volume: heard_volume,
            pitch: sanitize_pitch(settings.pitch),
            pan: heard.pan,
            fade_in_secs: sanitize_secs(settings.fade_in_secs),
        };
        if self.send(Command::Play {
            voice,
            source,
            start,
        }) {
            Some(voice)
        } else {
            self.voices.cancel(voice);
            None
        }
    }

    /// Moves the volume of `voice` to `volume` over `secs` seconds: its own volume, which its distance to the
    /// listener lowers if it has a place in the world.
    pub fn set_volume(&mut self, voice: Voice, volume: f32, secs: f32) {
        if self.voices.is_playing(voice) {
            let volume = self.placed.set_volume(voice, sanitize_volume(volume));
            self.voices.set_volume(voice, volume);
            self.send(Command::SetVolume {
                voice,
                volume,
                secs: sanitize_secs(secs),
            });
        }
    }

    /// Moves the pitch of `voice` to `pitch` over `secs` seconds.
    pub fn set_pitch(&mut self, voice: Voice, pitch: f32, secs: f32) {
        if self.voices.is_playing(voice) {
            self.send(Command::SetPitch {
                voice,
                pitch: sanitize_pitch(pitch),
                secs: sanitize_secs(secs),
            });
        }
    }

    /// Fades `voice` out over `fade_out_secs` seconds, then ends it. It no longer counts in the voice limit.
    pub fn stop(&mut self, voice: Voice, fade_out_secs: f32) {
        if self.voices.is_playing(voice) {
            self.voices.release(voice);
            self.send(Command::Stop {
                voice,
                fade_out_secs: sanitize_secs(fade_out_secs),
            });
        }
    }

    /// Whether `voice` is still heard: playing, or fading out after a stop.
    #[must_use]
    pub fn is_playing(&self, voice: Voice) -> bool {
        self.voices.is_alive(voice)
    }

    /// How many voices play, those fading out after a stop not counted: at most the mixer's voice limit.
    #[must_use]
    pub fn playing_voices(&self) -> usize {
        self.voices.playing()
    }

    /// Places the listener, which sounds placed in the world are heard from: they are heard from there from the
    /// next frame (`add_audio`'s systems), and those starting from now on at once.
    pub fn set_listener(&mut self, listener: Listener) {
        self.placed.set_listener(listener);
    }

    /// Where the listener stands.
    #[must_use]
    pub fn listener(&self) -> &Listener {
        self.placed.listener()
    }

    /// The voices following an entity, and the entity each follows.
    pub(crate) fn followed(&self) -> impl Iterator<Item = (Voice, Entity)> {
        self.placed.followed()
    }

    /// Hears the voices placed in the world from the listener, those following entities moved to `positions`,
    /// over `secs` seconds: once per frame, from where they are drawn.
    pub(crate) fn place(&mut self, positions: &[(Voice, Vec3)], secs: f32) {
        let Self {
            placed,
            voices,
            commands,
            ..
        } = self;
        placed.place(positions, voices, |Placement { voice, volume, pan }| {
            push(
                commands,
                Command::SetVolume {
                    voice,
                    volume,
                    secs,
                },
            );
            push(commands, Command::SetPan { voice, pan, secs });
        });
    }

    /// Sets the player's volume of the bus named `bus`, as an amplitude multiplying the game's own balance: the
    /// options menu's setting, kept when the mixer's settings reload. A bus the mixer does not have is reported
    /// in the log.
    pub fn set_bus_volume(&mut self, bus: &str, volume: f32) {
        let volume = sanitize_volume(volume);
        self.change_bus(bus, |player_volume, _| *player_volume = volume);
    }

    /// Mutes or unmutes the bus named `bus`, keeping its volume. A bus the mixer does not have is reported in the
    /// log.
    pub fn set_bus_muted(&mut self, bus: &str, is_muted: bool) {
        self.change_bus(bus, |_, muted| *muted = is_muted);
    }

    /// The player's volume of the bus named `bus`, or `None` if the mixer has no such bus.
    #[must_use]
    pub fn bus_volume(&self, bus: &str) -> Option<f32> {
        self.buses.player_volume(bus)
    }

    /// Whether the bus named `bus` is muted, or `None` if the mixer has no such bus.
    #[must_use]
    pub fn is_bus_muted(&self, bus: &str) -> Option<bool> {
        self.buses.is_muted(bus)
    }

    fn change_bus(&mut self, bus: &str, change: impl FnOnce(&mut f32, &mut bool)) {
        match self.buses.change_player(bus, change) {
            Some((bus, gain)) => {
                self.send(Command::SetBusGain { bus, gain });
            }
            None => fresnel_core::warn!("the mixer has no bus `{bus}`"),
        }
    }

    /// Uses `settings` from now on: the buses and the voice limit. Voices on a bus that is gone move to the bus
    /// that goes to the speakers; the player's volumes are kept, by bus name. `add_audio` applies the game's
    /// settings file whenever it loads.
    ///
    /// # Errors
    ///
    /// The settings' problem, if they are not valid: those in use are kept.
    pub fn apply_settings(&mut self, settings: &MixerSettings) -> Result<(), MixerProblem> {
        let change = self.buses.apply(settings)?;
        self.voices.set_limit(settings.voice_limit as usize);
        self.send(Command::SetLayout(change));
        Ok(())
    }

    /// The name of the mixer's bus that goes to the speakers: its player's volume is the whole game's.
    #[must_use]
    pub fn root_bus(&self) -> &str {
        self.buses.root_name()
    }

    /// The mixer's settings in use.
    #[must_use]
    pub fn settings(&self) -> &MixerSettings {
        self.buses.settings()
    }

    /// Catches up with the audio thread, once per frame (`add_audio`'s systems call it): frees the voices it
    /// ended, and the memory it no longer reads; reports the mixer's counters to the profiler.
    pub fn update(&mut self) {
        fresnel_core::profile_scope!("audio.update");
        self.voices.collect_finished(&self.shared);
        self.keeper.release_unused();
        self.report.publish(self.shared.totals());
    }

    fn bus_index(&self, name: &str) -> usize {
        self.buses.index(name).unwrap_or_else(|| {
            fresnel_core::log_every!(
                REPORT_INTERVAL,
                Level::Warn,
                "the mixer has no bus `{name}`: the sound plays on the bus that goes to the speakers"
            );
            self.buses.root()
        })
    }

    /// Sends `command` to the audio thread; `false`, reported, if its queue is full.
    fn send(&mut self, command: Command) -> bool {
        push(&mut self.commands, command)
    }
}

/// Sends `command` to the audio thread through `commands`; `false`, reported, if its queue is full.
fn push(commands: &mut Producer<Command>, command: Command) -> bool {
    if commands.push(command).is_ok() {
        return true;
    }
    fresnel_core::log_every!(
        REPORT_INTERVAL,
        Level::Warn,
        "the audio thread is behind: {COMMAND_CAPACITY} commands wait, the latest is dropped"
    );
    false
}

impl std::fmt::Debug for Audio {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Audio")
            .field("playing_voices", &self.voices.playing())
            .field("has_device", &self.device.is_some())
            .finish_non_exhaustive()
    }
}

/// `volume`, or silence if it is negative or not a number.
fn sanitize_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.max(0.0)
    } else {
        0.0
    }
}

/// `pitch` within its range, or 1 if it is not a number.
fn sanitize_pitch(pitch: f32) -> f32 {
    if pitch.is_nan() {
        1.0
    } else {
        pitch.clamp(MIN_PITCH, MAX_PITCH)
    }
}

/// `secs`, or 0 if it is negative or not a number.
fn sanitize_secs(secs: f32) -> f32 {
    if secs.is_finite() { secs.max(0.0) } else { 0.0 }
}

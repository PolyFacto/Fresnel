//! The audio through its public API, mixed offline: what comes out of the speakers.

use fresnel_assets::Asset;
use fresnel_audio::{
    Attenuation, Audio, BusSettings, Channels, Listener, MixerSettings, OfflineOutput, Place,
    PlaySettings, Sound, SoundData, StreamedSound,
};
use fresnel_core::math::Vec3;

const RATE: u32 = 48_000;
/// A tenth of a second of output: longer than any smoothing of the mixer.
const SETTLE_FRAMES: usize = 4_800;
const TOLERANCE: f32 = 1e-5;

/// A mono sound holding `level` for `secs` seconds.
fn constant(level: f32, secs: f32) -> Sound {
    let frames = (secs * RATE as f32) as usize;
    Sound::new(
        SoundData::new(vec![level; frames].into(), Channels::Mono, RATE)
            .expect("the sound is valid"),
    )
}

/// A mixer of a `Master` bus fed by `Music` and `SFX`, the music at half its volume.
fn mixer(voice_limit: u32) -> MixerSettings {
    let bus = |name: &str, parent: Option<&str>, volume: f32| BusSettings {
        name: name.to_owned(),
        parent: parent.map(str::to_owned),
        volume,
    };
    MixerSettings {
        voice_limit,
        buses: vec![
            bus("Master", None, 1.0),
            bus("Music", Some("Master"), 0.5),
            bus("SFX", Some("Master"), 1.0),
        ],
    }
}

fn audio(voice_limit: u32) -> (Audio, OfflineOutput) {
    let (mut audio, output) = Audio::with_offline_output(RATE);
    audio
        .apply_settings(&mixer(voice_limit))
        .expect("the settings are valid");
    (audio, output)
}

/// The left channel of the next `frames` frames.
fn render(output: &mut OfflineOutput, frames: usize) -> Vec<f32> {
    let mut out = vec![[0.0; 2]; frames];
    output.render(&mut out);
    out.iter().map(|frame| frame[0]).collect()
}

/// The left channel once the mix has settled.
fn settled(output: &mut OfflineOutput) -> f32 {
    settled_frame(output)[0]
}

/// Both channels once the mix has settled.
fn settled_frame(output: &mut OfflineOutput) -> [f32; 2] {
    let mut out = vec![[0.0; 2]; SETTLE_FRAMES];
    output.render(&mut out);
    out.last().copied().unwrap_or_default()
}

fn assert_near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < TOLERANCE,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_sound_plays_at_its_volume_times_its_buses_gains() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    audio.play(
        &sound,
        &PlaySettings {
            volume: 0.8,
            ..PlaySettings::new("Music")
        },
    );
    assert_near(settled(&mut output), 0.5 * 0.8 * 0.5);
}

#[test]
fn a_bus_volume_changes_while_its_sounds_play() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    audio.play(&sound, &PlaySettings::new("SFX"));
    assert_near(settled(&mut output), 0.5);
    audio.set_bus_volume("SFX", 0.25);
    let ramp = render(&mut output, 8);
    assert!(
        ramp[0] < 0.5 && ramp[0] > 0.125,
        "the change is smoothed, not a jump"
    );
    assert_near(settled(&mut output), 0.125);
    assert_eq!(audio.bus_volume("SFX"), Some(0.25));
}

#[test]
fn a_muted_bus_is_silent_and_keeps_its_volume() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    audio.play(&sound, &PlaySettings::new("SFX"));
    audio.set_bus_volume("SFX", 0.5);
    audio.set_bus_muted("SFX", true);
    assert_near(settled(&mut output), 0.0);
    audio.set_bus_muted("SFX", false);
    assert_near(settled(&mut output), 0.25);
}

#[test]
fn an_unknown_bus_plays_on_the_one_that_goes_to_the_speakers() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    assert!(audio.play(&sound, &PlaySettings::new("Voice")).is_some());
    assert_near(settled(&mut output), 0.5);
}

#[test]
fn a_finished_voice_names_nothing() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 0.01);
    let voice = audio
        .play(&sound, &PlaySettings::new("SFX"))
        .expect("the voice plays");
    render(&mut output, SETTLE_FRAMES);
    audio.update();
    assert!(!audio.is_playing(voice));
    assert_eq!(audio.playing_voices(), 0);
    // Asking anything of it does nothing, even once its slot plays another sound.
    let other = audio
        .play(
            &sound,
            &PlaySettings {
                is_looping: true,
                ..PlaySettings::new("SFX")
            },
        )
        .expect("the voice plays");
    audio.stop(voice, 0.0);
    assert_near(settled(&mut output), 0.5);
    assert!(audio.is_playing(other));
}

#[test]
fn a_stopped_voice_fades_out_then_ends() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    let voice = audio
        .play(&sound, &PlaySettings::new("SFX"))
        .expect("the voice plays");
    render(&mut output, 16);
    audio.stop(voice, 0.05);
    let fade = render(&mut output, SETTLE_FRAMES);
    assert!(
        fade[RATE as usize / 40] > 0.1,
        "halfway through, the voice is still heard"
    );
    assert_near(fade[SETTLE_FRAMES - 1], 0.0);
    audio.update();
    assert!(!audio.is_playing(voice));
}

#[test]
fn volume_and_pitch_change_while_a_voice_plays() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 0.2);
    let voice = audio
        .play(&sound, &PlaySettings::new("SFX"))
        .expect("the voice plays");
    audio.set_volume(voice, 0.5, 0.0);
    assert_near(settled(&mut output), 0.25);
    // At pitch 2 the remaining tenth of a second plays in half the time, give or take the few milliseconds the
    // pitch takes to change.
    audio.set_pitch(voice, 2.0, 0.0);
    render(&mut output, SETTLE_FRAMES / 2 + 256);
    audio.update();
    assert!(!audio.is_playing(voice));
}

#[test]
fn beyond_the_voice_limit_the_least_important_voice_is_cut() {
    let (mut audio, mut output) = audio(2);
    let sound = constant(0.1, 1.0);
    let footstep = audio
        .play(
            &sound,
            &PlaySettings {
                priority: 10,
                ..PlaySettings::new("SFX")
            },
        )
        .expect("the voice plays");
    let music = audio
        .play(
            &sound,
            &PlaySettings {
                priority: 255,
                ..PlaySettings::new("SFX")
            },
        )
        .expect("the voice plays");
    let impact = audio
        .play(
            &sound,
            &PlaySettings {
                priority: 100,
                ..PlaySettings::new("SFX")
            },
        )
        .expect("the voice plays");
    assert_eq!(audio.playing_voices(), 2);
    // Two voices of 0.1 remain once the cut one has faded out.
    assert_near(settled(&mut output), 0.2);
    audio.update();
    assert!(!audio.is_playing(footstep));
    assert!(audio.is_playing(music) && audio.is_playing(impact));
    assert!(
        audio
            .play(
                &sound,
                &PlaySettings {
                    priority: 50,
                    ..PlaySettings::new("SFX")
                }
            )
            .is_none(),
        "every voice playing matters more"
    );
}

/// Full volume within 2 m, silent from 20 m: 10 m away, a sound plays at (2 / 10 - 2 / 20) / (1 - 2 / 20).
const ATTENUATION: Attenuation = Attenuation {
    near_m: 2.0,
    far_m: 20.0,
};
/// The gain of a sound 10 m away with [`ATTENUATION`].
const GAIN_AT_10_M: f32 = 0.1 / 0.9;

#[test]
fn a_placed_sound_fades_with_its_distance_and_is_heard_on_its_side() {
    let (mut audio, mut output) = audio(8);
    audio.set_listener(Listener {
        position: Vec3::new(5.0, 5.0, 0.0),
        right: Vec3::Y,
    });
    let sound = constant(0.5, 1.0);
    let at = |position: Vec3| PlaySettings {
        place: Place::At(position),
        attenuation: ATTENUATION,
        ..PlaySettings::new("SFX")
    };
    let voice = audio
        .play(&sound, &at(Vec3::new(5.0, 15.0, 0.0)))
        .expect("the voice plays");
    // On the listener's right, as far as a sound goes: its left ear hears a fifth of it.
    let [left, right] = settled_frame(&mut output);
    assert_near(right, 0.5 * GAIN_AT_10_M);
    assert_near(left, 0.5 * GAIN_AT_10_M * 0.2);
    // Its own volume is lowered by its distance too.
    audio.set_volume(voice, 0.5, 0.0);
    assert_near(settled_frame(&mut output)[1], 0.25 * GAIN_AT_10_M);
    audio.stop(voice, 0.0);
    // In front, within its near distance: both ears, at full volume.
    audio.play(&sound, &at(Vec3::new(6.0, 5.0, 0.0)));
    let [left, right] = settled_frame(&mut output);
    assert_near(left, 0.5);
    assert_near(right, 0.5);
}

#[test]
fn among_voices_that_matter_as_much_the_farthest_is_cut() {
    let (mut audio, mut output) = audio(2);
    let sound = constant(0.1, 1.0);
    let at = |x: f32| PlaySettings {
        place: Place::At(Vec3::new(x, 0.0, 0.0)),
        attenuation: ATTENUATION,
        ..PlaySettings::new("SFX")
    };
    let near = audio.play(&sound, &at(1.0)).expect("the voice plays");
    let far = audio.play(&sound, &at(10.0)).expect("the voice plays");
    let newest = audio.play(&sound, &at(0.0)).expect("the voice plays");
    settled(&mut output);
    audio.update();
    assert!(!audio.is_playing(far));
    assert!(audio.is_playing(near) && audio.is_playing(newest));
}

#[test]
fn a_streamed_sound_plays_like_the_decoded_one() {
    let file = include_bytes!("data/tones.ogg");
    let decoded = Sound::decode(file).expect("the test file is valid");
    let streamed = StreamedSound::decode(file).expect("the test file is valid");
    let mix = |play: &dyn Fn(&mut Audio)| {
        let (mut audio, mut output) = audio(8);
        play(&mut audio);
        let mut frames = Vec::new();
        for _ in 0..20 {
            output.decode_streams();
            frames.extend(render(&mut output, 1_024));
        }
        frames
    };
    let from_decoded = mix(&|audio| {
        audio.play(&decoded, &PlaySettings::new("Music"));
    });
    let from_stream = mix(&|audio| {
        audio.play_streamed(&streamed, &PlaySettings::new("Music"));
    });
    assert!(from_decoded.iter().any(|&sample| sample != 0.0));
    assert_eq!(from_decoded, from_stream);
}

#[test]
fn reloaded_settings_move_the_voices_of_a_removed_bus_and_keep_the_player_volumes() {
    let (mut audio, mut output) = audio(8);
    let sound = constant(0.5, 1.0);
    audio.play(&sound, &PlaySettings::new("Music"));
    audio.set_bus_volume("Master", 0.5);
    let mut without_music = mixer(8);
    without_music.buses.retain(|bus| bus.name != "Music");
    audio
        .apply_settings(&without_music)
        .expect("the settings are valid");
    // The music now plays on Master, at the player's volume of Master.
    assert_near(settled(&mut output), 0.25);
    assert_eq!(audio.bus_volume("Music"), None);
}

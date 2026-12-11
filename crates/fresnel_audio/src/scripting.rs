//! The `audio` library of the presentation's scripts: sounds played from the game's content, placed in the world,
//! changed while they play and stopped (ADR 0063). The simulation's scripts have no audio: what they make happen
//! reaches the presentation's as events, which play the sounds.

use fresnel_assets::{Assets, VirtualPath, load_asset};
use fresnel_ecs::World;
use fresnel_script::{Arguments, Library, LibraryFunction, ScriptValue};

use crate::spatial::{Attenuation, Place};
use crate::system::drawn_position;
use crate::{Audio, DEFAULT_PRIORITY, PlaySettings, Sound, Voice};

/// The `audio` library, which `add_audio` gives the presentation's scripts.
pub(crate) const AUDIO_LIBRARY: Library = Library {
    name: "audio",
    description: "Sounds of the game's content, played on the mixer's buses, and placed in the world.",
    types: TYPES,
    functions: &[
        LibraryFunction {
            name: "load",
            description: "Starts loading the sound at `path`, so that it plays at once when first asked for.",
            signature: "(path: string) -> ()",
            call: load,
        },
        LibraryFunction {
            name: "play",
            description: "Plays the sound at `path`: its voice, or nil while the sound loads, or if every voice \
                          playing matters more.",
            signature: "(path: string, options: PlayOptions?) -> Voice?",
            call: play,
        },
        LibraryFunction {
            name: "set_volume",
            description: "Moves the voice's own volume to `volume` over `secs` seconds (at once if not given).",
            signature: "(voice: Voice, volume: number, secs: number?) -> ()",
            call: set_volume,
        },
        LibraryFunction {
            name: "set_pitch",
            description: "Moves the voice's pitch to `pitch` over `secs` seconds (at once if not given).",
            signature: "(voice: Voice, pitch: number, secs: number?) -> ()",
            call: set_pitch,
        },
        LibraryFunction {
            name: "stop",
            description: "Fades the voice out over `secs` seconds (at once if not given), then ends it.",
            signature: "(voice: Voice, secs: number?) -> ()",
            call: stop,
        },
        LibraryFunction {
            name: "is_playing",
            description: "Whether the voice is still heard.",
            signature: "(voice: Voice) -> boolean",
            call: is_playing,
        },
    ],
};

/// The types the library's functions name.
const TYPES: &str = "-- A sound playing: a number, the same for the same voice.
type Voice = number

-- How a sound plays; every option may be left out.
type PlayOptions = {
    -- The mixer's bus it plays on; the bus that goes to the speakers if left out.
    bus: string?,
    -- Its own volume, as an amplitude: 1 as recorded (the default), 0.5 lowers it by 6 dB.
    volume: number?,
    -- 2 plays it an octave higher, and twice as fast; 1 by default.
    pitch: number?,
    -- Whether it starts over at its end, until stopped.
    looping: boolean?,
    -- How much it matters, from 0 to 255 (128 by default): past the voice limit, the least important is cut.
    priority: number?,
    -- Seconds its volume rises over from silence.
    fade_in_secs: number?,
    -- Where it is heard from: a point, or an entity it follows; everywhere if left out.
    at: (vector | Entity)?,
    -- Placed, it plays at full volume up to this distance to the listener, in meters (2 by default).
    near_m: number?,
    -- Placed, it is silent from this distance, in meters (40 by default).
    far_m: number?,
}
";

/// The options `audio.play` takes.
const PLAY_OPTIONS: [&str; 9] = [
    "bus",
    "volume",
    "pitch",
    "looping",
    "priority",
    "fade_in_secs",
    "at",
    "near_m",
    "far_m",
];
/// What scripts are told when the world holds no audio.
const NO_AUDIO: &str = "the game plays no sound";

/// `audio.load(path)`.
fn load(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let path = arguments.get::<VirtualPath>(0, world)?;
    load_asset::<Sound>(world, &path).ok_or("the game has no content to load sounds from")?;
    Ok(ScriptValue::Nil)
}

/// `audio.play(path, options?)`.
fn play(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    arguments.check_options(&PLAY_OPTIONS)?;
    let path = arguments.get::<VirtualPath>(0, world)?;
    let handle =
        load_asset::<Sound>(world, &path).ok_or("the game has no content to load sounds from")?;
    let Some(sound) = world
        .resource::<Assets<Sound>>()
        .and_then(|sounds| sounds.get(handle))
        .cloned()
    else {
        return Ok(ScriptValue::Nil);
    };
    let Some(place) = place(world, arguments.option_value("at"))? else {
        return Ok(ScriptValue::Nil);
    };
    let bus = match arguments.option::<String>("bus", world)? {
        Some(bus) => bus,
        None => audio(world)?.root_bus().to_owned(),
    };
    let defaults = PlaySettings::new(&bus);
    let option = |name: &str, default: f32| {
        arguments
            .option::<f32>(name, world)
            .map(|value| value.unwrap_or(default))
    };
    let settings = PlaySettings {
        volume: option("volume", defaults.volume)?,
        pitch: option("pitch", defaults.pitch)?,
        is_looping: arguments.option::<bool>("looping", world)?.unwrap_or(false),
        priority: priority(option("priority", f32::from(DEFAULT_PRIORITY))?),
        fade_in_secs: option("fade_in_secs", defaults.fade_in_secs)?,
        place,
        attenuation: Attenuation {
            near_m: option("near_m", Attenuation::DEFAULT.near_m)?,
            far_m: option("far_m", Attenuation::DEFAULT.far_m)?,
        },
        ..defaults
    };
    let voice = audio_mut(world)?.play(&sound, &settings);
    Ok(voice.map_or(ScriptValue::Nil, |voice| {
        ScriptValue::Number(voice.to_number())
    }))
}

/// Where a sound given `at` is heard from; `None` for an entity that no longer exists, which plays nothing.
fn place(world: &World, at: &ScriptValue) -> Result<Option<Place>, String> {
    match *at {
        ScriptValue::Nil => Ok(Some(Place::Everywhere)),
        ScriptValue::Vector(point) => Ok(Some(Place::At(point))),
        ScriptValue::Number(_) | ScriptValue::Entity(_) => {
            let Some(entity) = at.entity(world) else {
                return Ok(None);
            };
            let from =
                drawn_position(world, entity).ok_or("option `at`: the entity has no `Position`")?;
            Ok(Some(Place::Following { entity, from }))
        }
        _ => Err(format!(
            "option `at` expects a vector or an entity, not a {}",
            at.kind()
        )),
    }
}

/// A script's priority, rounded and brought into 0–255.
fn priority(priority: f32) -> u8 {
    // Lossless once clamped: a whole number of the `u8` range.
    priority.round().clamp(0.0, f32::from(u8::MAX)) as u8
}

/// `audio.set_volume(voice, volume, secs?)`.
fn set_volume(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let (voice, volume, secs) = change(world, arguments)?;
    audio_mut(world)?.set_volume(voice, volume, secs);
    Ok(ScriptValue::Nil)
}

/// `audio.set_pitch(voice, pitch, secs?)`.
fn set_pitch(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let (voice, pitch, secs) = change(world, arguments)?;
    audio_mut(world)?.set_pitch(voice, pitch, secs);
    Ok(ScriptValue::Nil)
}

/// The voice, the value and the seconds of a change: `(voice, value, secs?)`.
fn change(world: &World, arguments: &Arguments) -> Result<(Voice, f32, f32), String> {
    Ok((
        voice(arguments)?,
        arguments.get::<f32>(1, world)?,
        arguments.optional::<f32>(2, world)?.unwrap_or(0.0),
    ))
}

/// `audio.stop(voice, secs?)`.
fn stop(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let voice = voice(arguments)?;
    let secs = arguments.optional::<f32>(1, world)?.unwrap_or(0.0);
    audio_mut(world)?.stop(voice, secs);
    Ok(ScriptValue::Nil)
}

/// `audio.is_playing(voice)`.
fn is_playing(world: &mut World, arguments: &Arguments) -> Result<ScriptValue, String> {
    let voice = voice(arguments)?;
    Ok(ScriptValue::Boolean(audio(world)?.is_playing(voice)))
}

/// The voice a script gave first.
fn voice(arguments: &Arguments) -> Result<Voice, String> {
    match *arguments.value(0) {
        ScriptValue::Number(number) => Voice::from_number(number),
        _ => None,
    }
    .ok_or_else(|| "argument 1 expects a voice, as `audio.play` gives it".to_owned())
}

fn audio(world: &World) -> Result<&Audio, String> {
    world.resource::<Audio>().ok_or_else(|| NO_AUDIO.to_owned())
}

fn audio_mut(world: &mut World) -> Result<&mut Audio, String> {
    world
        .resource_mut::<Audio>()
        .ok_or_else(|| NO_AUDIO.to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::num::NonZeroUsize;
    use std::time::{Duration, Instant};

    use fresnel_app::Position;
    use fresnel_assets::{Assets, VirtualFileSystem};
    use fresnel_core::math::Vec3;
    use fresnel_ecs::World;
    use fresnel_jobs::JobSystem;
    use fresnel_script::{Arguments, ScriptValue};

    use super::{is_playing, play, stop};
    use crate::test_support::{RATE, settled_frame, steady};
    use crate::{Audio, OfflineOutput, Sound, encode_wav};

    const SOUND: &str = "sounds/steady.wav";
    /// How long the test waits for its sound to load, at most.
    const LOAD_TIMEOUT: Duration = Duration::from_secs(10);

    /// A world with offline audio and a content holding [`SOUND`], loaded.
    fn world() -> (World, OfflineOutput) {
        let root = std::env::temp_dir().join("fresnel_audio_scripting");
        let file = root.join(SOUND);
        fs::create_dir_all(file.parent().expect("in a directory")).expect("can be created");
        fs::write(&file, encode_wav(&steady(0.5))).expect("can be written");
        let mut files = VirtualFileSystem::new();
        files
            .mount_directory("test", &root)
            .expect("can be mounted");
        let (audio, output) = Audio::with_offline_output(RATE);
        let mut world = World::new();
        world.insert_resource(files);
        world.insert_resource(audio);
        let jobs = JobSystem::with_worker_count(NonZeroUsize::MIN).expect("a worker starts");
        let started = Instant::now();
        let (mut world, mut output) = (world, output);
        loop {
            let voice = play(&mut world, &path_only()).expect("the sound plays once loaded");
            if voice != ScriptValue::Nil {
                // Played as soon as it loaded: stopped, so that the test hears its own voices only.
                stop(&mut world, &voice_arguments(&voice)).expect("the voice stops");
                settled_frame(&mut output);
                return (world, output);
            }
            assert!(started.elapsed() < LOAD_TIMEOUT, "the sound loads in time");
            let mut sounds = world
                .remove_resource::<Assets<Sound>>()
                .expect("`play` loads the sound");
            sounds.update(world.resource().expect("inserted above"), &jobs);
            world.insert_resource(sounds);
        }
    }

    fn path_only() -> Arguments {
        Arguments::new(vec![ScriptValue::String(SOUND.to_owned())], Vec::new())
    }

    fn with_options(options: Vec<(&str, ScriptValue)>) -> Arguments {
        let options = options
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        Arguments::new(vec![ScriptValue::String(SOUND.to_owned())], options)
    }

    fn voice_arguments(voice: &ScriptValue) -> Arguments {
        Arguments::new(vec![voice.clone()], Vec::new())
    }

    #[test]
    fn scripts_play_sounds_placed_at_entities_and_stop_them() {
        let (mut world, mut output) = world();
        let ball = world.spawn((Position::new(Vec3::new(1.0, 0.0, 0.0)),));
        let options = with_options(vec![
            ("at", ScriptValue::Entity(ball)),
            ("volume", ScriptValue::Number(0.5)),
            ("looping", ScriptValue::Boolean(true)),
        ]);
        let voice = play(&mut world, &options).expect("the sound plays");
        assert!(matches!(voice, ScriptValue::Number(_)), "{voice:?}");
        assert_eq!(
            is_playing(&mut world, &voice_arguments(&voice)),
            Ok(ScriptValue::Boolean(true))
        );
        // Halfway to the listener's right, at half its volume.
        let [left, right] = settled_frame(&mut output);
        assert!((left - 0.25 * 0.6).abs() < 1e-5, "{left}");
        assert!((right - 0.25).abs() < 1e-5, "{right}");
        stop(&mut world, &voice_arguments(&voice)).expect("the voice stops");
        assert_eq!(settled_frame(&mut output), [0.0, 0.0]);

        world.despawn(ball).expect("spawned above");
        assert_eq!(
            play(&mut world, &options),
            Ok(ScriptValue::Nil),
            "nothing to follow"
        );
        assert!(
            play(
                &mut world,
                &with_options(vec![("volumme", ScriptValue::Number(1.0))])
            )
            .is_err(),
            "a misspelt option"
        );
        assert!(
            play(
                &mut world,
                &with_options(vec![("at", ScriptValue::Boolean(true))])
            )
            .is_err(),
            "`at` takes a vector or an entity"
        );
        assert_eq!(
            is_playing(&mut world, &voice_arguments(&ScriptValue::Number(12.0))),
            Ok(ScriptValue::Boolean(false))
        );
        assert!(is_playing(&mut world, &voice_arguments(&ScriptValue::Number(0.5))).is_err());
    }
}

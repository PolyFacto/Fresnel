# Audio procedure

This document describes how the engine plays sounds, through the `fresnel_audio` crate, built on [kira](https://crates.io/crates/kira) (see [`overview.md`](../design/overview.md)). It covers the sound files and their two kinds of assets, the groups and their volumes, playing and stopping a sound, placing it in the world and the listener, when the engine updates the audio, playing without an audio device, how to see the audio in Tracy, and how to test the crate.

## 1. Write a sound file

A sound is an asset (see [`assets.md`](assets.md)), read from a WAV, Ogg Vorbis or FLAC file: the extensions `wav`, `ogg` and `flac`. The same file loads as either of two kinds of assets, chosen by the type given to `Assets::load`:

| Asset           | Loader                | Decoded            | Use it for                                    |
|-----------------|-----------------------|--------------------|-----------------------------------------------|
| `Sound`         | `SoundLoader`         | At once, on a job  | The short sounds played often: the effects    |
| `StreamedSound` | `StreamedSoundLoader` | While it plays     | The long sounds: the music and the ambiences  |

```rust
let jump = assets.load::<Sound>("sounds/jump.wav");
let theme = assets.load::<StreamedSound>("music/theme.ogg");
```

- A `Sound` keeps its samples in memory, and every play shares them: it starts at once, at no cost.
- A `StreamedSound` keeps only its file in memory, and each play decodes it on a thread of kira: a few minutes of music decoded at once would take tens of megabytes.
- `duration()` gives how long either lasts, played once.

A file that is not a sound of these formats fails to load, and the error is logged. The engine registers both loaders before the setup of the game (see [`engine.md`](engine.md)).

## 2. Create the groups

The sounds are mixed in groups that the game creates, such as the music, the effects and the voices. Each group has its volume, and every sound follows the master volume:

```rust
fn set_up(setup: &mut Setup<'_>) {
    let music = setup.audio.add_group("music");
    let effects = setup.audio.add_group("effects");
    setup.audio.set_volume(music, 0.6);
    setup.world.insert_resource(Mix { music, effects });
}
```

| Method                      | Use                                                                         |
|-----------------------------|-----------------------------------------------------------------------------|
| `add_group(name)`           | Creates the group `name` at full volume, or returns it if it exists         |
| `group(name)`               | The group `name`, if it was created                                         |
| `set_volume(group, volume)` | Sets the volume of a group, which its sounds follow at once                 |
| `volume(group)`             | The volume of a group                                                       |
| `set_master_volume(volume)` | Sets the volume every sound follows                                         |
| `master_volume()`           | The master volume                                                           |

A volume is a factor of the amplitude: `0.0` is silent, `1.0` unchanged, `0.5` about 6 dB quieter. A negative volume panics. The game keeps the groups in a resource of its own, here `Mix`; the settings of the player will set their volumes.

## 3. Play and stop a sound

`Audio` is a resource of the world. A system of the frame schedule plays a sound with `play`, which takes a `PlaySound` and returns a `SoundId`:

```rust
fn play_jump(mut audio: ResMut<Audio>, actions: Res<Actions>, controls: Res<Controls>, sounds: Res<Sounds>, mix: Res<Mix>) {
    if actions.frame().just_pressed(controls.jump) {
        audio.play(PlaySound::new(sounds.jump).in_group(mix.effects));
    }
}
```

| Method of `PlaySound`  | Use                                                                         | Default             |
|------------------------|-----------------------------------------------------------------------------|---------------------|
| `PlaySound::new(sound)` | Plays a `Handle<Sound>` or a `Handle<StreamedSound>`                       |                     |
| `in_group(group)`      | Mixes the sound in `group`                                                  | Outside of a group  |
| `looped()`             | Plays it in a loop, until it is stopped                                     | Once                |
| `volume(volume)`       | Plays it at `volume` times its own volume                                   | `1.0`               |
| `at(position)`         | Places it at a point of the world (see section 4)                           | The same everywhere |
| `on(entity)`           | Places it on an entity, which it follows (see section 4)                    | The same everywhere |
| `distances(near, far)` | The distances of a sound placed in the world (see section 4)                | 2 and 30 tiles      |

- The sound starts at the next update of the audio once its asset is loaded: `play` can be called right after `load`. If its asset fails to load, it never plays.
- `stop(id)` stops the sound after a short fade that avoids a click. Stopping a sound already stopped does nothing.
- `state(id)` says whether the sound is `Loading`, `Playing` or `Stopped`. A sound played once stops at the update that follows its end. A `SoundId` never names another play once its sound is stopped.
- A music is a `StreamedSound` played `looped` in its group, whose `SoundId` the game keeps to stop it.

The sounds are played from the frame schedule only, never from the tick schedule: the simulation does not depend on the audio. A dedicated server has none, and the ticks a client predicts may run again. A frame system plays the sounds of what the ticks did, from the state they left.

In each group, and outside of the groups, the mixer plays at most 128 sounds the same everywhere and 128 sounds placed in the world at a time: beyond that, a sound does not play, and a warning is logged. A game creates at most 127 groups.

## 4. Place a sound in the world

A sound placed in the world is heard from the listener: louder when it is near, and in the left or the right ear when it is on the left or the right of the screen.

- `at(position)` plays the sound at a `WorldPos`, such as an explosion.
- `on(entity)` plays it at the `Position` of an entity (see [`spatial.md`](spatial.md)), and follows it as it moves, such as the engine of a vehicle. The sound stops once the entity is despawned or loses its `Position`, and does not start if it has none when its asset is loaded.

The listener is an entity that has a `Position`, such as the character of the player, or the entity the camera follows:

```rust
setup.audio.set_listener(Some(hero));
```

While no listener is set, or while it has no `Position`, the listener stays where it was last, at the origin of the world at first. The listener and the sounds that follow entities are placed where the frame draws them, between their two last ticks (see [`engine.md`](engine.md)).

The listener hears from `LISTENER_HEIGHT` above its entity, 1 tile, looking down at the ground like the camera: its ears along the horizontal of the screen, the top of its head towards the top of the screen. The sounds of the ground are thus in front of it, whether they are up or down the screen.

A sound is not lowered by its distance within `near` tiles of where the listener hears from, then fades down to silence at `far` tiles, both measured in three dimensions. `distances(near, far)` changes them for one play; `DEFAULT_NEAR_DISTANCE` and `DEFAULT_FAR_DISTANCE` give the defaults, 2 and 30 tiles. A `near` below `LISTENER_HEIGHT` lowers the sounds of the listener's own entity.

The side of the screen a sound is on splits it between the ears. A sound on the right of the screen is heard in the right ear mostly; a sound in the middle of the screen, such as one on the listener's entity or straight up or down the screen from it, is heard the same in both ears, at about 0.75 of its volume each (−2.5 dB), as a centred sound is in a stereo mix. A sound up the screen and one down the screen at the same distance are heard alike.

## 5. When the audio is updated

The engine updates the audio once per frame, after the frame schedule and before the draw (see [`engine.md`](engine.md)): it starts the sounds played since the previous frame whose assets are loaded, moves the listener and the sounds that follow entities, stops those whose entity is gone, and forgets the sounds that are over. A sound played by a system of the frame schedule thus starts in the same frame.

A game that uses `fresnel_audio` without the engine registers the loaders, makes an `Audio`, and calls `update` once per frame, after `assets.update()`, with the time of the frame and how far it is between two ticks:

```rust
assets.register_loader(SoundLoader);
assets.register_loader(StreamedSoundLoader);
let mut audio = Audio::new(AudioConfig::default());
// Each frame:
audio.update(&world, &assets, delta, alpha);
```

## 6. Play without an audio device

`AudioConfig::output` chooses where the mix goes:

| Output             | Use                                                                                         |
|--------------------|---------------------------------------------------------------------------------------------|
| `Device` (default) | The default audio device of the system                                                      |
| `Silent`           | Nowhere: the sounds advance at the pace of the game, by steps of 16 ms, and are never heard |

When the device cannot be opened, such as on a machine without one, a warning is logged and the audio is silent: the game runs the same. `is_silent()` tells whether it is. `Audio::silent()` makes a silent audio directly, for the tests.

On Linux, the device is read through ALSA, whose headers the build needs: `libasound2-dev`, already listed among those of SDL3 (see [`platform.md`](platform.md)).

## 7. See the audio in Tracy

When profiling is enabled (see [`profile.md`](profile.md)), each frame shows an `audio update` zone, the update of the audio. The loads of the sounds show up as those of any asset: the decode of a `Sound` as an `asset decode` zone. kira mixes on a thread of its own, which Tracy does not show.

## 8. Test the crate

```
cargo test -p fresnel_audio
```

The tests need no audio device: they play on the silent output, which advances the sounds as a device would. They write WAV files to a temporary folder, and load them through the assets, as sounds and as streamed sounds, valid and not. They check that a sound plays once and stops after its duration, that a looped sound plays until it is stopped, that a sound waits for its asset and never plays if it fails, that a stopped identifier never names another sound, the groups and their volumes, a sound placed at a point, and a sound on an entity, which stops once the entity is despawned and never plays without a position. Others check the axes of the listener, and, with the model of the ears of kira, that the right of the screen is heard in the right ear, a sound on the listener's entity in both ears near its full volume, and the sounds up and down the screen alike; and the volumes in decibels.

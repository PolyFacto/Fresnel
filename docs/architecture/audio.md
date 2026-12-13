# Audio

> Crate `fresnel_audio`. Decisions: [ADR 0062](../decisions/0062-audio-output-mixer-and-voices.md),
> [ADR 0063](../decisions/0063-sounds-in-the-world.md).

## Goals

- **Spatial audio**: sounds are positioned in the world; volume, panning and filtering depend on the listener.
- **User-defined buses**: the game defines its own mixer buses (e.g. `Master`, `Music`, `SFX`, `Voice`, `Ambience`,
  `UI`), each with its own volume, so players can adjust them from the options menu.
- **Volume-driven effects**: reverb and filtering through the [volume system](volumes.md) (caves, muffled rooms).
- **Never a click**: a slow frame of the game, a device unplugged or many sounds at once never break the sound.

## In a game

`fresnel_audio::add_audio(&mut app, &VirtualPath::new("audio/mixer.ron")?)` adds, to the presentation only (a
headless run never calls it):

- the `Audio` resource, playing through the system's default output device;
- `Assets<Sound>` and `Assets<StreamedSound>`, which the game loads its sounds into, reloaded when their files
  change;
- the mixer's settings, applied when they load and each time they reload.

A presentation system then plays sounds:

```rust
fn ring(mut audio: ResMut<Audio>, sounds: Res<Assets<Sound>>, bells: Res<Bells>) {
    if let Some(bell) = sounds.get(bells.small) {
        audio.play(bell, &PlaySettings { volume: 0.8, ..PlaySettings::new("SFX") });
    }
}
```

`play` (and `play_streamed`) returns a `Voice`, or `None` when the voice limit refuses it. A voice changes while it
plays: `set_volume`, `set_pitch` (each over a time), `stop` (with a fade out). Once over, a voice names nothing,
and what is asked of it does nothing. Out-of-range values are brought into range: a negative volume is silence,
the pitch is clamped to 1/8–8.

## The mixer's settings

`audio/mixer.ron`, by convention:

```ron
Mixer(
    voice_limit: 48,
    buses: [
        (name: "Master"),
        (name: "Music", parent: "Master", volume: 0.8),
        (name: "SFX", parent: "Master"),
        (name: "Ambience", parent: "Master", volume: 0.6),
        (name: "UI", parent: "Master"),
    ],
)
```

- The buses form a tree: each flows into its `parent`; the one without a parent goes to the speakers. At most 32.
- `volume` is the game's balance, an amplitude (1 as recorded, 0.5 is -6 dB). The player's volume and mute
  (`Audio::set_bus_volume`, `set_bus_muted`), from the options menu, multiply it, and are kept by bus name when the
  file reloads.
- `voice_limit`, from 1 to 128: how many voices play at once.
- A sound played on a bus the mixer does not have plays on the root, with a warning. Until the file loads (or if it
  never does), the mixer has one bus, `Master`, and 32 voices.

## Voices and priorities

Each sound playing is a voice, with a priority (0–255, 128 by default). When the limit is reached, a new voice cuts
the voice of lowest priority (then the quietest, then the oldest) with a 10 ms fade, unless every voice playing
matters more than the new one, which is then not played. Music and voices the player must hear go high; a crowd's
footsteps low. Voices fading out after a stop or a cut are no longer counted. A sound placed in the world counts at
the volume it is heard at: among voices that matter as much, the farthest is cut first.

## Sounds in the world

A sound plays from a `Place`, and fades with its distance to the `Listener` as its `Attenuation` says:

```rust
audio.set_listener(Listener { position: camera.target, right: camera_right }); // each frame
audio.play(roll, &PlaySettings {
    place: Place::Following { entity: ball, from: ball_position },
    attenuation: Attenuation { near_m: 3.0, far_m: 30.0 },
    looping: true,
    ..PlaySettings::new("SFX")
});
```

- `Place::Everywhere` (the default): the same wherever the listener stands, in both ears: music, the interface.
  `Place::At(point)`: a point of the world. `Place::Following { entity, from }`: an entity, followed where the frame
  draws it (its interpolated `Position`) while the sound plays; it stays where the entity last stood once the
  entity is gone.
- The **listener** is placed by the game, once per frame: in a game seen from far above, the point of the ground the
  camera looks at and the camera's right, so that what is on the right of the screen is heard on the right; or the
  character the player follows. One listener.
- **Attenuation**: full volume within `near_m`, silence from `far_m`, and between them falling inversely to the
  distance, as real sounds do (2 m and 40 m by default). The sound's own volume (`set_volume`) multiplies it.
- **Pan**: the side of the listener's right the sound is on, gradual within `near_m` so that a sound passing the
  listener moves across rather than jumping; at most 0.8, so that a sound fully on one side still reaches the other
  ear at a fifth (sounds in one ear only tire players in headphones).
- Each frame, after the presentation's systems (call `add_audio` after adding them), the placed voices are heard
  again; only those heard audibly differently are sent to the mixer, gliding there over the frame's duration.

The simulation never plays sounds: it sends events (`BallEvents`, `TriggerEvents`, the game's own as tick events,
[app.md](app.md#tick-events)), which the presentation reads with `of_frame()`, every tick's once, and plays. A
headless run has no audio and nothing to do.

### From Luau

The presentation's scripts have the `audio` library ([scripting.md](scripting.md#libraries)); the simulation's do
not:

```lua
audio.load("sounds/roll.wav") -- in `start`: plays at once when first asked for
local voice = audio.play("sounds/roll.wav", { at = ball, looping = true, bus = "SFX", near_m = 3, far_m = 30 })
audio.set_volume(voice, 0.5, 0.05) -- over 0.05 s
audio.set_pitch(voice, 1.2, 0.05)
audio.stop(voice, 0.15) -- faded out over 0.15 s
```

| `audio.` | Does |
|---|---|
| `load(path)` | Starts loading a sound of the content |
| `play(path, options?)` | Plays it: its `Voice`, or nil while it loads or when every voice playing matters more |
| `set_volume(voice, volume, secs?)`, `set_pitch(voice, pitch, secs?)` | Moves its own volume or its pitch, over `secs` |
| `stop(voice, secs?)` | Fades it out over `secs`, then ends it |
| `is_playing(voice)` | Whether it is still heard (not cut, not over) |

Options: `bus` (the root if left out), `volume`, `pitch`, `looping`, `priority` (0–255), `fade_in_secs`, `at` (an
entity, followed, or a point), `near_m`, `far_m`. A misspelt option stops the script at its line.

## Sounds

| Type | Files | Decoded | For |
|---|---|---|---|
| `Sound` | WAV (8/16/24/32-bit integers, 32-bit floats), Ogg Vorbis | When it loads | Most sounds: impacts, footsteps, UI |
| `StreamedSound` | Ogg Vorbis | While it plays, about 0.7 s ahead | Music, long ambiences |

Mono or stereo, any sample rate: the mixer converts to the device's rate. The format is told by the file's first
bytes. A reloaded sound is used by the voices started after; those playing finish with the version they started
with. Costs: 4 bytes per sample decoded (23 MB per minute of stereo at 48 kHz); streaming keeps the compressed file
(about twenty times smaller) and costs 0.2 % of a core while it plays (ADR 0062's measures).

`encode_wav` writes a `SoundData` as a WAV file, for sounds made by code (tests, demos, tools).

## Threads

```text
game (presentation)          audio thread (cpal's callback)          device thread
  Audio ──commands──────────▶  Mixer: voices → buses → output ──▶ device
    │   (lock-free queue)        ▲                                  ▲
    │                            │ streamed frames                  │ opens, reopens
    └──── new streams ──────────────────────────────────────▶ decodes ahead (10 ms)
```

- The **game** never waits: commands go into a fixed queue (1 024), voices are allocated on its side at once.
- The **audio thread** never allocates, frees memory or locks. Memory it reads is kept by the game until it is done
  with it; ended voices are told through one atomic per voice slot.
- The **device thread** opens the default device at its own rate and format, opens it again when it stops playing
  or the default changes (headphones plugged in or out, checked every second), and decodes streams. With no device,
  it mixes silently in real time, so that sounds end on time, and keeps looking every second.

## Mixing

Stereo, in chunks of 256 frames: each voice is read at its pitch through a cubic Hermite interpolation and added into
its bus at its volume; each bus flows into its parent at its gain, children first; the root is clipped to [-1, 1] and
written to the device (both ears averaged on a mono device; silence on channels past the first two). Every change of
volume, pitch or gain is ramped over at least 5 ms.

## Profiling

| Name | Kind | Meaning |
|---|---|---|
| `audio.voices` | counter | Voices playing |
| `audio.mixer_load_permille` | counter | Time spent mixing, in thousandths of the time the mix plays |
| `audio.voices_cut` | counter | Voices cut by the limit for new ones |
| `audio.voices_refused` | counter | Voices refused by the limit |
| `audio.late_buffers` | counter | Device buffers mixed slower than they play, or reported late by the device |
| `audio.starved_frames` | counter | Frames of silence of streams whose decoding is behind |
| `audio.update` | zone | The game catching up with the audio thread, once per frame |
| `audio.stream` | zone | Decoding streams, on the device thread |

## Verification

- The mixer is tested offline (`Audio::with_offline_output`): what comes out of the speakers for volumes, buses,
  mutes, fades, pitches, the voice limit, reloads and streams. CI machines have no sound card.
- `tests/no_allocation.rs` counts the allocator's calls while mixing every kind of voice and command: none
  (`fresnel_core::allocation_count`, the counting allocator the volumes' test shares).
- The lock-free queue is model-checked by `loom` (`RUSTFLAGS="--cfg loom" cargo test -p fresnel_audio --lib
  --release loom_tests`) and run under Miri (`cargo +nightly miri test -p fresnel_audio --lib queue::`) in CI's
  Concurrency job.
- Benchmarks: `cargo bench -p fresnel_audio --bench mix`.
- Placing is tested offline too: a sound fading with its distance and heard on its side, following an entity,
  the farthest cut first; the `audio` library from a script.
- Demos: `cargo run -p fresnel_platform --example audio --features dev,profiling` (buses, voices, streams), and the
  mini golf hole, `--example minigolf_kit` (sounds in the world: the ball's roll, impacts, the cup; B drops a rain
  of balls beyond the voice limit); `--example minigolf_hole` plays the same sounds on a whole hole.

## Still to come

- **Distance filtering, occlusion, Doppler**: with a game that needs them, through the effects on buses.
- **Effects on buses** (reverb, filters), driven by volumes.
- Bus definitions edited in the editor, exposed to Luau and to the game UI.
- Adaptive music ([open questions](../open-questions.md)).

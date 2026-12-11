# 0062 — Audio v1: three threads and a lock-free queue, buses as data, voices by priority, music streamed

- **Status**: Accepted
- **Date**: 2026-12-11

## Context
[Issue #119](https://github.com/PolyFacto/Fresnel/issues/119) gives the engine its sound: an output device, a mixer
whose buses the game defines, voices played, changed and faded while they play, sounds read from the content and
reloaded. The first game, a mini golf ([ADR 0055](0055-first-game-mini-golf-in-the-dark.md)), needs rolling and
impact sounds driven by the ball and a music (#120 builds on this); later games need thousands of enemies whose
sounds must not drown the important ones.

Audio has a constraint no other system has: the device asks for a buffer every few milliseconds, on its own
thread, and a buffer late is heard as a click. That thread must never wait, for a lock, the allocator or the game.
The dependency policy ([ADR 0003](0003-dependency-policy.md)) already settles the edges: `cpal` for the device,
`lewton` for Ogg Vorbis, an in-house WAV parser and in-house mixing.

## Decision
- **Three threads.** The game calls `Audio` (a resource of the presentation, `add_audio`), which sends commands
  through an in-house lock-free queue (one producer, one consumer, a fixed ring) to the **audio thread**, the one
  `cpal` calls for each buffer of the device: it applies the commands, mixes, and writes the buffer. A **device
  thread** opens the default device, opens it again when it is lost or the default changes (polled every second,
  and reported by `cpal`'s errors; on Windows `cpal` does not follow the default device itself), and decodes the
  streamed sounds ahead of their voices every 10 ms. The game never waits for either.
- **The audio thread never allocates, frees or locks.** Everything it reads that owns memory (a sound's frames, a
  stream's queue) is also kept by the game, which frees it only once nothing else holds it; the voices that ended are
  told through one atomic per voice slot, not a queue that could fill. Buffers (32 buses, chunks of 256 frames) are
  allocated once. The mixer sits behind a mutex that only the device's callback takes (`try_lock`, silence if
  busy), and the device thread only while no device plays: never contended. A test counts the allocator's calls
  while mixing every kind of voice and command: none.
- **Buses are data**: `audio/mixer.ron` lists the buses (a tree, one root going to the speakers, at most 32), each
  with the game's balance (`volume`), and the voice limit. It reloads while the game runs: voices of a bus that is
  gone move to the root. The player's volume and mute (the options menu) multiply the game's balance and are kept
  by bus name across reloads. Volumes are amplitudes; every change of volume, pitch or gain is ramped over at least
  5 ms, so that nothing clicks.
- **Voices by priority**: a voice is a slot and a generation (`Voice`), naming nothing once over, like an entity.
  The game holds a mirror of the slots, so playing returns a voice at once. Beyond the voice limit (at most 128),
  the voice of lowest priority is cut (then the quietest, then the oldest) with a 10 ms fade, in a slot of its own
  (twice as many slots as the limit), unless every voice playing matters more: the new one is then refused.
- **Mixing**: stereo, at the device's own rate and format; each voice read through a cubic Hermite interpolation,
  at its pitch times its sound's rate over the output's; the root clipped to [-1, 1]. Mono sounds play the same in
  both ears; a mono device gets both ears averaged.
- **Decoded or streamed, by type**: a `Sound` (WAV or Ogg) is decoded when it loads; a `StreamedSound` (Ogg) stays
  compressed and is decoded while it plays, into a 32 768-frame queue (0.7 s at 48 kHz) its voice reads. The game
  chooses per sound by the type it loads. Measured (`cargo bench -p fresnel_audio --bench mix`, Intel Core i9-9900K):

  | Benchmark | Time | Meaning |
  |---|---|---|
  | `mix/voices/1` | 5.0 µs | a 10 ms buffer of 1 voice: 0.05 % of a core |
  | `mix/voices/16` | 65 µs | about 4 µs per voice per 10 ms buffer |
  | `mix/voices/128` | 519 µs | the most voices: 5 % of a core |
  | `mix/decode_vorbis` | 8.9 ms | 4 s of stereo Vorbis decoded whole: 2.2 ms per second of sound |
  | `mix/streamed_voice` | 27 µs | a streamed voice per 10 ms, decoding included: 0.3 % of a core |

  Decoding ahead costs 2.2 ms of loading and 384 KB per second of stereo; streaming costs 0.2 % of a core while it
  plays. Short sounds are decoded (no cost while playing, no decoder per voice); music is streamed (a 3-minute music
  takes 3 MB instead of 69 MB, and loads at once).
- **No device is not an error**: the device thread mixes silently in real time, so sounds play and end on time, and
  opens a device as soon as one appears.
- **Measured**: counters `audio.voices`, `audio.mixer_load_permille` (time mixing over time played),
  `audio.voices_cut`, `audio.voices_refused`, `audio.late_buffers`, `audio.starved_frames`; zones `audio.update` and
  `audio.stream` ([ADR 0015](0015-profiling-and-metrics.md)). The audio thread only touches atomics: the game
  reports them once per frame.

## Consequences
- A frame of the game taking long never breaks the sound, and the headset can be unplugged during play.
- Commands reach the audio thread within one buffer (10 ms on most devices); the game never learns when exactly.
  A queue of 1 024 commands full drops the newest, with a warning: never reached by a game.
- The lock-free queue is `unsafe` code: model-checked by `loom` and run under Miri in CI, like the job system.
- Linux builds need ALSA's development library (`libasound2-dev`); PipeWire and PulseAudio serve ALSA clients.
- Spatial audio (#120) adds a pan and an attenuation per voice to this mixer; effects on buses (reverb, filters for
  [volumes](../architecture/volumes.md)) add a chain per bus. Neither changes the threads.
- `cpal`'s callback thread gets its priority from the system (raised on Windows): `cpal`'s `realtime` feature is
  not used.

## Rejected alternatives
- **Mixing on the game's thread**, the device reading a ring of mixed frames: every hitch of a frame would starve
  the device, or force a long, laggy buffer.
- **A mutex between the game and the audio thread**: the game holding it during a long frame stalls the device.
- **Sending finished sounds back through a queue** to be freed by the game: the queue can fill when many voices are
  cut in a frame; one atomic per slot and memory kept by the game cannot.
- **Decoding every sound ahead**: a few minutes of music take tens of megabytes. **Streaming every sound**: a
  decoder per voice for short impacts, and a start delayed by the device thread.
- **Linear interpolation**: dulls the high frequencies at the pitches #120 plays the ball's roll at; Hermite costs
  a few operations more per frame.
- **Streaming from disk**: the compressed file is small enough to hold, and the virtual file system reads files
  whole; holding it avoids disk access on the device thread.
- **An external audio engine** (`kira`, `rodio`, FMOD): excluded by [ADR 0003](0003-dependency-policy.md), and
  none gives the control over voices and buses #120 and later games need, without allocations on the audio thread.

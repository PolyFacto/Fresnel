# 0063 — Sounds in the world: placed voices heard from a listener, tick events for the presentation, script libraries

- **Status**: Accepted
- **Date**: 2026-12-11

## Context
[Issue #120](https://github.com/PolyFacto/Fresnel/issues/120) puts the sounds of [ADR 0062](0062-audio-output-mixer-and-voices.md)
in the world: a sound at an entity follows it, fades with its distance and is heard on its side; the ball's roll
follows its speed and its surface; impacts are as loud as the hit; the simulation's events trigger sounds, from
Rust systems and from Luau, while a headless run never needs audio; many impacts at once stay clean.

Three things were missing:
- the **mixer** had no pan, and no notion of where a voice is;
- the simulation's **events** (`BallEvents`, `TriggerEvents`) lived one tick: a presentation running once per frame
  missed those of every tick but the last when a frame ran several, and saw them again when a frame ran none;
- **Luau** reached components and events, but no engine service such as audio, and the simulation must not reach
  audio at all ([ADR 0060](0060-script-api.md)).

## Decision
- **Placed voices.** `PlaySettings` gains a `place` (`Place::Everywhere`, `At(point)`, `Following { entity, from }`)
  and an `attenuation` (`near_m`, `far_m`). The game places one `Listener` (a position and a right direction): in an
  isometric game, the point of the ground the camera looks at and the camera's right, since the camera itself is far
  above the action. Each frame, after the presentation's systems, `audio.place_voices` moves the voices following
  entities to where the frame draws them (the interpolated `Position`), and sends each placed voice's volume heard
  and pan to the mixer, **only when they changed audibly** (by 0.001): a still scene sends nothing. The game side
  computes it all; the mixer only gains a pan per voice, ramped like every other value.
- **The law**: full volume within `near_m`, silence from `far_m`, and between them `near/d` (sound falls inversely
  to the distance) rescaled to reach 0 at `far_m`; 2 m and 40 m by default. The pan is the side of the listener's
  right the sound is on, gradual within `near_m`, and stops at 0.8: a sound fully on one side still reaches the
  other ear at a fifth (balance law, no constant power: what plays in the center is as loud as before).
- **The voice limit ranks placed voices by their volume heard**, so that among voices of the same priority, the
  farthest is cut first.
- **Tick events** (`fresnel_app::TickEvents<E>`, `App::add_tick_events`): a resource that the simulation sends events
  into, which keeps every tick's events **until the next presentation has run**. The simulation reads the running
  tick's (`current`), the presentation every tick's since the previous frame (`of_frame`): each once, none missed.
  A headless run (no presentation) keeps only the running tick's: nothing grows. A tick run again (rollback, later)
  drops what its first run sent. `BallEvents` and `TriggerEvents` become tick events; the scripts' event delivery
  reads them from either side through the same calls.
- **Script libraries** (`fresnel_script::Library`, `register_library::<Side>`): a table of functions a crate gives to
  the scripts of one side, typed in the definitions file like components, called with the world lent. Arguments
  are plain values (numbers, strings, entities, vectors) and a last table of named options, whose names are checked
  (a misspelt option stops the script at its line). `fresnel_audio` registers `audio` for the presentation:
  `load`, `play(path, options)`, `set_volume`, `set_pitch`, `stop`, `is_playing`. `fresnel_audio` depends on
  `fresnel_script` for it, as `fresnel_physics` does for its components.
- **The ball tells its ground**: `Ball::ground()` (and `Ball.ground` in Luau) is the surface the ball rolls on, `None`
  in the air: the roll's sound changes with the surface and stops between bounces.

## Consequences
- Sound design is presentation data: a game's script turns events and the ball's motion into sounds, reloaded while
  the game runs; the simulation, its determinism and a server never know sounds exist.
- One listener: split screen would need one mix per player, not planned (the targets are single-player).
- Each voice pays its pan in the mixer: 6 % more per voice (`mix/voices/128`: 520 → 555 µs per 10 ms buffer,
  Intel Core i9-9900K), still 5.5 % of a core at the most voices.
- Placing voices costs the game a pass over the placed voices per frame and a query of the followed entities'
  positions; nothing allocates once the frame's buffers have grown.
- No filtering with distance, no Doppler, no occlusion: added when a game needs them, through the bus effects
  ADR 0062 leaves to come.
- Systems written before read `BallEvents::current()` instead of iterating the resource.

## Rejected alternatives
- **Panning on the audio thread from positions sent each frame**: moves game state (entities, listener) into the
  mixer, and sends commands for every voice every frame instead of only the changed ones.
- **Constant-power pan**: louder in the center than at the sides; in a game seen from above, where most sounds sit
  near the middle, a balance law keeps the mix as the sounds were designed.
- **Events cleared at each tick, the presentation reading only the last**: impacts lost whenever a frame runs two
  ticks (a 30 Hz display at 60 ticks per second), and played twice when a frame runs none.
- **An event queue the presentation drains**: grows forever in a headless run that has no presentation.
- **Sounds played by the simulation's scripts**: breaks the split of [ADR 0060](0060-script-api.md) (the simulation
  is the same with or without a window) and replays sounds on a rollback.
- **Audio exposed to Luau as components** (a `Voice` component on entities): sounds are fire-and-forget far more often
  than they belong to an entity; a library keeps both possible.

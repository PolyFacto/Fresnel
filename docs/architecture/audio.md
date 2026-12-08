# Audio

## Goals

- **Spatial audio**: sounds are positioned in the world; volume, panning and filtering depend on the listener.
- **User-defined buses**: the game defines its own mixer buses in the engine/editor (e.g. `Master`, `Music`, `SFX`,
  `Voice`, `Ambience`, `UI`), each with its own volume, so players can adjust them from the options menu.
- **Volume-driven effects**: reverb and filtering through the [volume system](volumes.md) (caves, muffled rooms).

## Design (proposal)

- **Mixer graph**: buses form a tree (`SFX` → `Master`); each bus has a volume, mute, and an effect chain.
- **Voices**: every playing sound is routed to a bus; voice limiting and priorities (crucial with thousands of enemies).
- **Spatialization**: distance attenuation curves, stereo panning relative to the listener; listener position configurable
  (camera ground point or player) because isometric cameras are far from the action.
- **Mixing and effects in-house**; audio device output through `cpal`, Ogg Vorbis decoding through `lewton`, in-house WAV parser.
- Bus definitions are data (editable in the editor), exposed to Luau and to the game UI.

## Open points

- Streaming for music, adaptive music.

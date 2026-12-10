# Vision

## The studio

**Petit Phare Games** is an independent game studio, run by a single person for now.
The founder owns the vision and art direction and produces the 3D art in Blender.
The engine code is written by Claude.

## The engine

**Fresnel**, named after the lens that makes lighthouses shine. A proprietary engine built to:

- **ship games on Steam** (Windows x64 and Linux), playable from modest PCs to the **Steam Deck** (Verified-ready),
  with a high-end look on powerful machines;
- deliver **stylish 2.5D rendering**: HD sprites (no pixel art) lit like 3D;
- support a **dark fantasy** mood: deep darkness, intense points of light, believable materials.

## Target games

Genres of interest: hack'n'slash, Vampire Survivors-likes, dark fantasy (Dark Souls, Elden Ring), RPG, survival, management.

The engine must stay general enough for these genres and for projections other than isometric
(e.g. top-down for an Asteroids-like).

## Guiding principle

**The engine grows out of a real game.** Every feature answers a concrete need of a game in progress.

## The first game

A **mini golf played in the dark** ([ADR 0055](decisions/0055-first-game-mini-golf-in-the-dark.md)): isometric with
a fixed camera, the ball glowing in dark courses and torches to light, holes assembled from a modular kit of pieces
made in Blender, single player. Small on purpose: its first goal is to learn how to ship a game on Steam.

## Visual ambitions

- Dynamic PBR lighting in deferred, shadows, HDR bloom
- Reflections (metal, wet floors, water)
- Volume-driven post-processing
- **Global illumination with radiance cascades**, the technique created for Path of Exile 2 (dedicated milestone)

# 0055 — First game: a mini golf in the dark

- **Status**: Accepted
- **Date**: 2026-12-10

## Context
The roadmap requires the first game to be chosen before M6 starts: from M6 on, the game drives the engine's
priorities ([roadmap.md](../roadmap.md#rule)). The proposal on record was a Vampire Survivors-like in dark fantasy,
isometric: the engine is built for it (thousands of enemies, measured since M1), but it still means enemies, combat,
character animations, progression and balancing, a large amount of art and design for a studio of one person.

The founder wants a much smaller first game. Its first purpose is to learn how to **ship** a game on Steam: menus,
saves, options, the store page, builds, the Steam Deck. All of that is reused by every game after it.

## Decision
The first game is a **mini golf played in the dark**:

- **Isometric, fixed camera.** Sprites are pre-rendered from one angle ([ADR 0004](0004-pre-rendered-2-5d-sprites.md)):
  the camera never turns, and every hole is designed to be read from that view. The lighting (normals, shadows) is
  what makes slopes readable.
- **Light as a mechanic.** The courses are dark; the ball glows and lights its surroundings, and the player lights
  torches along the way. The engine's strength (dynamic lights in deep darkness, [vision.md](../vision.md)) is the
  game's hook, and it sets it apart in a genre crowded with daylight 3D games.
- **Courses assembled from a modular kit**: reusable pieces (straight, turn, slope, ramp, cup, borders,
  obstacles) modeled in Blender, rendered in four directions so that a piece can be turned by 90°, each carrying
  its collision geometry. Holes are assembled from them, in scene files first, in the editor once M7 lands.
- **Single player.** No local or online multiplayer at launch.
- The game lives in its **own private repository**; the engine's demos use a test kit made of primitives, as the
  test scene does ([asset-pipeline.md](../asset-pipeline.md#the-test-scene)).

M6 becomes "one playable hole in the dark": Luau scripting, collisions v1 shaped by the ball (a sphere against
static triangle meshes), aiming with the mouse and the stick, audio v1 ([milestone M6](https://github.com/PolyFacto/Fresnel/milestone/6)).

## Consequences
- **Physics becomes the heart of the game.** The ball's feel (rolling, bouncing, slopes, coming to rest) decides
  whether the game is good, so collisions v1 start with a 3D sphere against triangle meshes, deterministic, instead
  of the ground-plane shapes planned for crowds ([physics.md](../architecture/physics.md)). Capsules for characters
  and crowds of circles come later, with the game that needs them.
- **A new step in the asset pipeline**: collision geometry exported from Blender next to each sprite. Every later
  game reuses it (walls, floors, ramps).
- **Little art per hole**: the kit is made once, the holes reuse it. The editor (M7) becomes the tool that builds
  courses.
- **What the game does not drive**: thousands of entities, AI, combat, character animation. Those are already
  measured (M1) or wait for a later game.
- **Ahead of the shipping work**: the game UI, text and localization, saves, Steam integration, now ordered by this
  game after M7.
- **Market**: solo mini golf sells less than its multiplayer kind; the game relies on its look and its light
  mechanic. Local multiplayer stays cheap to add later (turns on one machine) if the game calls for it.

## Rejected alternatives
- **Vampire Survivors-like in dark fantasy**: suits the engine best, but too large for a first game made alone.
- **Hack'n'slash, action dark fantasy**: larger still (animations, combat feel, level design).
- **Holes modeled whole in Blender**: freer, but each hole would be a new piece of art and its own collision; the
  kit costs less for every hole after the first.
- **Multiplayer at launch**: the main selling point of the genre, but local play adds menus and turns, online play
  adds networking and Steam matchmaking, months of work before the first release.

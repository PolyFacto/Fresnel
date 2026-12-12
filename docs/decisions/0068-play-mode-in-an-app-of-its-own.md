# 0068 — Play mode: the game played in an app of its own, the edited app set aside

- **Status**: Accepted
- **Date**: 2026-12-12

## Context
Play ([issue #144](https://github.com/PolyFacto/Fresnel/issues/144)) tests the scene at once from the editor: the
scene as edited, unsaved changes included, runs as the game does (its simulation, its scripts, its camera, its
input, its sounds) in the scene view; Stop puts the scene back exactly as it was before Play; pause, one tick
forward and slow motion show the physics and the rules at work. [ADR 0065](0065-editor-architecture.md) made the
editor a library each game builds its own binary with, so the editor can run the game's Rust, and left open how the
editor's host and the game's systems share the app. Edit mode runs none of the game's systems.

Three facts shape the answer:
- A game sets itself up in code: its systems, its scripts, its input bindings, its resources, entities spawned
  outside scenes (the hole's ball, aim and scorecard). Systems cannot be taken out of a schedule, nor a game's
  resources told apart from the editor's: nothing short of a new app undoes what a game sets up.
- The windowed runner (`fresnel_platform`) runs one app: it reports the window's input to it, sizes its
  `WindowState` to the window, and gives its frames the real time.
- The renderer keeps copies of the world's assets by handle (textures on the GPU). Another world's handles name
  other assets.

## Decision
- **The game plays in an app of its own.** The game's editor binary gives the editor how to make the game
  (`EditorSettings::game`, a `MakeGame`: the app as the game's binary makes it, without its first scene). Play saves
  the edited scene to text in memory (the scene writer, as Save does), makes the game, spawns the scene from that
  text in it, and puts the game's app in place of the edited one, which is set aside untouched. Stop drops the game's
  app and puts the edited one back. A game splits its setup the same way: one function makes its app, its binary
  spawns its first scene in it and runs it (the hole's `game.rs`).
- **The host may replace the app.** `Host::render` receives the app the runner runs and may put another in its
  place. Before each frame, the runner gives whatever app it holds what it gives a game's (the renderer's
  presentation systems, `WindowState`, `FramePacing`, `LastFrameProfile`), each only if missing or changed.
- **The game shows in a part of the window.** `Host::game_area` says where (the scene view, in physical pixels): the
  game's `WindowState` has its size and the cursor is measured from its corner, so a game drawn in the scene view
  aims and pans as in its own window. The whole window by default.
- **The host sets the game's time.** `Host::game_time` turns the real time of a frame into the game's: none while
  paused, one tick for a step, the real time slowed down to ×1/2, ×1/4 or ×1/8. The real time by default. The
  frame the game was made in runs no time: it lasted as long as making the game.
- **Asset stores have an identity.** `Assets::id` names the store; the renderer's copies start over when the store
  they follow is another one. A world replaced by another, or a store a game replaces, never shows another store's
  textures.
- **Input**: while playing, the game follows the cursor wherever it goes and hears every button released; it hears
  presses and the wheel over the scene view where no menu or dialog covers it, and the keys unless a text field is
  typed in.
- **Sounds**: the game's own mixer plays them, under the editor's volume (the player's volume of the mixer's root
  bus, `Audio::root_bus`), muted while paused; low at first.
- **While playing**, the panels show the game's world: the played scene's entities in the list, their values live
  in the inspector, read-only; nothing is edited, opened or saved. What edits, saves or closes stops the game first.

## Consequences
- Play shows exactly how the game starts, since the same code makes it; Stop cannot leave a trace of the game in the
  edited scene, whose selection and history wait as they were.
- Each Play loads the game's content again from disk (the hole: 48 textures and the rest in about 30 ms), and the
  renderer copies its textures to the GPU again on Play and on Stop. A game with much more content will measure it.
- Games pay nothing: two defaulted methods of `Host`, a counter per asset store.
- The game runs in the editor's process: a game system that panics, or a frame that fails, closes the editor as it
  would close the game.
- The played scene does not reload when its file changes while playing (it was read from the editor's text); the
  scripts and the other assets do, as in the game. The edited app catches up with the file at Stop
  ([issue #154](https://github.com/PolyFacto/Fresnel/issues/154)).
- Entities a game spawns in code (the hole's ball) are not in the entity list, which lists the scene's
  ([issue #153](https://github.com/PolyFacto/Fresnel/issues/153)).

## Rejected alternatives
- **Playing in the edited app, restoring it on Stop**: systems cannot be removed, the game's resources and entities
  cannot be told from the editor's; Stop could not put the scene back exactly.
- **The game run by the editor's host beside the runner's app**: the runner reports input and the window's state
  to the app it runs; the host would copy them across every frame.
- **Moving the content's asset stores between the two apps** to skip reloading: which stores a game holds is the
  game's, a game replacing one would break it, and the game's hot reload would change the edited app's assets.
- **Running the game in another process** (as some engines do): slower to start, and the inspector could not read
  the game's world live.
- **An explicit call telling the renderer the world changed**, instead of store identities: one more thing a host
  must remember, and no help to a game replacing a store.

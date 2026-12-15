# Architecture decision records (ADR)

Each structural decision has a numbered record. A decision is never deleted: if it changes,
a new record **supersedes** it and the old one gets the status "Superseded by NNNN".

| # | Decision | Status |
|---|---|---|
| [0001](0001-rust.md) | Language: Rust | Accepted |
| [0002](0002-wgpu.md) | Rendering through wgpu | Accepted |
| [0003](0003-dependency-policy.md) | Dependency policy | Accepted (allowlist to be completed) |
| [0004](0004-pre-rendered-2-5d-sprites.md) | 2.5D through enriched pre-rendered sprites | Accepted |
| [0005](0005-deferred-pbr.md) | Deferred rendering + PBR | Accepted |
| [0006](0006-egui-editor-in-house-game-ui.md) | egui editor, in-house game UI | Accepted |
| [0007](0007-in-house-archetype-ecs.md) | In-house archetype ECS | Accepted |
| [0008](0008-platforms.md) | Platforms: Windows x64 and Linux | Accepted |
| [0009](0009-luau-scripting.md) | Luau scripting with hot reload | Accepted |
| [0010](0010-scene-format.md) | Scene format: RON source, cooked binary for release | Accepted |
| [0011](0011-hardware-targets.md) | Hardware and performance targets (GTX 1050 Ti, 60 FPS, Steam Deck Verified) | Accepted |
| [0012](0012-multiplayer-ready-architecture.md) | Multiplayer-ready architecture (server-authoritative, listen + dedicated) | Accepted |
| [0013](0013-modding-support.md) | Modding support | Accepted |
| [0014](0014-localization.md) | Localization: full Unicode, CJK included | Accepted |
| [0015](0015-profiling-and-metrics.md) | Profiling and in-game metrics | Accepted |
| [0016](0016-benchmark-tooling.md) | Benchmark tooling: criterion | Accepted |
| [0017](0017-job-system.md) | Job system: lock-free work stealing, scoped jobs, explicit pool | Accepted |
| [0018](0018-system-scheduling.md) | Systems and scheduling: access from parameter types, conflict order by addition, audited `unsafe` core | Accepted |
| [0019](0019-main-loop.md) | Main loop: integer fixed timestep, headless app, typed input and random streams | Accepted |
| [0020](0020-no-external-timeline-profiler-for-now.md) | No external timeline profiler (Tracy) for now | Accepted |
| [0021](0021-physics-crate-and-parallel-spatial-grid.md) | Physics crate created ahead of M6 with a spatial grid rebuilt in parallel; `par_map_into` gathers query items | Accepted |
| [0022](0022-math-gpu-uploads-async-helper.md) | Math through `glam` (re-exported by `fresnel_core`), GPU uploads through `bytemuck`, in-house `block_on` for wgpu futures | Accepted |
| [0023](0023-window-and-windowed-runner.md) | Window and windowed runner: `winit` 0.30, borderless fullscreen toggled by Alt+Enter, frames keep running while hidden | Accepted |
| [0024](0024-gpu-device-surface-and-frame-pacing.md) | GPU device and surface: Vulkan first and DX12 with FXC as fallback, renderer owned by the windowed runner, frame limiter before the frame | Accepted |
| [0025](0025-wgsl-shaders.md) | Shaders in WGSL, embedded in the binary and validated in CI | Accepted |
| [0026](0026-sprite-renderer.md) | Sprite renderer: engine `Position` keeping the previous tick, preparation as presentation systems, back-to-front order, batches as runs of a texture | Accepted; whole-pixel camera superseded by [0030](0030-smooth-camera-motion.md), textures resource by [0034](0034-asset-loading.md), draw order and batches by [0042](0042-gbuffer-pass.md) |
| [0027](0027-input-actions.md) | Input actions: an input schedule before each tick, presses counted per phase through phase hooks, physical keys, rebindable bindings | Accepted |
| [0028](0028-gamepads.md) | Gamepads: buttons named by their place, sticks as axis bindings, dead zone in the backend, gilrs in development builds | Accepted |
| [0029](0029-gpu-pass-timings.md) | GPU pass timings: timestamp queries around each pass, read back a few frames late without waiting, in their own list of the frame profile | Accepted |
| [0030](0030-smooth-camera-motion.md) | Smooth camera motion: no whole-pixel snapping, the target exactly at the center | Accepted |
| [0031](0031-profiling-overlay.md) | Profiling overlay: embedded ASCII bitmap font, drawn by the sprite pipeline in its own pass, toggled by F3 in profiled builds | Accepted |
| [0032](0032-image-decoding-file-watching-texture-compression.md) | Image decoding through `png`, file watching through `notify` in development builds, texture compression through `intel_tex_2` in the packing tool | Accepted |
| [0033](0033-layered-virtual-file-system.md) | Layered virtual file system: one spelling per path, exact case on every platform, layers indexed when mounted | Accepted |
| [0034](0034-asset-loading.md) | Asset loading: typed handles, one store per type, background loads on detached jobs | Accepted |
| [0035](0035-hot-reload.md) | Hot reload: the content as a world resource, a full rescan after each burst of changes, previous versions kept on failure | Accepted |
| [0036](0036-project-settings.md) | Project settings: one RON file next to the content, angles in degrees, unknown fields refused, missing ones defaulted with a warning | Accepted |
| [0037](0037-blender-sprite-rendering.md) | Blender sprite rendering: Cycles without edge blending, model conventions, PNG layers and a RON description as the contract | Accepted; edges inside the model smoothed by 0049 |
| [0038](0038-atlas-packing.md) | Atlas packing: one atlas per sprite, trimmed frames in a skyline layout shared by every layer, a RON description in `fresnel_assets` | Accepted; pages' formats superseded by 0041, gutters by 0048 |
| [0039](0039-animated-sprites.md) | Animated sprites: a component naming the animation, sheets derived from packed sprites, drawn through the sprite renderer, albedo only until the G-buffer | Accepted; albedo only superseded by [0042](0042-gbuffer-pass.md) |
| [0040](0040-scene-files.md) | Scene files: `.scene.ron`, entities by stable number, components by registered name, updated in place on reload | Accepted |
| [0041](0041-gpu-texture-compression.md) | GPU texture compression: BC7 colors, BC4 depth, octahedral RG8 normals, in `.ftex` files, no mipmaps | Accepted; mipmaps, empty pixels' fill and `.ftex` version superseded by 0048 |
| [0042](0042-gbuffer-pass.md) | G-buffer pass: four 32-bit color targets and a 32-bit float depth, per-pixel depth from the depth layer, opaque sprites batched by material | Accepted; unlit output superseded by [0043](0043-deferred-lighting-and-light-units.md) |
| [0043](0043-deferred-lighting-and-light-units.md) | Deferred lighting: physical light units, lights as components, a pre-exposed 32-bit light buffer | Accepted; every light at every pixel superseded by [0044](0044-tiled-light-culling.md), the clip by [0045](0045-tonemapping-and-dithering.md), the `Exposure` games set by [0080](0080-volumes-and-post-processing.md) |
| [0044](0044-tiled-light-culling.md) | Tiled light culling: 32-pixel tiles bounded by depth as exact view boxes, lists in the lights' order, the brightest kept beyond the limits | Accepted; the limits' resource superseded by [0051](0051-quality-presets.md) |
| [0045](0045-tonemapping-and-dithering.md) | Tonemapping: AgX as Blender shows it and ACES filmic, switchable; dithering before the 8-bit surface | Accepted |
| [0046](0046-physically-based-bloom.md) | Physically based bloom: a chain of half-size levels without a threshold, blended before tonemapping | Accepted; the resolution and the off switch superseded by [0051](0051-quality-presets.md), the intensity by [0080](0080-volumes-and-post-processing.md) |
| [0047](0047-anti-aliasing.md) | Anti-aliasing: SMAA 1x after tonemapping by default, FXAA for the Low preset; no specular anti-aliasing, no pixel snapping | Accepted; the default superseded by [0050](0050-temporal-anti-aliasing.md), the resource by [0051](0051-quality-presets.md) |
| [0048](0048-sprite-mipmaps.md) | Sprite mipmaps: three levels made by the packer, each layer filtered as what it means, trilinear sampling with a bias | Accepted |
| [0049](0049-supersampled-sprite-renders.md) | Supersampled sprite renders: frames rendered twice as large, reduced by the packer layer by layer | Accepted |
| [0050](0050-temporal-anti-aliasing.md) | Temporal anti-aliasing by default: jittered camera, motion in the G-buffer, history clipped to the neighborhood, before the bloom | Accepted |
| [0051](0051-quality-presets.md) | Quality presets: the player's settings in one resource (`RenderQuality`), apart from the scene's look; presets as values, custom profiles saved as RON; no HDR precision option | Accepted |
| [0052](0052-screen-space-shadows.md) | Screen-space shadows, each sprite's thickness from a back depth layer rendered by Blender; no 3D proxy shapes for now | Accepted; the placement in the lighting pass and the cost options superseded by [0053](0053-shadow-pass.md), what the camera does not see amended by [0054](0054-shadows-of-hidden-casters.md), no 3D proxy shapes superseded by [0061](0061-shadow-meshes.md) |
| [0053](0053-shadow-pass.md) | Shadows in a pass of their own: half resolution, conservative front and back, smoothed in time (history clamped to the neighbors' range) and space, read by the lighting; four channels shared by the sun and the point lights, the brightest where the camera looks; cost options in `RenderQuality` | Accepted; the channels for the whole screen and their fades superseded by [0083](0083-shadows-by-place.md) |
| [0054](0054-shadows-of-hidden-casters.md) | Shadows of hidden casters: one hidden layer (the nearest surface behind what the screen shows), peeled by drawing the sprites again at the shadows' resolution, read by the march only behind the scene; in every preset | Accepted |
| [0055](0055-first-game-mini-golf-in-the-dark.md) | First game: a mini golf in the dark, isometric with a fixed camera, light as a mechanic, holes assembled from a modular kit, single player | Accepted |
| [0056](0056-collisions-v1-rolling-sphere-and-blender-collision.md) | Collisions v1: a rigid sphere swept against the course's baked triangles, seams welded and internal edges inactive; collision from Blender (visible by default, `Decor` and `Collision` collections, surface from the material's name); `f32` determinism rules | Accepted; the static world's bake completed by [0058](0058-static-world-bake.md) (faces pressed together dropped) |
| [0057](0057-collision-file-and-turned-pieces.md) | Collision as a binary `collision.fcol` per model, surfaces by name, processed in Rust; `Turn` (0 to 3 quarter turns, `fresnel_app`) turns a piece's sprite and collision together | Accepted; the physics not depending on the app superseded by [0058](0058-static-world-bake.md) |
| [0058](0058-static-world-bake.md) | The static world's bake: faces covered by faces turned the other way dropped (pieces pressed together), `fresnel_physics` on top of `fresnel_app`, pieces baked in scene order | Accepted |
| [0059](0059-luau-integration.md) | Luau integration: one sandboxed VM per app with globals per script, endless loops stopped by a watchdog thread after 250 ms, scripts as assets, Luau's require-by-string over the content, `state` kept across reloads | Accepted; one VM per app and the provisional script shape superseded by [0060](0060-script-api.md) (one VM per side, `on_<name>` handlers) |
| [0060](0060-script-api.md) | Script API v1: entities as numbers, one global per component indexed by entity (views writing in place), components exposed by their crates, events as `on_<name>` handlers delivered next run, scripts attached to entities, a simulation VM and a presentation VM, input as a command, deterministic math, batched calls, generated type definitions; exclusive ECS systems, trigger zones | Accepted |
| [0061](0061-shadow-meshes.md) | Shadow meshes: what a static model renders and collides (not `Decor`, not `Collision`) casts through its mesh, exported with the sprite, into shadow maps (one for the directional light, a cube per point light, drawn again only when they change) read by the march; the rest in screen space; each surface casting once through a zero thickness | Accepted; the choice made per model by a pack setting whose default keeps this rule, the `Shadow` collection dropped, by [0073](0073-shadow-casting-setting.md) |
| [0062](0062-audio-output-mixer-and-voices.md) | Audio v1: game, audio and device threads joined by a lock-free queue, an audio thread that never allocates, frees or locks; buses as data (`audio/mixer.ron`) with the player's volumes kept by name; voices by priority beyond a voice limit; Hermite interpolation; sounds decoded ahead (`Sound`) or streamed (`StreamedSound`), as measured; silent mixing without a device | Accepted |
| [0063](0063-sounds-in-the-world.md) | Sounds in the world: voices placed at a point or following an entity, heard from one listener the game places (distance gain `near/d` rescaled to silence at `far_m`, balance pan at most 0.8), sent to the mixer only when heard differently; tick events kept until the presentation reads them; script libraries per side, `audio` for the presentation | Accepted |
| [0064](0064-screen-text-before-the-game-ui.md) | Screen text before the game UI: the profiling overlay's bitmap font and pass become the engine's HUD, in every build; a `ScreenText` resource of placed blocks (anchor, margin, size), drawn after the image and the debug lines, under the overlay, in `render.text`; temporary, until `fresnel_ui` | Accepted |
| [0065](0065-editor-architecture.md) | Editor architecture: `fresnel_editor` is a library each game runs in its own editor binary; the runner takes a `Host` (`run_hosted`) that sees window events first; egui drawn by an in-house painter in `fresnel_render` (`UiFrame`, `render_ui`), the scene view an offscreen image through the editor's own camera; fixed panels, no file dialog, always `dev`; edit mode runs no game | Accepted |
| [0066](0066-editor-selection-and-picking.md) | Editor selection: an id layer drawn in the editor only (the sprites again, same coverage and per-pixel depth, no jitter) read back for picks a few frames later and outlining the selection; icons for entities that draw nothing; the selection kept by scene number | Accepted; Shift selects a range in lists ([#174](https://github.com/PolyFacto/Fresnel/issues/174)) |
| [0067](0067-editing-through-saved-forms.md) | Editing through saved forms: components read, set and blanked by name as a `SceneValue` tree of their saved form, the scene writer leaving out default values itself; an inspector picking widgets from values, refined by hints; a history of component changes by entity number, gestures merged, unsaved edits made again after reloads | Accepted |
| [0068](0068-play-mode-in-an-app-of-its-own.md) | Play mode: the game made by the game's own function in an app of its own, from the edited scene's text, in place of the edited app (set aside, back on Stop); hosts may replace the app, show the game in a part of the window and set its time (pause, step, slow motion); asset stores with an identity the renderer follows | Accepted |
| [0069](0069-prefabs-copied-and-numbers-never-reused.md) | Prefabs: files in the scene's form, positions around the point placed at, placed as copies (no link to their file); entity numbers never reused (`first_unused`, `next_entity` written once the last numbers were removed); entities added and removed by number in the history; copies through the system clipboard as prefab text; sprite thumbnails as UI textures | Accepted |
| [0070](0070-editor-overlays.md) | Editor overlays (collision, trigger zones, light ranges, grid) painted by the editor over the scene's image as the gizmos are, from the world shown (the game's while playing, never written); collision geometry shared through `PlacedMesh::triangles` and loaded by `add_collision_meshes`; a surface's debug color picked from its name (`Color::of_name`) with a legend | Accepted; the grid's drawing superseded by [0077](0077-editor-grid-drawn-by-the-renderer.md) |
| [0071](0071-project-settings-panel.md) | Project settings panel: `ProjectFile` holds the file's settings in degrees, checked per `Setting` as loading checks them; saved as written by hand (heading comments kept, each setting under its `Setting::meaning`); a copy edited, nothing applied to the open editor; any change warns that every sprite must be rendered again | Accepted |
| [0072](0072-per-asset-pack-settings.md) | Per-asset pack settings: `<model>.pack.ron` next to the Blender model (directions, mipmaps 0–2, colors kept uncompressed in RGBA8), found through the model's path from the game's root, recorded by `render` and carried by `pack` (`PackedSprite::model`); `pack` takes `--project` and refuses a sprite rendered from other directions; edited from the inspector; settings files share `SettingsFile` | Accepted |
| [0073](0073-shadow-casting-setting.md) | What casts a static model's shadows is a pack setting: `object` (ADR 0061's rule per object, the default), `collision` (its collision, stand-ins included, for the whole model) or `screen_space`; `pack` refuses a sprite rendered otherwise; the `Shadow` collection dropped | Accepted |
| [0074](0074-content-browser.md) | Content browser: one Unreal-like browser (tree, tiles, search, kind filters), placing by dragging, no folder imposed; moves, renames, copies and deletions in every layer holding an entry; scenes and prefabs naming a moved path rewritten as text, Luau pointed at; assets keep their handles across moves | Accepted |
| [0075](0075-prefabs-edited-as-documents.md) | Prefabs edited as the editor's document, as scenes are: numbers kept as edited, no Play; shown under an ambient light of the editor's, neutral at the game's exposure or none (the dark); New prefab… in the content browser | Accepted |
| [0076](0076-silhouettes-of-what-shows-through.md) | Silhouettes of what shows through: a `ShowsThrough` component the game puts on what must stay visible; a mask after the G-buffer (no jitter, depth compared where the G-buffer sampled, 5 mm margin), an outline of 2 pixels and a 35 % fill blended after the image around those sprites only; no fading of what hides them | Accepted |
| [0077](0077-editor-grid-drawn-by-the-renderer.md) | The editor's grid drawn by the renderer (`render.grid`, `SceneSelection::grid`): lines between the cells out to the view's edges, brighter every 10 cells, each level fading as its lines close in, the world's axes X red and Y green; under the sprites, at 30 % where a surface stands more than 1 cm in front of the plane; shown by default | Accepted |
| [0078](0078-light-test-against-blender.md) | The light test: each light checked against a Cycles render of the same scene (direct light only, same camera, exposure and AgX), measured by a difference image and its numbers; 683 lm/W between the engine's units and Blender's; frames captured by the renderer in development builds (`Renderer::capture_next_frame`) | Accepted |
| [0079](0079-spot-and-area-lights.md) | Spot and area lights: Blender's units (a spot's cone masks, an area light's lumens are its flux) and its cone's edge, aimed by heading and elevation; one-sided rectangles lit through linearly transformed cosines fitted to our own BRDF, committed as tables; one list of lights of every kind, each in three records (a sphere, 32 bytes for all, a shape: amended by #182), each culled as a sphere; spot shadows through one frustum, area shadows from the center | Accepted |
| [0080](0080-volumes-and-post-processing.md) | Volumes and post-processing: shapes (box, cylinder, sphere, everywhere; the polygon later) as a component with an outside margin and a priority, carrying optional values blended at the camera's focus; trigger zones apart; exposure and bloom intensity moved into volumes; grading as Blender's White Point, Lift/Gamma/Gain and saturation, before the tonemapper; vignette, grain; fog by place, in closed form at every preset and through a grid of lit cells from Medium | Accepted; the grid anchored to the world and read at four points a cell by its amendment of 2026-12-14 |
| [0081](0081-deferred-decals.md) | Deferred decals: boxes drawn after the G-buffer pass blending albedo and ORM, adding emission, laying their relief over the surface's normal (read from a copy; not at Low), never writing motion, depth or thickness; a stencil mask (`Depth32FloatStencil8`), animated sprites refusing decals by default, a `decals` pack setting; a `Decal` component aimed like a spot light, aged and capped in the simulation; textures rendered from above (`decal: true`) | Accepted; as built by #102: a flag per page instead of a sort-key bit, two stencil values, the live normals read at Low |
| [0082](0082-fog-noise.md) | Fog noise: `Fog` gains `height_variation_m`, `density_variation` and `swirl_size_m`; still Perlin noise (Blender's, three octaves) read from a 64³ tiling texture made at startup, each octave turned and shifted; the swirls' size picks octaves at whole powers of two, the largest faded in and the smallest out, never stretched; measured against the noise computed in the shader | Accepted |
| [0083](0083-shadows-by-place.md) | Shadows by place: every shadowed light in view holds one of 32 slots and its own maps; each pixel of the shadows casts those of the `max_lights` lights bringing it the most, whichever way it faces, a light keeping its place until another brings twice as much; history, blur and mask follow lights by slot; no fades; crowded places striped in the debug view and warned of | Accepted |
| [0084](0084-reflections.md) | Reflections: one mirror ray a pixel through the screen's depth, gathered over a disk as wide as the roughness and the distance say, the relief smoothed, read from the previous frame's light before the lighting; the ambient light by place, carried by volumes, where the screen has nothing; no environment maps, no technique of its own for water yet; off on Low | Accepted; intensity and max roughness by place added on 2026-12-15 |
| [0085](0085-tiles.md) | Tiles: `tile_m` in a model's pack settings gives the tile it covers of a grid of its like; `pack` stores what the model shows more than 2 cm beyond it 5 cm deeper, so that what reaches under a neighbor never shows before it (the dotted normals along the floor's seams) | Accepted |

## Template

```markdown
# NNNN — Title

- **Status**: Proposed | Accepted | Superseded by NNNN
- **Date**: YYYY-MM-DD

## Context
The problem and the constraints.

## Decision
What is decided.

## Consequences
What it implies, good and bad.

## Rejected alternatives
And why.
```

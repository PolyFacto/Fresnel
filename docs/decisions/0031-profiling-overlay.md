# 0031 — Profiling overlay

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
ADR 0015 asks for an in-game overlay, in development builds, toggled by a key, so that the engine's performance
can be seen without reading code or logs. The frame profile (CPU zones, counters, GPU passes: ADR 0029) holds
everything it shows. What it needs is text and simple shapes drawn over the frame, at every resolution from the
Steam Deck's 1280×800 to 4K, before the game UI (`fresnel_ui`) exists, and without the overlay disturbing what it
measures.

## Decision
- **Text in an embedded ASCII bitmap font**, 5×7 pixels with a descender row, drawn by hand for the engine and
  stored in the binary. Debug text only: zone and counter names are English identifiers. Game text, with real
  fonts, Unicode and localization, comes with `fresnel_ui` (ADR 0006, ADR 0014).
- **Drawn by the sprite pipeline** (ADR 0026), through a second view whose positions are the window's pixels:
  text, the panel and the graph's bars are quads cut from one small atlas, one draw call. The atlas is sampled at
  the nearest pixel and drawn at a whole number of window pixels per font pixel (one step per 400 pixels of window
  height: ×2 at 800, ×5 at 4K), so text stays sharp.
- **Its own render pass** (`render.overlay`), after the frame's, timed like every pass: the overlay's GPU cost is
  measured; its CPU cost is its zone `render.overlay`. Both are shown in the overlay.
- **Part of the renderer, with the `profiling` feature**: builds without it contain no overlay code. The windowed
  runner of `fresnel_platform` shows and hides it on **F3** (not reported to the game's actions, like Alt+Enter),
  and gives it each frame's profile after collecting it.
- **Hidden, it costs nothing**: it records and draws nothing, and starts from no measurement when shown.
- **Readable figures**: the graph follows every frame (the last 240); the text is averaged over the frames since
  its previous refresh, twice per second. The CPU time is the main thread's zones without its waits for the
  display and the frame limiter: with VSync on, the frame lasts a refresh whatever the work.

## Consequences
- Every windowed demo and game shows the overlay in its profiled build, with no code of its own.
- The bitmap font serves every on-screen debug tool to come; it is not a placeholder for game text.
- Characters outside ASCII show as `?`.
- The panel covers about half the window's height at 1280×800; it is translucent and hidden by default.

## Rejected alternatives
- **egui in game builds**: ADR 0003 keeps it to the editor; too heavy a dependency for a debug panel.
- **Waiting for `fresnel_ui`**: would block M2, and the measuring tool would depend on what it measures.
- **A TrueType font**: a rasterizing crate (a new dependency) or days of in-house work, for debug text.
- **Text through the world's camera**: it would move and scale with the game; the overlay belongs to the window.
- **Per-frame text**: figures changing every frame cannot be read.

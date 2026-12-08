# Open questions

Topics to discuss. Once settled, a topic moves to `decisions/` or to the relevant document, then is removed from here.

## Dependencies (pending approval)

- [ ] **Image decoding**, **math** (in-house or `glam`).
- [ ] **Benchmark tooling**: `criterion` or in-house harness (needed in M1).
- [ ] **Text shaping and fonts** (CJK, see ADR 0014): e.g. `rustybuzz` for shaping, in-house glyph atlas.
- [ ] **External profiler**: Tracy integration (`tracy-client`, development builds only)? Deferred to M1 (issue #6):
  nothing to look at on a timeline before the job system exists. To be decided with the job system, where a
  timeline across threads becomes useful; the zone macros can feed Tracy without changing call sites.
- [ ] **Localization format**: string tables in RON, or Fluent (`fluent`) for plural/gender rules.

## Technical

- [ ] **Audio** details: streaming, adaptive music.
- [ ] **Crash reports from players**: release builds log a panic backtrace only when `RUST_BACKTRACE` is set. Shipping
  readable backtraces needs symbols (kept in the binary, or stored per build and resolved on our side) and a way for
  players to send the log; to settle before the first public build. Native crashes (not panics) are not logged at all.

## Game

- [ ] **First target game** (Vampire Survivors-like dark fantasy isometric proposed).

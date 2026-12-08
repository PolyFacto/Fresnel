# 0010 — Scene format: RON source, cooked binary for release

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Scenes, prefabs and configs are edited by the editor, by Claude directly, and tracked in git.
Shipped games need fast loading.

## Decision
- **Source format: RON** (Rusty Object Notation), through `serde`. This is what lives in the repository and what the editor reads and writes.
- **Cooked binary format** (in-house) generated at build time for release builds.
- Files are written **deterministically** (stable ordering, stable entity IDs) so that git diffs show only real changes.

## Consequences
- Scenes are readable and editable as text by Claude and the founder; git shows exactly what changed; nothing is lost to corruption.
- Release builds load fast and do not expose editable source data.
- Two formats to keep in sync, plus a cooking step in the build tooling.

## Rejected alternatives
- **Binary only**: unreadable, not diffable, unrecoverable when corrupted.
- **JSON**: verbose, no comments.
- **In-house text format**: a parser to write and maintain for no gain over RON.

# 0006 — egui editor, in-house game UI

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Two very different interfaces are needed: the editor's (internal tool, many panels) and the game's
(menus, HUD, inventory), which carries the dark fantasy visual identity.

## Decision
- **Editor**: interface built with **egui**. The editor is a separate binary, never shipped to players.
- **Game UI**: **in-house** system (`fresnel_ui`), with its own **visual UI editor**.

## Consequences
- Months saved on the editor, with a proven library.
- Full styling freedom for the game UI, with no third-party UI shipped to players.
- Two UI systems to maintain; they share no code.

# 0014 — Localization: full Unicode, CJK included

- **Status**: Accepted
- **Date**: 2026-12-08

## Context
Translating a Steam game is close to mandatory; Chinese is often one of the top languages among indie game buyers.
CJK support (Chinese, Japanese, Korean) shapes the text and UI systems and is expensive to retrofit.

## Decision
The engine supports **European languages (Latin, Cyrillic, Greek) and CJK** from the start:

- **Full Unicode text pipeline**: text shaping, font fallback chains (a CJK font behind the main font),
  Unicode line breaking (CJK has no spaces between words).
- **Glyph rendering** suited to UI scaling (crisp at any size, Steam Deck to 4K), with dynamic glyph atlases
  (CJK has tens of thousands of glyphs: they cannot all be pre-baked).
- **IME support** for text input (required to type CJK).
- **String tables** per language, keyed by identifiers, with plural and variable substitution rules; no user-facing text
  hard-coded in Rust or Luau.
- Language selectable at runtime; defaults to the Steam client language.
- Right-to-left scripts (Arabic, Hebrew) are **out of scope for now**.

## Consequences
- `fresnel_ui` and the text renderer are designed around shaping and fallback from day one.
- Fonts with CJK coverage are large: font loading and atlas memory need budgets (Low tier and Steam Deck).
- Text shaping is a large, specialized problem: an external crate for shaping is likely to be proposed (pending approval).

# Scripting

> Decision: [ADR 0009](../decisions/0009-luau-scripting.md).

## Split of responsibilities

| Rust (engine core) | Luau (gameplay) |
|---|---|
| ECS, job system, physics, rendering, audio, assets | Game rules, abilities, AI behaviors, quests, dialogues, UI logic |
| Anything that runs over thousands of entities per frame | Event-driven logic, per-entity behaviors with moderate counts |
| Performance-critical systems | Anything the founder may want to tweak without recompiling |

Rule of thumb: if a script loop runs over thousands of entities every frame, that loop belongs in Rust and is exposed to Luau
as a single batched call.

## Hot reload

- **Luau scripts**: reloaded while the game or editor is running, preserving game state where possible.
- **Assets** (sprites, sounds, scenes, UI): reloaded while running.
- **Rust code**: requires a recompile and restart (Rust hot reload is out of scope for now).

## Open points

- Script API design: how scripts access entities and components, sandboxing, error reporting in the editor.
- Luau native code generation for hot paths.

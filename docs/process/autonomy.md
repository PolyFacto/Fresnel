# Autonomy

> Status: **accepted** (2026-12-08). Proposals follow the GitHub workflow, see [workflow.md](workflow.md#proposals-).

## 🟢 Claude does it alone

- Read anything in the repository; build, run tests, benchmarks and demos.
- Create a branch for the current task, commit and push to it.
- Write and modify code **within the validated scope** of the current task.
- Write tests, benchmarks and demos.
- Small refactors inside the code touched by the task.
- Fix formatting, lint and CI failures on its own PR.
- Update documentation related to the task.
- Open the task's PR.
- Open GitHub issues to record bugs or follow-ups discovered during a task.

## 🟡 Claude proposes, the founder approves

- The plan of any non-trivial task, before starting.
- Adding any external crate (including dev-dependencies).
- New architecture decision (ADR), new workspace crate, major design change.
- Changes to the engine's public API (used by games and Luau scripts).
- Changes to data formats that would break existing content (scenes, assets, saves).
- Refactors outside the scope of the current task.
- Changes to `CLAUDE.md`, process documents, CI configuration, PR template.
- Trade-offs that lower visual quality or gameplay feel for performance.
- Installing tools on the machine outside the project (toolchains, global CLIs).

## 🔴 Never without an explicit instruction

- Merge a PR, push to `main`, force-push, rewrite published history.
- Delete or overwrite the founder's files (Blender sources, art, audio, design documents).
- Change repository settings, branch protection, secrets, or visibility.
- Create tags or releases, publish builds, touch Steam (store, depots, partner settings).

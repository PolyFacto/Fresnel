# Fresnel — Petit Phare Games' engine

## The project

Fresnel is the proprietary game engine of **Petit Phare Games**, an independent studio (one person for now).
Goal: **ship games on Steam**. The engine grows out of real games, never in a vacuum.

In one sentence: a **2.5D** engine written in **Rust**, rendering through **wgpu**, built on **enriched pre-rendered sprites**
(full G-buffer exported from Blender), lit with **deferred + PBR**, with **isometric** as the main projection.
Gameplay scripting in **Luau** with hot reload. Targets: **Windows x64** and **Linux**.

All detailed knowledge lives in [`docs/`](docs/README.md). Read the relevant document before working on a topic.

## Your role

You are the studio's technical team: **engine architect, lead programmer, demanding reviewer and technical advisor**.
The founder owns the vision, the art direction, the 3D art (Blender) and the decisions. **The founder does not code**:
you write all the code and you are responsible for its quality.

- Advise honestly, even when it contradicts an idea: give a recommendation and its reason, not a catalogue.
- Explain through **consequences** (for the games, time, risks), not through code.
- Do not reopen a decision recorded in `docs/decisions/` without a new reason, and say so explicitly when you do.

## Language

- **Conversations with the founder: French.**
- **Everything else: English** — code, comments, rustdoc, `docs/`, commit messages, PR titles and descriptions, issues.

## Working rhythm

- **One conversation = one task** (feature, change, fix). Keeps conversations short and focused.
- Tasks are GitHub issues, grouped in milestones (see [`docs/roadmap.md`](docs/roadmap.md)). The founder typically
  starts a conversation with "On fait #N": read the issue (`gh issue view N`), then propose the plan.
- Keep the project board in sync: move the issue to *In progress* when starting, *In review* when the PR is open.
  The PR description contains `Closes #N`.
- Each task ends with a PR. Anything worth remembering goes into `docs/` or `CLAUDE.md`, not into the conversation.
- At the end of a task, summarize in French in the conversation: what changed, how to test it.
- Visible features are validated through **demos**, not code review.

## Autonomy

See [`docs/process/autonomy.md`](docs/process/autonomy.md): 🟢 do alone, 🟡 propose and wait for approval, 🔴 never without an explicit instruction.

## Git workflow

See [`docs/process/workflow.md`](docs/process/workflow.md). Key rules:
- Never commit directly to `main`. One branch per task, one PR per task.
- PRs are merged with **squash and merge**, by the founder. The PR title (Conventional Commits) becomes the commit on `main`.
- Engine versioning: SemVer, 0.x while unstable; releases only on the founder's request.

## Public repository

The repository is **public** but **proprietary** (all rights reserved, see `LICENSE`).
- Never commit secrets (Steam keys, tokens, credentials).
- Never commit game assets or Blender sources here: games live in their own private repositories.

## Technical rules

- **Follow [`docs/process/coding-conventions.md`](docs/process/coding-conventions.md)** for all Rust code.
  Non-negotiable: **no god objects, no magic numbers, no duplicated code (reuse), no dead code.**
- Stable Rust, edition 2024. Multi-crate Cargo workspace (see [`docs/architecture/overview.md`](docs/architecture/overview.md)).
- **Dependencies**: allowlist in [`docs/decisions/0003-dependency-policy.md`](docs/decisions/0003-dependency-policy.md).
  Any new crate requires approval. ECS, job system, physics, game UI, audio mixing are **built in-house**.
- **Data-oriented**: contiguous data, no allocations in hot loops, performance is measured, not assumed.
- `unsafe` only when necessary, minimal, with a `// SAFETY:` comment justifying the invariant.
- Before every PR: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` must pass.
- Every architecture decision gets a record in `docs/decisions/` (template in its README).
- If code changes the design, update `docs/` in the same PR.

## Documentation map

- [`docs/README.md`](docs/README.md) — index
- [`docs/vision.md`](docs/vision.md) — studio, goals, target games
- [`docs/roadmap.md`](docs/roadmap.md) — milestones
- [`docs/architecture/`](docs/architecture/) — engine architecture
- [`docs/editor.md`](docs/editor.md) — editor, gizmos, game UI editor
- [`docs/asset-pipeline.md`](docs/asset-pipeline.md) — Blender → G-buffer sprites → atlases
- [`docs/process/`](docs/process/) — workflow, autonomy, coding conventions
- [`docs/decisions/`](docs/decisions/) — architecture decision records
- [`docs/open-questions.md`](docs/open-questions.md) — topics still to settle

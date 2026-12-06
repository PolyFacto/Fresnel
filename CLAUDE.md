# Fresnel

Fresnel is a project made with Claude.

## Golden rules

These rules apply in every conversation, without exception. Each one is written in full in the document it links to.

1. Never merge a pull request without the user's explicit order: see [`pull_request.md`](.github/conventions/pull_request.md).
2. Never commit or push to `main`: see [`branch.md`](.github/conventions/branch.md).
3. Stay within the scope of the issue: see [`task.md`](.github/procedures/task.md).
4. Design decisions belong to the user: see [`task.md`](.github/procedures/task.md).
5. Update the documentation in the same pull request: see [`documentation.md`](.github/conventions/documentation.md).
6. Issues proposed by Claude, plans, versions and project layout changes need the user's agreement: see [`task.md`](.github/procedures/task.md).

The project settings of Claude Code enforce the first two rules: `gh pr merge` always asks the user for confirmation, and committing while on `main` or pushing to `main` is blocked (see [`repository.md`](.github/conventions/repository.md)).

## Conventions

Rules to follow. How documents are organised and referenced here is defined in [`documentation.md`](.github/conventions/documentation.md).

### Project

The rules of the whole project, in `.github/conventions/`:

| Read                                                        | When                                                   |
|-------------------------------------------------------------|--------------------------------------------------------|
| [`issue.md`](.github/conventions/issue.md)                  | Creating or editing an issue                           |
| [`branch.md`](.github/conventions/branch.md)                | Creating, updating or deleting a branch                |
| [`commit.md`](.github/conventions/commit.md)                | Writing a commit message                               |
| [`pull_request.md`](.github/conventions/pull_request.md)    | Opening, reviewing or merging a pull request           |
| [`version.md`](.github/conventions/version.md)              | Choosing a version number, or writing the changelog    |
| [`documentation.md`](.github/conventions/documentation.md)  | Writing, editing or referencing a document             |
| [`repository.md`](.github/conventions/repository.md)        | Adding a file or a folder to the repository            |
| [`agent.md`](.github/conventions/agent.md)                  | Planning a task, or splitting it between subagents     |
| [`rust.md`](.github/conventions/rust.md)                    | Writing or reviewing Rust code, or its lint settings   |

## Design

Design decisions: what the project is and does. They belong to the user (see [`task.md`](.github/procedures/task.md)).

### Engine

The design of the engine, in `docs/engine/design/`:

| Read                                                        | When                                                   |
|-------------------------------------------------------------|--------------------------------------------------------|
| [`overview.md`](docs/engine/design/overview.md)             | Planning, proposing or working on an engine module     |

## Procedures

Step-by-step procedures. Every task follows [`task.md`](.github/procedures/task.md), from the issue to the end of the conversation. Read it at the start of each task and apply its rules as written. The project conventions above own the details of each step.

### Project

The procedures of the whole project, in `.github/procedures/`:

| Read                                                        | When                                                   |
|-------------------------------------------------------------|--------------------------------------------------------|
| [`setup.md`](.github/procedures/setup.md)                   | Asked how to get started, or setting up a new project  |
| [`task.md`](.github/procedures/task.md)                     | Starting, working on or ending a task                  |
| [`merge.md`](.github/procedures/merge.md)                   | `/merge`, or merging a pull request                    |
| [`release.md`](.github/procedures/release.md)               | `/release`, or creating a version, a tag or a release  |

### Engine

The procedures of the engine, in `docs/engine/procedures/`:

| Read                                                        | When                                                   |
|-------------------------------------------------------------|--------------------------------------------------------|
| [`profile.md`](docs/engine/procedures/profile.md)           | Instrumenting engine code, or profiling with Tracy     |
| [`log.md`](docs/engine/procedures/log.md)                   | Logging from engine code, or reading logs and crashes  |
| [`jobs.md`](docs/engine/procedures/jobs.md)                 | Running work in parallel, or measuring worker wake-up  |
| [`ecs.md`](docs/engine/procedures/ecs.md)                   | Using the ECS: entities, systems, snapshots, formats   |
| [`platform.md`](docs/engine/procedures/platform.md)         | Opening a window, reading devices, building SDL3       |
| [`input.md`](docs/engine/procedures/input.md)               | Declaring, binding or reading the actions of a game    |
| [`assets.md`](docs/engine/procedures/assets.md)             | Loading or hot reloading assets, or adding a new kind  |
| [`render.md`](docs/engine/procedures/render.md)             | Drawing or lighting sprites, placing the camera, post-processing the frame, choosing the GPU |
| [`anim.md`](docs/engine/procedures/anim.md)                 | Animating sprites, or writing an animation file        |
| [`particles.md`](docs/engine/procedures/particles.md)       | Emitting particles, or writing emitters in scenes      |
| [`audio.md`](docs/engine/procedures/audio.md)               | Playing sounds, or placing them in the world           |
| [`spatial.md`](docs/engine/procedures/spatial.md)           | Positioning entities, or finding what is near them     |
| [`physics.md`](docs/engine/procedures/physics.md)           | Making entities collide, fall or jump, or use sensors  |
| [`scene.md`](docs/engine/procedures/scene.md)               | Writing, spawning or saving scenes and groups          |
| [`debug.md`](docs/engine/procedures/debug.md)               | Drawing in the world to debug, or seeing the physics   |
| [`engine.md`](docs/engine/procedures/engine.md)             | Making a game with the engine, running the demos, or generating their sprites |

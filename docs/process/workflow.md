# Workflow

> Status: **accepted** (2026-12-08).

## One task = one conversation = one PR

1. **Start**: the founder opens a new conversation with Claude and names the task (or a GitHub issue number).
2. **Plan**: for any non-trivial task, Claude reads the relevant docs and proposes a short plan in French. The founder validates.
3. **Branch**: Claude creates a branch from up-to-date `main`.
4. **Work**: Claude implements, tests, and updates `docs/` if the design changes.
5. **Local checks**: `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` pass.
6. **PR**: Claude pushes the branch and opens a PR using the template.
7. **CI**: GitHub Actions runs the checks on Windows and Linux (see [Continuous integration](#continuous-integration)).
   Claude fixes any failure.
8. **Founder review**: the founder follows the PR's *How to test* section (demo, screenshots). Feedback goes in the
   conversation; Claude pushes fixes to the same branch.
9. **Merge**: the founder clicks **Squash and merge**. The branch is deleted automatically.
10. **End**: Claude summarizes in French what changed. The conversation ends; the next task starts a new one.

## Branches

`<type>/<short-kebab-description>`, e.g. `feat/ecs-archetype-storage`, `fix/sprite-depth-sorting`.

Types: `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `chore`, `ci`.

## Commits and PR titles

[Conventional Commits](https://www.conventionalcommits.org/): `<type>(<scope>): <summary>`,
e.g. `feat(ecs): add archetype storage`.
With squash and merge, **the PR title becomes the commit on `main`**: it must follow this format.
Scope = engine area (`ecs`, `render`, `jobs`, `physics`, `audio`, `script`, `editor`, `ui`, `assets`, `input`, `docs`, `ci`).

## Pull requests

Template in `.github/pull_request_template.md`: summary, motivation, how to test, screenshots/video, checklist.

## Continuous integration

Workflow: [`.github/workflows/ci.yml`](../../.github/workflows/ci.yml). It runs on every pull request and every push to
`main`, on `ubuntu-latest` and `windows-latest` (jobs **Check (Linux)** and **Check (Windows)**), with the toolchain
pinned in `rust-toolchain.toml`. Each job runs, in order:

| Step | Command (reproducible locally) |
|---|---|
| Format | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| Lint (all features) | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` |
| Test | `cargo test --workspace --locked` |
| Test (all features) | `cargo test --workspace --all-features --locked` |
| Documentation | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked` |
| Documentation (all features) | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features --locked` |

- Lint, test and documentation run with default features (what games ship) and with all features (development
  tooling such as `profiling` and `dev`, otherwise never compiled). The Linux job first installs `libudev-dev`,
  which `dev` (gamepads through `gilrs`) needs to build, and `libasound2-dev`, which `fresnel_audio`'s device
  output (`cpal`) needs.
- A third job, **Concurrency (Linux)**, checks the `unsafe` and lock-free code: the `loom` model tests of
  `fresnel_jobs` (`RUSTFLAGS="--cfg loom" LOOM_MAX_PREEMPTIONS=3 cargo test -p fresnel_jobs --lib --release --target-dir target/loom`)
  and of `fresnel_audio`'s queue (the same with `-p fresnel_audio ... loom_tests`), then the tests of `fresnel_jobs`
  and `fresnel_ecs` under Miri (`cargo +nightly-2026-12-07 miri test -p fresnel_jobs -p fresnel_ecs`) and those of
  `fresnel_audio`'s queue (`... miri test -p fresnel_audio --lib queue::`), on a pinned nightly toolchain (see
  [jobs.md](../architecture/jobs.md#verification), [ecs.md](../architecture/ecs.md#verification) and
  [audio.md](../architecture/audio.md#verification)). It is not a required status check.
- `--all-targets` also lints tests, benchmarks and examples; `--locked` fails if `Cargo.lock` is out of date.
- Build artifacts are cached with `Swatinem/rust-cache`; only `main` writes the cache, pull requests reuse it.
- Third-party actions are pinned to a full commit SHA, never to a tag. Updating one is a CI configuration change (🟡).
- A newer push to the same branch cancels the running check; a job times out after 30 minutes.
- Both jobs are **required status checks** on `main`: a pull request cannot be merged while either is red or pending.
  Renaming a job means updating the ruleset in the same change.
- **A pull request changing only Markdown files** (`*.md`: docs, ADRs) builds nothing: a first job, **Changes**,
  compares the pull request's merge with its base; when every changed file is Markdown, both checks run with every
  step skipped and report success within a minute, and **Concurrency (Linux)** is skipped. The checks still run
  rather than being left out by path, which would leave them pending and block the merge. Pushes to `main` always
  build everything (they fill the cache).

## Task tracking

- **GitHub Issues** for tasks, bugs and ideas, with labels by type and engine area.
- **GitHub Milestones** for engine milestones (e.g. "Rendering M2: G-buffer + PBR lighting").

## Versioning

- Format `MAJOR.MINOR.PATCH`. Starts at **0.1.0**; **1.0.0** when the engine is stable (typically when the first game ships).
- The engine follows [Semantic Versioning](https://semver.org/). While the API is unstable it stays in **0.x**:
  a breaking change bumps the minor version (`0.3.0` → `0.4.0`), anything else bumps the patch (`0.3.0` → `0.3.1`).
- **One version for the whole workspace** (`workspace.package.version` in the root `Cargo.toml`).
- `CHANGELOG.md` is compiled at release time from the Conventional Commit titles on `main`.
- Release process:
  1. The founder asks for a release.
  2. Claude opens a PR `chore(release): vX.Y.Z` (version bump + changelog).
  3. The founder squash-merges it.
  4. On the founder's explicit instruction, Claude creates the `vX.Y.Z` tag and the GitHub Release.
- Each game pins the engine version (tag) it is built on.

## Protecting `main`

- Require a pull request before merging; no direct pushes.
- Require the CI checks **Check (Linux)** and **Check (Windows)** to pass.
- No required approvals: PRs are opened through the founder's GitHub account, and GitHub forbids approving one's own PR.
  The founder's review is the merge itself.
- Allow **squash merge only**; delete branches after merge.

## Proposals (🟡)

Items requiring approval (see [autonomy.md](autonomy.md)) are proposed in the conversation, or as a GitHub issue
when they come up outside the current task. The PR description states explicitly which approved proposals it implements.

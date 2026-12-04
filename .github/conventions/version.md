# Version convention

The project follows [Semantic Versioning](https://semver.org/): `MAJOR.MINOR.PATCH`.

## During the prototype: 0.x.y

As long as the project is a prototype, `MAJOR` stays at `0`. Under SemVer, `0.x.y` means nothing is considered stable yet, which matches the reality of a prototype.

| Part    | Bump it when                                                                                               | Example           |
|---------|------------------------------------------------------------------------------------------------------------|-------------------|
| `MINOR` | A milestone is reached, new features are added, or something breaks compatibility (save format, settings) | `0.2.3` → `0.3.0` |
| `PATCH` | Only fixes or improvements of existing features since the last version                                     | `0.3.0` → `0.3.1` |

`1.0.0` is reserved for the first version considered stable and complete, typically the first public release. Moving to `1.0.0` is the user's decision: they ask for it when they start the release with `/release` (see [`release.md`](../procedures/release.md)). Claude never proposes it from the commits.

Every project starts at `0.1.0`, created once its setup pull request is merged (see [`setup.md`](../procedures/setup.md)).

## From 1.0.0

Once the project reaches `1.0.0`, a breaking change bumps `MAJOR`.

| Part    | Bump it when                                                           | Example           |
|---------|------------------------------------------------------------------------|-------------------|
| `MAJOR` | Something breaks compatibility (save format, settings, API)            | `1.4.2` → `2.0.0` |
| `MINOR` | New features are added, without breaking compatibility                 | `1.4.2` → `1.5.0` |
| `PATCH` | Only fixes or improvements of existing features since the last version | `1.5.0` → `1.5.1` |

## From commits to version

The commit types in [`commit.md`](commit.md) tell you which number to bump since the last version. Before `1.0.0`:

- at least one `feat` or a breaking change (`!`) → bump `MINOR`;
- only `fix`, `improve`, `perf`, `assets` or other types → bump `PATCH`.

From `1.0.0`:

- at least one breaking change (`!`) → bump `MAJOR`;
- otherwise, at least one `feat` → bump `MINOR`;
- only `fix`, `improve`, `perf`, `assets` or other types → bump `PATCH`.

When a number is bumped, the numbers to its right go back to `0`.

The breaking changes are read from the titles of the commits on `main`, which are the titles of the pull requests: a pull request with a breaking change carries the `!` in its title (see [`pull_request.md`](pull_request.md)).

## Tags and releases

- A version is created by following [`release.md`](../procedures/release.md), under the "Who decides" rules in [`task.md`](../procedures/task.md).
- A version is a tag on a commit of `main`. Never tag a commit on another branch.
- Tags are annotated and prefixed with `v`: `v0.1.0`, `v0.3.1`.
- Each tag gets a GitHub Release whose notes are the entry of the version in the changelog. Attach builds to the release when there are any.
- A tag is never moved or deleted once pushed. If a version has a problem, release a new one.

## Version in the project

- The current version is the latest entry of [`CHANGELOG.md`](../../CHANGELOG.md), and its tag marks the matching commit on `main`. There is no separate version file.
- When the project has a manifest that holds a version, such as a package manifest or the project settings, it holds the same number. The release pull request updates it: [`release.md`](../procedures/release.md) lists the files a release updates.
- When the project displays its version, it shows it without the `v` prefix (`0.2.0`). This is the value reported in the bug form.
- The changelog, the manifest and the Git tag must always match.

## Changelog

[`CHANGELOG.md`](../../CHANGELOG.md), at the root of the repository, lists the versions of the project, newest first. Its entries are written only by release pull requests, following [`release.md`](../procedures/release.md).

```
# Changelog

<A paragraph saying what the file lists and linking to this document.>

## 0.3.0 - 2026-10-27

### Breaking changes

- config: rename the settings keys (#21)

### Features

- ui: add a reset button to the settings (#14)

### Improvements

- input: lower the jump height (#16)

### Fixes

- save: prevent crash when save file is empty (#18)
```

- Each entry is headed `## <version> - <date>`: the version without the `v` prefix, then the date of the release as `YYYY-MM-DD`.
- An entry lists every commit since the previous version, one line each: `- <scope>: <subject> (#<pull-request>)`. The scope is left out when the commit has none, and the subject is copied as written. The pull request number is the one GitHub adds to the squash commit title, left out when there is none.
- The commits are grouped under `###` headings, in the order of the table below. A group with no commit is left out.
- Release commits (`chore(release): ...`) are left out.

| Group              | Commits                                             |
|--------------------|-----------------------------------------------------|
| `Breaking changes` | Any type with a breaking change (`!`)               |
| `Features`         | `feat`                                              |
| `Improvements`     | `improve`                                           |
| `Fixes`            | `fix`                                               |
| `Refactoring`      | `refactor`                                          |
| `Performance`      | `perf`                                              |
| `Assets`           | `assets`                                            |
| `Tests`            | `test`                                              |
| `Documentation`    | `docs`                                              |
| `Build`            | `build`                                             |
| `CI`               | `ci`                                                |
| `Chores`           | `chore`                                             |
| `Reverts`          | `revert`                                            |
| `Other`            | Commits that do not follow [`commit.md`](commit.md) |

## When to release

There is no fixed schedule. Create a version when there is a reason to identify a build: a milestone, a test session, a build shared with someone else. If a build is sent to anyone, it must have a version.

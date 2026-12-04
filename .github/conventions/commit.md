# Commit convention

The project follows [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/). A consistent history makes it easy to scan what changed, to decide the next version number (see [`version.md`](version.md)) and to write the changelog (see [`release.md`](../procedures/release.md)).

## Format

```
<type>(<scope>): <subject>

[optional body]

[optional footer]
```

The scope is optional. The subject line is required.

## Types

| Type       | Use it for                                                        |
|------------|-------------------------------------------------------------------|
| `feat`     | A new behaviour of the project                                    |
| `improve`  | A change, addition or removal of an existing behaviour            |
| `fix`      | A bug fix                                                         |
| `refactor` | Code restructuring with no change in behaviour                    |
| `perf`     | A performance improvement                                         |
| `assets`   | Adding or updating content: images, audio, models, data files     |
| `test`     | Adding or updating tests                                          |
| `docs`     | Documentation only                                                |
| `build`    | Build system, project settings, dependencies, export settings     |
| `ci`       | GitHub Actions and other CI configuration                         |
| `chore`    | Maintenance that fits nowhere else (.gitignore, tooling, cleanup) |
| `revert`   | Reverting a previous commit                                       |

When a commit could fit two types, pick the one that best describes its main purpose. If it genuinely does two unrelated things, split it into two commits.

## Scope

The scope names the part of the project affected. Keep scopes short, lowercase and consistent. Examples:

`ui`, `input`, `save`, `config`, `audio`

This list is not fixed: add a scope when a new system appears, and reuse existing ones rather than creating near-duplicates.

## Subject

- Written in English, in the imperative mood: "add", "fix", "remove", not "added" or "fixes".
- Starts with a lowercase letter and has no trailing period.
- 72 characters maximum for the whole first line, 50 is better.
- Describes what the commit does, not how.

## Body

Optional. Use it when the subject alone does not explain the change: why it was needed, what problem it solves, or what trade-offs were made. Leave a blank line after the subject and wrap lines at 72 characters.

## Footer

- Reference issues: `Closes #12`, `Refs #34`.
- Flag breaking changes (save format, config files, public APIs) with `!` after the type or scope, and describe them in a `BREAKING CHANGE:` footer.

## Good practices

- One commit = one logical change. Small, focused commits are easier to review and to revert.
- Every commit should leave the project in a working state, as defined in [`branch.md`](branch.md).
- Never commit debug code, temporary logs or commented-out experiments unless that is the explicit purpose of the commit.

## Examples

```
feat(ui): add a reset button to the settings
```

```
improve(input): lower the jump height
```

```
fix(save): prevent crash when save file is empty

The loader assumed at least one slot existed and indexed
into an empty array on first launch.

Closes #18
```

```
assets(ui): add icons for the settings menu
```

```
refactor(config)!: rename the settings keys

BREAKING CHANGE: settings saved before 0.3.0 are no longer
loaded and must be set again.
```

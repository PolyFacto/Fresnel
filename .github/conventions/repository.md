# Repository convention

This document describes the layout of the repository: what each top-level folder is for and where a new file goes.

## Top-level folders

| Folder     | Purpose                                                                                                           |
|------------|-------------------------------------------------------------------------------------------------------------------|
| `.claude/` | Claude Code project settings, shared by everyone who works on the project with Claude                             |
| `.github/` | GitHub configuration and the rules of the whole project                                                           |
| `docs/`    | Documentation specific to a part of the project, organised as described in [`documentation.md`](documentation.md) |

The other top-level folders are specific to the project, for example the source code or the local build output. Each one is added to this table along with its purpose, following the "Who decides" rules in [`task.md`](../procedures/task.md).

## Inside `.claude/`

| Path            | Purpose                                                                                                                                                                                                                                                                                                                 |
|-----------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `hooks/`        | Scripts run by the Claude Code hooks, such as [`protect_main.ps1`](../../.claude/hooks/protect_main.ps1) (see [`branch.md`](branch.md))                                                                                                                                                                                 |
| `skills/`       | Claude Code skills, one `snake_case` folder per command holding its `SKILL.md`, such as [`SKILL.md`](../../.claude/skills/release/SKILL.md) for `/release` (see [`release.md`](../procedures/release.md)) and [`SKILL.md`](../../.claude/skills/merge/SKILL.md) for `/merge` (see [`merge.md`](../procedures/merge.md)) |
| `settings.json` | Permission rules and hooks of Claude Code for the project (see [`pull_request.md`](pull_request.md))                                                                                                                                                                                                                    |

Claude Code also creates `.claude/settings.local.json` for the personal settings of each user, such as the commands they allowed. It is never committed: Claude Code makes Git ignore it.

## Inside `.github/`

| Path                       | Purpose                                                                               |
|----------------------------|---------------------------------------------------------------------------------------|
| `ISSUE_TEMPLATE/`          | Issue forms (see [`issue.md`](issue.md))                                              |
| `config/`                  | Configuration files read by the workflows, such as the labels                         |
| `conventions/`             | Rules that apply to the whole project                                                 |
| `procedures/`              | Step-by-step procedures that apply to the whole project                               |
| `scripts/`                 | Scripts run by hand, such as [`setup.ps1`](../scripts/setup.ps1) for a new repository |
| `workflows/`               | GitHub Actions workflows                                                              |
| `pull_request_template.md` | Pull request template (see [`pull_request.md`](pull_request.md))                      |

## Root files

The root only holds files that tools or readers expect to find there: [`CLAUDE.md`](../../CLAUDE.md), [`README.md`](../../README.md), [`CHANGELOG.md`](../../CHANGELOG.md) (see [`version.md`](version.md)), `.editorconfig`, `.gitattributes` and `.gitignore`.

## Where a new file goes

- A rule that applies to the whole project goes in `.github/conventions/`.
- A step-by-step procedure that applies to the whole project goes in `.github/procedures/`.
- Documentation about one part of the project goes in `docs/`, following [`documentation.md`](documentation.md).
- GitHub configuration goes in `.github/`.
- Claude Code configuration shared by the project goes in `.claude/`.
- Generated files (builds, caches) are never committed: they are listed in `.gitignore`.

## When it is unclear

A new kind of file that fits none of these places, or several of them, a new top-level folder, or a change to the purpose of an existing one follows the "Who decides" rules in [`task.md`](../procedures/task.md).

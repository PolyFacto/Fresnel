# Documentation convention

This document frames the project documentation: where a document goes, how it is named, how it is written and how it is referenced. It covers the documents in `.github/`, which apply to the whole project, and the documents in `docs/`, which are specific to a part of the project.

## Language

Every document is written in English.

## Folder layout

A document that applies to the whole project goes in `.github/`. A document specific to a part of the project goes in `docs/`:

```
.github/<kind>/<topic>.md
docs/<domain>/<kind>/<topic>.md
```

- `domain` is the part of the project the document is about, for example `server` for the server of a web application. The domains are specific to each project: they are the `### <Domain>` subsections of [`CLAUDE.md`](../../CLAUDE.md).
- `kind` is one of:

| Kind          | Use it for                                     |
|---------------|------------------------------------------------|
| `conventions` | Rules to follow                                |
| `design`      | Design decisions: what the project is and does |
| `procedures`  | Step-by-step procedures                        |

- `topic` is the subject of the document.

Examples:

```
.github/conventions/commit.md
.github/procedures/task.md
docs/<domain>/conventions/code.md
docs/<domain>/design/pitch.md
docs/<domain>/procedures/import_asset.md
```

Adding a new domain or kind follows the "Who decides" rules in [`task.md`](../procedures/task.md).

## File naming

File and folder names are lowercase `snake_case`. The only exceptions are files whose name is expected by a tool or by readers, such as `README.md`, `CLAUDE.md`, `CHANGELOG.md` and the `SKILL.md` of each Claude Code skill (see [`repository.md`](repository.md)).

## One topic per file

- A document covers one topic only.
- A rule is written in one place. Other documents link to the document that owns it instead of repeating it.

## Keeping documents up to date

When a documented behaviour changes, its documentation is updated in the same pull request as the change.

## Document structure

- The document starts with a `#` title.
- An introduction paragraph follows, stating what the document is for and what it covers.

## Links

Every reference to another document is a relative Markdown link, written from the folder of the document that contains it. The link text is the file name, in code format:

```
[`commit.md`](commit.md)
[`code.md`](../../docs/<domain>/conventions/code.md)
```

## Referencing

Every document is listed in [`CLAUDE.md`](../../CLAUDE.md), with when to read it. A document that is not listed there will not be found.

[`CLAUDE.md`](../../CLAUDE.md) groups documents by kind first, then by domain:

- a convention goes in the `## Conventions` section, a design document in the `## Design` section, a procedure in the `## Procedures` section;
- inside that section, it goes in the `### <Domain>` subsection of its domain (for example `### Server`), in a `Read` / `When` table. A document in `.github/` goes in the `### Project` subsection.

A section or a subsection is created along with its first document.

# Release procedure

This document describes how Claude turns the commits merged on `main` into a version: it computes the version number, writes the changelog entry, opens the release pull request, then tags the version and publishes its GitHub Release once the user has merged it. When to create a version, and the rules a version follows, are described in [`version.md`](../conventions/version.md).

A release starts when the user types `/release` in Claude Code, following the "Who decides" rules in [`task.md`](task.md). The command runs the skill [`SKILL.md`](../../.claude/skills/release/SKILL.md), which only points to this document.

A release has no issue and does not follow [`task.md`](task.md): the release pull request is Claude's proposal, and merging it is the user's agreement to create the version.

## Files a release updates

| File                                 | What changes                                                                            |
|--------------------------------------|-----------------------------------------------------------------------------------------|
| [`CHANGELOG.md`](../../CHANGELOG.md) | A new entry for the version, at the top (see [`version.md`](../conventions/version.md)) |
| [`Cargo.toml`](../../Cargo.toml)     | `version` in `[workspace.package]`, which every crate inherits                          |
| [`Cargo.lock`](../../Cargo.lock)     | The version of every crate of the workspace, refreshed by running `cargo build`         |

When the project gets a manifest that holds a version, such as a package manifest or the project settings, it is added to this table, and every release updates it as well.

## 1. Compute the version

Update `main`, then list the commits merged since the last tag:

```
git switch main && git pull
git describe --tags --abbrev=0
git log <last-tag>..HEAD --format=%s
```

If the repository has no tag yet, every commit counts (`git log --format=%s`) and the version is `0.1.0`. Otherwise, compute the next version from the types of the commits, following [`version.md`](../conventions/version.md). If there is no commit since the last tag, there is nothing to release.

Only the titles of the commits on `main` are read: a breaking change is caught when the title carries a `!`, which step 2 of [`merge.md`](merge.md) checks before each merge.

Moving to `1.0.0` is the user's decision. When the user asked for it when starting the release, as `/release 1.0.0` or in plain words, and the last version is a `0.x.y`, the version is `1.0.0`. Otherwise, never propose `1.0.0`, whatever the commits.

## 2. Create the branch

Create the branch `chore/release-X.Y.Z` from the up-to-date `main`, following [`branch.md`](../conventions/branch.md).

## 3. Write the changelog entry

Add the entry of the version at the top of [`CHANGELOG.md`](../../CHANGELOG.md), from the commits listed in step 1, following the format in [`version.md`](../conventions/version.md). Update the other files listed in [Files a release updates](#files-a-release-updates) to the new version.

## 4. Open the release pull request

Commit following [`commit.md`](../conventions/commit.md), push the branch and open a pull request titled `chore(release): vX.Y.Z`, following [`pull_request.md`](../conventions/pull_request.md). In its description, "What does this PR do?" gives the version and why this number was chosen, and "Related issue" says `None: release pull request.`

## 5. Tag and publish the version

Once the user has ordered the merge, by typing `/merge` or in plain words, merge the pull request following [`merge.md`](merge.md), which continues here. Tag its merge commit on `main` and push the tag:

```
git switch main && git pull
git tag -a vX.Y.Z -m "vX.Y.Z" $(gh pr view <pr-number> --json mergeCommit --jq .mergeCommit.oid)
git push origin vX.Y.Z
```

Then create the GitHub Release. Its notes are the body of the version's entry in [`CHANGELOG.md`](../../CHANGELOG.md), without the `##` heading, saved to a temporary file outside the repository:

```
gh release create vX.Y.Z --title vX.Y.Z --notes-file <notes-file>
```

Attach the builds to the release when there are any.

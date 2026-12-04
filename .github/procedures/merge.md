# Merge procedure

This document describes how Claude merges a pull request and carries out every step that follows the merge: checking the issue, updating `main`, deleting the branch and, for a release, creating the version. The rules of a merge are defined in [`pull_request.md`](../conventions/pull_request.md).

A merge starts only on the user's explicit order, following the "Who decides" rules in [`task.md`](task.md). The user gives it by typing `/merge` in Claude Code, optionally followed by the number of the pull request, or by asking for the merge in plain words. The command runs the skill [`SKILL.md`](../../.claude/skills/merge/SKILL.md), which only points to this document. Either way, this procedure applies from its first step.

## 1. Find the pull request

The pull request is the one given with the order. Otherwise, it is the pull request of the current branch:

```
gh pr view --json number,title,headRefName,isDraft,state
```

If the current branch is `main` or has no open pull request, list the open pull requests with `gh pr list` and ask the user which one to merge.

Its source branch gives its kind:

| Source branch           | Kind                                                     |
|-------------------------|----------------------------------------------------------|
| `chore/release-X.Y.Z`   | Release pull request (see [`release.md`](release.md))    |
| `build/setup-project`   | Setup pull request (see [`setup.md`](setup.md))          |
| Any other branch        | Task pull request (see [`task.md`](task.md))             |

## 2. Check that it is ready

The pull request must be open, not a draft, and its branch up to date with `main` (see [`branch.md`](../conventions/branch.md)). If the branch is behind `main`, update it as described in [`branch.md`](../conventions/branch.md), push it, and tell the user before going on.

Read the commits of the pull request:

```
gh pr view <pr-number> --json commits --jq '.commits[] | .messageHeadline, .messageBody'
```

If one of them is a breaking change, with a `!` after its type or scope or a `BREAKING CHANGE:` footer (see [`commit.md`](../conventions/commit.md)), while the title of the pull request has no `!`, stop: tell the user which commit, and do not merge. The title becomes the commit on `main`, and the release reads only that title to compute the version (see [`pull_request.md`](../conventions/pull_request.md)).

For a task pull request, read the issue it closes:

```
gh pr view <pr-number> --json closingIssuesReferences --jq '.closingIssuesReferences[].number'
gh issue view <issue-number> --json title,body
```

Check every "Done when" condition of the issue against the changes of the pull request. If one is not met, stop: tell the user which one, and do not merge.

## 3. Merge

Squash-merge the pull request, following [`pull_request.md`](../conventions/pull_request.md). The commit message on `main` is the title of the pull request followed by its number, which must follow [`commit.md`](../conventions/commit.md):

```
gh pr merge <pr-number> --squash --subject "<pr-title> (#<pr-number>)" --delete-branch
```

Claude Code asks the user to confirm the command before it runs. If the user declines, stop there.

## 4. Check the issue

For a task pull request, check that the issue is closed and that its card is in **Done** on the project board:

```
gh issue view <issue-number> --json state,projectItems --jq '.state, (.projectItems[] | .status.name)'
```

If the issue is still open, close it with `gh issue close <issue-number>`. If its card is not in **Done**, move it as described in [Moving a card](task.md#moving-a-card).

## 5. Update main and delete the branch

Update `main` and delete the local branch, as described in [`branch.md`](../conventions/branch.md). `git pull` keeps the remote-tracking branches whose branch was deleted on GitHub, such as `origin/<branch>`: `git fetch --prune` removes them. `gh pr merge --delete-branch` may already have deleted the local branch: delete it only if `git branch --list <branch>` still prints it.

```
git switch main
git pull
git fetch --prune
git branch -D <branch>
```

## 6. Create the version

Only for a release pull request or the setup pull request: merging it is the user's agreement to create the version. Tag its merge commit and publish its GitHub Release, as in step 5 of [`release.md`](release.md). For the setup pull request, the version is `0.1.0`, and the setup then continues at step 7 of [`setup.md`](setup.md).

For a task pull request, the task is finished, as described in step 7 of [`task.md`](task.md).

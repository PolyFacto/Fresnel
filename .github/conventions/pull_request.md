# Pull request convention

This document describes how a pull request is opened, reviewed and merged. The rules for `main` and the branch strategy are defined in [`branch.md`](branch.md).

## Scope of a PR

- One PR = one topic: a feature, a fix, a refactor. Unrelated changes go in separate PRs.
- Keep PRs small. If a feature is large, split it into several PRs that each leave `main` in a working state, as defined in [`branch.md`](branch.md).
- The source branch follows the naming rules in [`branch.md`](branch.md) and targets `main`.

## Title

The PR title follows the commit convention in [`commit.md`](commit.md), because PRs are squash-merged and the title becomes the commit message on `main`.

```
feat(ui): add a reset button to the settings
fix(save): prevent crash when save file is empty
```

When a commit of the PR is a breaking change (see [`commit.md`](commit.md)), the title carries the `!` as well, since it becomes the commit on `main` and the release reads only that title to compute the version (see [`version.md`](version.md)):

```
refactor(config)!: rename the settings keys
```

## Description

Fill in the PR template ([`pull_request_template.md`](../pull_request_template.md)). At minimum the description must say:

- what the PR changes and why;
- how it was tested;
- which issue it relates to, using `Closes #12` so the issue closes automatically on merge.

For visible changes, add a screenshot, GIF or short video. It is the fastest way to review them.

## Draft PRs

Open the PR as a draft when the work is still in progress or when early feedback is wanted. Mark it "Ready for review" only once the checklist below is complete.

## Checklist before review

- [ ] The project builds and runs.
- [ ] The change was tested by running the project, not only by reading the code.
- [ ] No debug code, temporary logs or leftover test assets.
- [ ] Large binary assets are tracked with Git LFS.
- [ ] Documentation is updated if behaviour or conventions changed.
- [ ] The branch is up to date with `main`.

## Review

- Every PR is reviewed before merging. On a solo project, do a self-review of the full diff on GitHub before merging: it catches more than you would expect.
- Review comments are resolved by the author once addressed, or answered if the author disagrees.
- Prefer pushing new commits during review rather than force-pushing, so reviewers can see what changed since their last pass.

## Merging

- A pull request is merged only on the user's explicit order, given after they tested it. In Claude Code, the permission rules of [`settings.json`](../../.claude/settings.json) make `gh pr merge` always ask the user for confirmation before it runs.
- In Claude Code, typing `/merge` is an explicit order to merge. Whatever the form of the order, Claude merges following [`merge.md`](../procedures/merge.md), which owns the steps before and after the merge.
- Merge with **Squash and merge** so `main` keeps one clean commit per PR.
- Check that the final squash commit message still follows [`commit.md`](commit.md) before confirming.
- Delete the branch after merging.

# Branch convention

`main` always works: nobody commits or pushes to it directly. `main` has no technical protection on the free GitHub plan for a private repository. In Claude Code, the hook [`protect_main.ps1`](../../.claude/hooks/protect_main.ps1) blocks committing while the current branch is `main` and pushing to `main`. A person using Git directly is not affected: for them, this rule is the only thing that protects `main`. This single rule drives everything else in this document.

## Strategy

The project uses a simple GitHub Flow:

- `main` is the only long-lived branch. It is always in a working state: it builds and the project runs. This is what "working state" means in every document.
- All work happens on short-lived branches created from `main`.
- A branch returns to `main` only through a pull request (see [`pull_request.md`](pull_request.md)), once the work is finished and tested.

There is no `develop` or `release` branch. Releases are marked with tags on `main` (see [`version.md`](version.md)).

## Naming

```
<type>/<short-description>
<type>/<issue-number>-<short-description>
```

- `type` is one of the commit types defined in [`commit.md`](commit.md).
- `short-description` is in English, lowercase, with words separated by hyphens, and stays short (2 to 5 words).
- When the branch addresses an issue, put its number first.

Examples:

```
feat/settings-reset
improve/14-jump-height
fix/18-empty-save-crash
assets/settings-icons
refactor/config-loader
docs/branch-convention
```

## Lifecycle

1. Update `main` locally: `git switch main && git pull`.
2. Create the branch: `git switch -c feat/settings-reset`.
3. Commit following [`commit.md`](commit.md). Push the branch early and open a draft PR if the work will take more than a day.
4. Keep the branch up to date with `main`, especially before asking for review: update `main` as in step 1, switch back to the branch, then run `git merge main`. Never rebase a pushed branch: a rebase rewrites its commits and needs a force-push.
5. Merge through the PR, following the merge rules in [`pull_request.md`](pull_request.md).
6. Delete the local branch as well: `git switch main && git pull && git fetch --prune && git branch -D feat/settings-reset`. The `git fetch --prune` removes the remote-tracking branches whose branch was deleted on GitHub, such as `origin/feat/settings-reset`, which `git pull` keeps. The `-D` is needed because after a squash merge, Git does not recognise the branch as merged.

## Good practices

- One branch = one topic. Unrelated work noticed along the way gets its own issue and its own branch, as described in [`task.md`](../procedures/task.md).
- Keep branches short-lived: a few days at most. The longer a branch lives, the harder the merge.
- For large features, split the work into several branches and PRs that each leave `main` in a working state. Unfinished features can be hidden behind a flag until they are ready.
- Never reuse a branch after it has been merged. Start a new one from `main`.

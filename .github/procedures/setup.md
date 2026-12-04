# Setup procedure

This document describes how Claude guides the user from a clone of the template to the first task of a new project, step by step. It applies when the user asks how to get started, in the template or in a repository created from it.

Claude goes through the steps in order, one at a time: it explains what the step does, runs what it can run itself, tells the user what they have to do, and waits for them before moving to the next step. It skips the steps that are already done.

## 1. Check the prerequisites

The prerequisites are the ones listed at the top of [`setup.ps1`](../scripts/setup.ps1), along with PowerShell 7, which runs it. Check each one and, for each one missing, give the user its install link. Commands that ask for input, such as `gh auth login` or `gh auth refresh -s project`, are run by the user in their own terminal.

## 2. Find where things stand

Check, in this order:

- If `gh repo view --json isTemplate --jq .isTemplate` prints `true`, the repository is the template itself: continue at step 3.
- If a pull request from the branch `build/setup-project` is open (`gh pr list --head build/setup-project`), the setup script has run: continue at step 5.
- If a pull request from the branch `build/setup-project` is merged (`gh pr list --head build/setup-project --state merged`) but the tag `v0.1.0` does not exist yet (`git ls-remote --tags origin v0.1.0` prints nothing), the first version is not created: continue at step 6.
- If a pull request from the branch `build/setup-project` is merged and the tag `v0.1.0` exists, the project is set up: go to [Already set up](#already-set-up).
- Otherwise, the repository was created from the template and is not set up yet: continue at step 4.

## 3. Create the project repository

Only in the template. Ask the user for:

- the name of the repository;
- its owner: the same owner as the template, so that [`setup.ps1`](../scripts/setup.ps1) can copy its project board, otherwise the script creates an empty board;
- its visibility: private or public.

Then create it from the parent folder of the clone, so that the new clone sits next to the template's:

```
gh repo create <owner>/<name> --template <template-owner>/<template-name> --<visibility> --clone
```

`<visibility>` is `private` or `public`, as the user chose.

Check that the new clone contains `CLAUDE.md`. GitHub copies the template in the background, so the clone can be made before the copy ends and be empty. If `CLAUDE.md` is missing, wait a few seconds, delete the new folder, which then holds only an empty clone, clone it again with `gh repo clone <owner>/<name>`, and check again. The rest happens in the new repository: tell the user to open Claude Code in the new folder and to ask again how to get started, in a new conversation. This conversation ends here.

## 4. Run the setup script

Only in a repository created from the template, on `main` with a clean working tree. The user runs the script in their own terminal, because it asks questions and waits for the board workflows to be set up by hand:

```
pwsh .github/scripts/setup.ps1
```

Before they run it, tell them what it will ask for: the project name and the workflows to enable on the board page it opens. What each step does is described at the top of [`setup.ps1`](../scripts/setup.ps1). If the script stops with an error, ask the user for its output, fix the cause with them, and have them run it again: it skips what is already done.

## 5. Merge the setup pull request

The script ends by opening a pull request that writes the project name in [`CLAUDE.md`](../../CLAUDE.md), and replaces [`README.md`](../../README.md) and [`CHANGELOG.md`](../../CHANGELOG.md) with the project's. The new changelog has a single entry, `0.1.0`, which names the template version the project was created from. The user checks its diff on GitHub, then orders the merge, by typing `/merge` or in plain words. Merge the pull request following [`merge.md`](merge.md): it also updates `main`, deletes the local branch and creates version `0.1.0`, as described in step 6.

## 6. Create version 0.1.0

The setup pull request is the release pull request of version `0.1.0` (see [`version.md`](../conventions/version.md)): merging it is the user's agreement to create the version. Tag its merge commit and publish the GitHub Release, as in step 5 of [`release.md`](release.md).

## 7. Describe the project

The first paragraph of [`CLAUDE.md`](../../CLAUDE.md) gives the project name: the project adds what it is to that paragraph. This is a design decision: ask the user what the project is, and write nothing they did not say. It is the first task of the project and follows [`task.md`](task.md), in a new conversation.

## Already set up

Explain to the user how work happens in the project: every task starts from an issue and follows [`task.md`](task.md), one task per conversation. If the first paragraph of [`CLAUDE.md`](../../CLAUDE.md) still gives only the project name, suggest describing the project first (step 7). Otherwise, ask them what they want to work on first.

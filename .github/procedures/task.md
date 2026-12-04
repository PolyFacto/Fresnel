# Task procedure

This document describes how a task goes from an issue to a merged pull request. Each step refers to the convention that owns the rules it relies on, instead of repeating them. The status transitions of the project board (see [`issue.md`](../conventions/issue.md)) are defined here.

One issue = one branch = one pull request = one conversation.

Release pull requests are the only ones without an issue: they follow [`release.md`](release.md) instead of this procedure. The setup pull request, which creates version `0.1.0`, is one of them (see [`setup.md`](setup.md)).

## Who decides

- **Issues.** When the user asks for an issue, create it. When the issue is Claude's own idea, propose it and create it only once the user agrees.
- **Plan.** Work on an issue starts with a plan that the user approves (see step 2).
- **Merge.** See [`pull_request.md`](../conventions/pull_request.md). The user can give the order by typing `/merge` in Claude Code: Claude never starts it on its own (see [`merge.md`](merge.md)).
- **Versions.** Claude chooses the version number following [`version.md`](../conventions/version.md) and proposes when to create a version. The user starts the release procedure by typing `/release` in Claude Code: Claude never starts it on its own. The tag and the release are created only once the user agrees: merging the release pull request gives that agreement (see [`release.md`](release.md)).
- **Design.** Design decisions (what the project is and does) belong to the user. When the design is unclear, missing or still a draft, ask instead of inventing.
- **Project layout.** Adding a documentation domain or kind (see [`documentation.md`](../conventions/documentation.md)), adding a top-level folder or changing its purpose, and adding a file that fits no place or several places in [`repository.md`](../conventions/repository.md) need the user's agreement.

Everything else (branches, commits, pull request titles and descriptions) is handled without asking, following the conventions.

## 1. Start from an issue

Every task has its own issue on GitHub. If it does not exist yet, create it following [`issue.md`](../conventions/issue.md) and the "Who decides" rules above. Note its number (for example `#4`) and move its card to **In Progress** on the project board (see [Moving a card](#moving-a-card)).

## 2. Propose a plan

Before any change, present the plan to the user: what will be done, which files will be created or modified, and the open questions. Wait for the user's explicit approval before creating the branch. If the plan changes along the way, present it again.

## 3. Create the branch

Create a branch from an up-to-date `main`, named following [`branch.md`](../conventions/branch.md), with the issue number in its name (for example `feat/4-settings-reset`).

## 4. Work and commit

Work toward the "Done when" conditions of the issue. They define when the task is finished: nothing less, and nothing more.

When the work splits into independent parts, run them in parallel with subagents, following [`agent.md`](../conventions/agent.md).

Commit following [`commit.md`](../conventions/commit.md). If something unrelated comes up along the way (a bug, an idea, a refactor), do not handle it here: report it to the user and propose a new issue for it following [`issue.md`](../conventions/issue.md), then carry on.

If the task turns out to be bigger than expected, stop and propose a split to the user: what this branch will deliver, and new issues for the rest. Once the user agrees, update the current issue to cover only what this branch will deliver, and create the new issues.

## 5. Open the pull request

Push the branch and open a pull request following [`pull_request.md`](../conventions/pull_request.md), linked to the issue so that merging closes it.

Linking the pull request moves the issue's card to **In Progress** automatically, if it was not there already.

## 6. Review and merge

Review following [`pull_request.md`](../conventions/pull_request.md). A subagent can review the diff independently, following [`agent.md`](../conventions/agent.md). Once the user orders the merge, by typing `/merge` or in plain words, follow [`merge.md`](merge.md): it owns every step of the merge, from checking the "Done when" conditions of the issue to deleting the local branch.

Merging closes the issue, and the project board moves its card to **Done** automatically.

## 7. End the task

Once [`merge.md`](merge.md) is done, the task is finished, and so is the conversation: the next task starts again at step 1, in a new conversation.

## Interrupted work

If a task is paused before its pull request is merged, leave a comment on the issue describing where things stand, and move its card back to **Todo** (see [Moving a card](#moving-a-card)). Whoever picks it up next starts from that comment and the existing branch.

## Moving a card

The commands below move an issue's card to a given status of the project board, the one named after the repository (see [`issue.md`](../conventions/issue.md), which also gives the `gh` scope they need). They work the same in Bash and in PowerShell. Replace each `<placeholder>` with the value given by the commands before it: `<status>` is the name of a status on the board, written exactly as it appears there (for example `In Progress`).

1. Get the owner and the name of the repository:

   ```
   gh repo view --json owner,name --jq '.owner.login + " " + .name'
   ```

2. Get the number of the board, then its identifier:

   ```
   gh project list --owner <owner> --format json --jq '.projects[] | select(.title == "<repository name>") | .number'
   gh project view <board-number> --owner <owner> --format json --jq '.id'
   ```

3. Get the identifier of the `Status` field, then the identifier of the option of the status:

   ```
   gh project field-list <board-number> --owner <owner> --format json --jq '.fields[] | select(.name == "Status") | .id'
   gh project field-list <board-number> --owner <owner> --format json --jq '.fields[] | select(.name == "Status") | .options[] | select(.name == "<status>") | .id'
   ```

4. Get the identifier of the issue's card. When the issue is already on the board, this command returns its existing card. Otherwise, it adds the issue to the board first:

   ```
   gh project item-add <board-number> --owner <owner> --url https://github.com/<owner>/<repository name>/issues/<issue-number> --format json --jq '.id'
   ```

5. Move the card:

   ```
   gh project item-edit --id <item-id> --project-id <board-id> --field-id <field-id> --single-select-option-id <option-id>
   ```

6. Check the new status of the card:

   ```
   gh issue view <issue-number> --json projectItems --jq '.projectItems[] | select(.title == "<repository name>") | .status.name'
   ```

## Project board workflows

The automatic moves above rely on the built-in workflows of the project board, set up as follows:

| Workflow                         | Setting                                          |
|----------------------------------|--------------------------------------------------|
| Item added to project            | Set Status to **Todo**                           |
| Item reopened                    | Set Status to **Todo**                           |
| Pull request linked to issue     | Set Status to **In Progress**                    |
| Item closed                      | Set Status to **Done**                           |
| Pull request merged              | Set Status to **Done**                           |
| Auto-close issue                 | Close the issue when its Status is set to Done   |
| Auto-add to project              | The repository, with the filter `is:issue`       |
| Auto-add sub-issues to project   | Default settings                                 |

GitHub has no API to change these workflows, only to read whether they are enabled. [`setup.ps1`](../scripts/setup.ps1) lists the ones still disabled, opens the board's workflow page and checks them once they are set up by hand.

## Releases

Releasing a version is not part of this loop. When to create one is described in [`version.md`](../conventions/version.md), and how in [`release.md`](release.md), which the user starts with the `/release` command.

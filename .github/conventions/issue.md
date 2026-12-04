# Issue convention

This document describes how an issue is written, whether it is created in the GitHub interface or from the command line. How an issue is then worked on is described in [`task.md`](../procedures/task.md).

## Before creating an issue

Search the existing issues, open and closed, to avoid duplicates:

```
gh issue list --state all --search "<keywords>"
```

If a matching issue exists, comment on it instead of opening a new one.

Creating an issue follows the "Who decides" rules in [`task.md`](../procedures/task.md).

## Size

One issue must be small enough to be handled in one branch, one pull request and one conversation. If it is not, split it into several issues and mention the related ones in the Notes field of each.

## Type

Every issue uses one of the templates in `.github/ISSUE_TEMPLATE/`. Pick the one whose label matches the work, using the label descriptions in [`labels.yml`](../config/labels.yml).

## Writing the issue

The templates are the single source of truth for the structure of an issue.

In the GitHub interface, fill in the form: the title prefix, the fields and the label are applied by the template.

From the command line (`gh`, API), the form is not used and nothing is applied automatically. Reproduce the template by hand:

- **Title**: start with the `title` prefix defined in the template, followed by a short description in English.
- **Body**: one `### <label>` heading per field of the template, in the same order. Fill in every required field. For an optional field with nothing to say, write `_No response_`, as GitHub does for forms. For a dropdown, use one of its options exactly as written.
- **Labels**: apply the labels listed in the template's `labels` key, and a priority label (see [Priority](#priority)).

Example, from the command line:

```
gh issue create \
  --title "[Feature] Reset button in the settings" \
  --body-file issue-body.md \
  --label "c<feature>" \
  --label "p<medium>" \
  --project "<repository name>"
```

## Project board

Every issue is added to the project board that has the same name as the repository, with the status **Todo**. The available statuses are defined on the board itself.

Adding an issue to the project from the command line requires the `project` scope on the `gh` token:

```
gh auth refresh -s project
```

## Priority

Every issue carries exactly one priority label. From the most to the least urgent: `p<urgent>`, `p<high>`, `p<medium>` and `p<low>`. They are defined, with their colours, in [`labels.yml`](../config/labels.yml). The priority is a label rather than a field of the project board, so that it shows next to the title in the issue list.

GitHub shows the labels of an issue sorted by name. Type labels are written `c<type>` (category) and priority labels `p<priority>`, so that the type always comes before the priority. On the command line, `<` and `>` are special characters: always put these names in quotes.

In the GitHub interface, open the issue and pick the label under **Labels**, in the sidebar. To change the priority, remove the old label in the same place.

From the command line, add the label when creating the issue (see the example above), or on an existing issue:

```
gh issue edit <issue-number> --add-label "p<high>"
```

To change the priority, remove the old label in the same command:

```
gh issue edit <issue-number> --remove-label "p<medium>" --add-label "p<high>"
```

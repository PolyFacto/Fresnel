#Requires -Version 7
<#
.SYNOPSIS
    Sets up the GitHub side of a repository created from the template.

.DESCRIPTION
    Run it once from the local clone, right after "Use this template":

        pwsh .github/scripts/setup.ps1

    It can be run again safely: each step skips what is already done.

    0. Prerequisites: stops if Git, Git LFS or the GitHub CLI is missing, and
       runs "git lfs install" when Git LFS is not enabled yet, so that the
       files listed in .gitattributes are stored with Git LFS.
    1. Repository settings: squash merge only, the PR title becomes the squash
       commit title, branches are deleted after merge, no wiki
       (see .github/conventions/pull_request.md).
    2. Project board: a board named after the repository, copied from the board
       of the template repository so that its statuses and its workflows come
       along, then linked to the repository
       (see .github/conventions/issue.md).
    3. Board workflows: GitHub has no API to set them, so the script lists the
       ones still disabled, opens the board's workflow page and checks them
       again once they are set up by hand (see .github/procedures/task.md).
    4. Labels: runs the Sync labels workflow (see .github/config/labels.yml).
    5. Project name: asks for the project name (the repository name when left
       empty), writes it in the first paragraph of CLAUDE.md, replaces the
       template's README.md with the project's, replaces the template's
       CHANGELOG.md with the project's, whose 0.1.0 entry names the template
       version the project was created from
       (see .github/conventions/version.md), then commits on a new branch
       and opens a pull request to merge (see .github/conventions/branch.md),
       whose body fills in .github/pull_request_template.md.
       Skipped in the template repository itself.

    Requires Git (https://git-scm.com/downloads), Git LFS
    (https://git-lfs.com), the GitHub CLI (https://cli.github.com) logged in
    with the "project" scope, and a clean working tree on main.
#>

$ErrorActionPreference = 'Stop'

function Invoke-Gh {
    $output = & gh @args
    if ($LASTEXITCODE -ne 0) {
        throw "gh $($args -join ' ') failed."
    }
    return $output
}

function Invoke-Git {
    $output = & git @args
    if ($LASTEXITCODE -ne 0) {
        throw "git $($args -join ' ') failed."
    }
    return $output
}

function Write-Step([string] $message) {
    Write-Host "`n==> $message" -ForegroundColor Cyan
}

# Prerequisites

if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
    throw 'Git is not installed: https://git-scm.com/downloads'
}

& git lfs version *> $null
if ($LASTEXITCODE -ne 0) {
    throw 'Git LFS is not installed: https://git-lfs.com'
}

# Git LFS needs its filter, which stores the files listed in .gitattributes as
# pointers, and its pre-push hook in the clone, which uploads them on push.
$lfsFilter = & git config --get filter.lfs.process
$prePush = Invoke-Git rev-parse --git-path hooks/pre-push
$lfsHook = (Test-Path $prePush) -and (Select-String -Path $prePush -Pattern 'git lfs' -SimpleMatch -Quiet)

if ($lfsFilter -and $lfsHook) {
    Write-Host 'Git LFS is enabled.'
}
else {
    Invoke-Git lfs install | Out-Null
    Write-Host 'Git LFS enabled: filter set for the user, hooks installed in this clone.'
}

if (-not (Get-Command gh -ErrorAction SilentlyContinue)) {
    throw 'The GitHub CLI (gh) is not installed: https://cli.github.com'
}

& gh auth status *> $null
if ($LASTEXITCODE -ne 0) {
    throw 'gh is not logged in. Run: gh auth login'
}

if ((& gh auth status 2>&1 | Out-String) -notmatch "'project'") {
    Write-Host 'The "project" scope is missing, gh will ask to add it.'
    Invoke-Gh auth refresh -s project
}

$repo = Invoke-Gh api 'repos/{owner}/{repo}' | ConvertFrom-Json
$owner = $repo.owner.login
$name = $repo.name

Write-Host "Setting up $owner/$name"

# 1. Repository settings

Write-Step 'Repository settings'

Invoke-Gh repo edit "$owner/$name" `
    --enable-squash-merge `
    --enable-merge-commit=false `
    --enable-rebase-merge=false `
    --delete-branch-on-merge `
    --enable-wiki=false | Out-Null

Invoke-Gh api -X PATCH "repos/$owner/$name" `
    -f squash_merge_commit_title=PR_TITLE `
    -f squash_merge_commit_message=COMMIT_MESSAGES | Out-Null

Write-Host 'Squash merge only, PR title as commit title, branches deleted after merge, no wiki.'

# 2. Project board

Write-Step 'Project board'

$boards = (Invoke-Gh project list --owner $owner --limit 200 --format json | ConvertFrom-Json).projects
$board = $boards | Where-Object { $_.title -eq $name } | Select-Object -First 1

if ($board) {
    $number = $board.number
    Write-Host "The board ""$name"" already exists (#$number)."
}
else {
    $template = $repo.template_repository
    $source = if ($template) {
        $boards | Where-Object { $_.title -eq $template.name } | Select-Object -First 1
    }

    if ($source) {
        $number = Invoke-Gh project copy $source.number `
            --source-owner $owner `
            --target-owner $owner `
            --title $name `
            --format json --jq '.number'
        Write-Host "Board ""$name"" (#$number) copied from the board ""$($source.title)""."
    }
    else {
        $number = Invoke-Gh project create --owner $owner --title $name --format json --jq '.number'
        Write-Warning "No template board to copy: the board ""$name"" (#$number) was created empty. Check its statuses and workflows on GitHub."
    }
}

$linked = Invoke-Gh api graphql `
    -F owner=$owner `
    -F name=$name `
    -f query='query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) { projectsV2(first: 50) { nodes { number } } } }' `
    --jq '.data.repository.projectsV2.nodes[].number'

if ($linked -contains "$number") {
    Write-Host "Board #$number is already linked to $owner/$name."
}
else {
    Invoke-Gh project link $number --owner $owner --repo "$owner/$name" | Out-Null
    Write-Host "Board #$number linked to $owner/$name."
}

# 3. Board workflows

Write-Step 'Board workflows'

# GitHub has no API to change the workflows of a board, only to read whether
# they are enabled. The expected settings mirror the "Project board workflows"
# section of .github/procedures/task.md.
$expected = [ordered]@{
    'Item added to project'          = 'Set Status to Todo'
    'Item reopened'                  = 'Set Status to Todo'
    'Pull request linked to issue'   = 'Set Status to In Progress'
    'Item closed'                    = 'Set Status to Done'
    'Pull request merged'            = 'Set Status to Done'
    'Auto-close issue'               = 'Close the issue when its Status is set to Done'
    'Auto-add to project'            = "Repository $name, filter is:issue"
    'Auto-add sub-issues to project' = 'Default settings'
}

$boardInfo = Invoke-Gh project view $number --owner $owner --format json | ConvertFrom-Json

$statuses = Invoke-Gh project field-list $number --owner $owner --format json `
    --jq '.fields[] | select(.name == "Status") | .options[].name'
$missingStatuses = @('Todo', 'In Progress', 'Done') | Where-Object { $statuses -notcontains $_ }
if ($missingStatuses) {
    Write-Warning "The Status field of the board lacks: $($missingStatuses -join ', '). Add them on the board."
}

function Get-DisabledWorkflows {
    $enabled = Invoke-Gh api graphql `
        -F id=$($boardInfo.id) `
        -f query='query($id: ID!) { node(id: $id) { ... on ProjectV2 { workflows(first: 50) { nodes { name enabled } } } } }' `
        --jq '.data.node.workflows.nodes[] | select(.enabled) | .name'
    return @($expected.Keys | Where-Object { $enabled -notcontains $_ })
}

$disabled = Get-DisabledWorkflows

while ($disabled.Count -gt 0) {
    Write-Host "These workflows still have to be enabled on $($boardInfo.url)/workflows:"
    foreach ($workflow in $disabled) {
        Write-Host "  - ${workflow}: $($expected[$workflow])" -ForegroundColor Yellow
    }
    Write-Host 'For each one: select it, click Edit, apply the setting, then Save and turn on workflow.'
    Start-Process "$($boardInfo.url)/workflows"

    $answer = Read-Host 'Press Enter once done to check again, or type "skip" to finish later'
    if ($answer -eq 'skip') {
        Write-Warning 'Board workflows not finished. Run this script again to check them.'
        break
    }
    $disabled = Get-DisabledWorkflows
}

if ($disabled.Count -eq 0) {
    Write-Host 'All board workflows are enabled.'
}

# 4. Labels

Write-Step 'Labels'

Invoke-Gh workflow run sync-labels.yml --repo "$owner/$name" | Out-Null
Write-Host 'Sync labels workflow started. Follow it with: gh run list --workflow sync-labels.yml'

# 5. Project name

Write-Step 'Project name'

$branch = 'build/setup-project'
$root = Invoke-Git rev-parse --show-toplevel
$setupPr = Invoke-Gh pr list --repo "$owner/$name" --head $branch --state open --json url --jq '.[].url'
$mergedPr = Invoke-Gh pr list --repo "$owner/$name" --head $branch --state merged --json url --jq '.[].url'

if ($repo.is_template) {
    Write-Host 'This repository is the template: the project name is set in the repositories made from it.'
}
elseif ($setupPr) {
    Write-Host "The project name is waiting in the pull request $setupPr. Go back to Claude Code and ask how to get started: it continues following .github/procedures/setup.md."
}
elseif ($mergedPr) {
    Write-Host "The project name is already set, by the pull request $mergedPr."
}
else {
    if ((Invoke-Git branch --show-current) -ne 'main') {
        throw 'Switch to main first: git switch main'
    }
    if (Invoke-Git status --porcelain) {
        throw 'The working tree has uncommitted changes. Commit or stash them first.'
    }
    Invoke-Git pull --ff-only | Out-Null

    # The body of the pull request is the pull request template, with these
    # sections filled in. A section set to $null is removed, the others are
    # kept as written.
    $sections = [ordered]@{
        'What does this PR do?' = 'Writes the project name in `CLAUDE.md`, and replaces the template''s `README.md` and `CHANGELOG.md` with the project''s. The new changelog has a single entry, `0.1.0`: merging this pull request creates version `0.1.0` (see `.github/procedures/setup.md`).'
        'Related issue'         = 'None: opened by `.github/scripts/setup.ps1`.'
        'How was it tested?'    = 'Check the diff of `CLAUDE.md`, `README.md` and `CHANGELOG.md` on GitHub.'
        'Screenshots / video'   = $null
    }
    $prTemplateFile = Join-Path $root '.github/pull_request_template.md'
    $prTemplate = [IO.File]::ReadAllText($prTemplateFile) -replace "`r`n", "`n"
    $filled = @()
    $body = foreach ($part in [regex]::Split($prTemplate, '(?m)^(?=## )')) {
        $heading = if ($part -match '\A## ([^\n]+)') { $Matches[1].Trim() }
        if ($heading -and $sections.Contains($heading)) {
            $filled += $heading
            if ($null -ne $sections[$heading]) {
                "## $heading`n`n$($sections[$heading])`n`n"
            }
        }
        else {
            $part
        }
    }
    $missing = $sections.Keys | Where-Object { $null -ne $sections[$_] -and $filled -notcontains $_ }
    if ($missing) {
        throw "The pull request template has no section $($missing -join ', '): update the sections of the setup pull request in this script."
    }
    $body = ($body -join '').TrimEnd() + "`n"

    $projectName = (Read-Host "Project name [$name]").Trim()
    if (-not $projectName) {
        $projectName = $name
    }

    # Replace the title and the first paragraph, which describe the template.
    $claudeFile = Join-Path $root 'CLAUDE.md'
    $intro = "# $projectName`n`n$projectName is a project made with Claude.`n`n"
    $template = [IO.File]::ReadAllText($claudeFile)
    $claude = $template -replace '\A# [^\n]*\n\n[^\n]*\n\n', $intro.Replace('$', '$$')
    if ($claude -eq $template) {
        throw 'CLAUDE.md does not start with a title and a paragraph: nothing was changed.'
    }
    [IO.File]::WriteAllText($claudeFile, $claude)

    # The template's README.md describes the template: replace it with the project's.
    $readmeFile = Join-Path $root 'README.md'
    $readme = @(
        "# $projectName"
        ''
        "$projectName is a project made with Claude."
        ''
        '## Get started'
        ''
        'Clone this repository, open [Claude Code](https://claude.com/claude-code) in it and ask:'
        ''
        '> How do I get started?'
        ''
    ) -join "`n"
    [IO.File]::WriteAllText($readmeFile, $readme)

    # The template's CHANGELOG.md lists the versions of the template: replace it
    # with the project's, whose first entry names the template version the
    # project was created from (see .github/conventions/version.md).
    $changelogFile = Join-Path $root 'CHANGELOG.md'
    $templateVersion = if (Test-Path $changelogFile) {
        $latest = Select-String -Path $changelogFile -Pattern '^## (\S+) - ' | Select-Object -First 1
        if ($latest) { $latest.Matches[0].Groups[1].Value }
    }
    $templateRepo = $repo.template_repository.full_name
    $createdFrom = if (-not $templateRepo) { '' }
    elseif ($templateVersion) { " from $templateRepo $templateVersion" }
    else { " from $templateRepo" }
    $changelog = @(
        '# Changelog'
        ''
        "All the versions of $projectName, newest first. Their format is defined in [``version.md``](.github/conventions/version.md), and each entry is written by a release pull request, following [``release.md``](.github/procedures/release.md)."
        ''
        "## 0.1.0 - $(Get-Date -Format 'yyyy-MM-dd')"
        ''
        '### Build'
        ''
        "- set up the project$createdFrom"
        ''
    ) -join "`n"
    [IO.File]::WriteAllText($changelogFile, $changelog)

    Invoke-Git switch -c $branch | Out-Null
    Invoke-Git add $claudeFile $readmeFile $changelogFile
    Invoke-Git commit -m 'build: set up the project' -m 'Created by .github/scripts/setup.ps1.' | Out-Null
    Invoke-Git push -u origin $branch | Out-Null

    $setupPr = Invoke-Gh pr create --repo "$owner/$name" --base main --head $branch `
        --title 'build: set up the project' --body $body

    Write-Host "Project name written in CLAUDE.md, README.md and CHANGELOG.md, in the pull request $setupPr."
    Write-Host "The clone is on the branch ${branch}."
}

Write-Step 'Done'
Write-Host 'Next: go back to Claude Code in this folder and ask how to get started: it continues following .github/procedures/setup.md.'

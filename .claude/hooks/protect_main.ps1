#Requires -Version 7
<#
.SYNOPSIS
    Blocks Claude Code from committing on main or pushing to it.

.DESCRIPTION
    PreToolUse hook of Claude Code, run before every Bash and PowerShell
    command (see .claude/settings.json). It reads the command from the hook
    input and stops it, with exit code 2, when one of its commands would:

    - run "git commit" while the current branch is main;
    - run "git push" in a way that updates main: no refspec while on main,
      a refspec whose destination is main, or --all, --branches or --mirror.

    The current branch is read in the directory of the command, following the
    "cd" and "git switch" that come before it in the same command line.
    A command split over several lines with a line continuation (a backslash
    at the end of a line in Bash, a backtick in PowerShell) is read as one
    command. Everything else goes through, such as pushing a tag from main
    (see .github/procedures/release.md). The rule it enforces is written in
    .github/conventions/branch.md.
#>

$ErrorActionPreference = 'Stop'

$mainBranch = 'main'

# Removes the text of Bash heredocs (<<EOF ... EOF) and PowerShell here-strings
# (@' ... '@), such as a commit message or a pull request body: it is data,
# not commands, and may quote commands such as "git commit".
function Remove-HereDocument([string] $text) {
    $text = [regex]::Replace($text, "<<-?[ \t]*(['`"]?)(\w+)\1([^\n]*)\n[\s\S]*?\n[ \t]*\2[ \t]*\r?(?=\n|$)", '$3')
    return [regex]::Replace($text, "@(['`"])\r?\n[\s\S]*?\r?\n\1@", "''")
}

# Joins the lines of a command split with a line continuation, so that it is
# read as one command. The continuation character depends on the shell: a
# backslash in Bash, where a backtick may close a command substitution, and a
# backtick in PowerShell, where a backslash may end a path such as C:\.
function Join-ContinuedLine([string] $text, [string] $shell) {
    switch ($shell) {
        'Bash' { return [regex]::Replace($text, '\\\r?\n', '') }
        'PowerShell' { return [regex]::Replace($text, '`\r?\n', ' ') }
    }
    return $text
}

# Splits a command line into its simple commands, each one a list of words.
# Quotes group words. Shell operators (&&, ||, ;, |, &), parentheses, braces,
# backticks and new lines end a command: line continuations must be joined
# before, with Join-ContinuedLine.
function Split-Command([string] $text) {
    $separators = ';', '|', '&', '(', ')', '{', '}', '`', "`n", "`r"
    $commands = [System.Collections.Generic.List[object]]::new()
    $words = [System.Collections.Generic.List[string]]::new()
    $word = [System.Text.StringBuilder]::new()
    $inWord = $false
    $quote = $null

    foreach ($char in $text.ToCharArray()) {
        $char = [string] $char
        if ($quote) {
            if ($char -eq $quote) { $quote = $null } else { [void] $word.Append($char) }
            continue
        }
        if ($char -eq '"' -or $char -eq "'") {
            $quote = $char
            $inWord = $true
            continue
        }
        if ([string]::IsNullOrWhiteSpace($char) -or $char -in $separators) {
            if ($inWord) {
                $words.Add($word.ToString())
                [void] $word.Clear()
                $inWord = $false
            }
            if ($char -in $separators -and $words.Count) {
                $commands.Add($words.ToArray())
                $words.Clear()
            }
            continue
        }
        [void] $word.Append($char)
        $inWord = $true
    }
    if ($inWord) { $words.Add($word.ToString()) }
    if ($words.Count) { $commands.Add($words.ToArray()) }

    return , $commands
}

# Turns a path given to cd or git -C into a full path. Git Bash paths such as
# /e/folder are converted to e:/folder on Windows.
function Resolve-Directory([string] $path, [string] $base) {
    if ($IsWindows -and $path -match '^/([a-zA-Z])(/.*)?$') {
        $path = "$($Matches[1]):$($Matches[2])/"
    }
    if ($path.StartsWith('~')) {
        $path = $HOME + $path.Substring(1)
    }
    return [System.IO.Path]::GetFullPath($path, $base)
}

function Get-Branch([string] $directory) {
    if (-not $branches.ContainsKey($directory)) {
        $branches[$directory] = & git -C $directory symbolic-ref --short -q HEAD 2>$null
    }
    return $branches[$directory]
}

# Returns the branch a "git switch" or "git checkout" moves to, or $null when
# it does not move to a branch (for example "git checkout -- file").
function Get-SwitchTarget([string] $subcommand, [string[]] $arguments, [string] $directory) {
    $positional = @()
    for ($i = 0; $i -lt $arguments.Count; $i++) {
        $argument = $arguments[$i]
        if ($argument -eq '--') { return $null }
        if ($argument -in '-c', '-C', '--create', '--force-create', '-b', '-B', '--orphan') {
            return $arguments[$i + 1]
        }
        if (-not $argument.StartsWith('-')) { $positional += $argument }
    }
    if ($positional.Count -eq 0) { return $null }
    $target = $positional[0]
    if ($subcommand -eq 'checkout') {
        & git -C $directory show-ref --verify -q "refs/heads/$target" 2>$null
        if ($LASTEXITCODE -ne 0) { return $null }
    }
    return $target
}

function Test-PushUpdatesMain([string[]] $arguments, [string] $branch) {
    $positional = @()
    $tags = $false
    for ($i = 0; $i -lt $arguments.Count; $i++) {
        $argument = $arguments[$i]
        if ($argument -in '--all', '--branches', '--mirror') { return $true }
        if ($argument -eq '--tags') { $tags = $true; continue }
        if ($argument -in '--repo', '-o', '--push-option', '--receive-pack', '--exec') { $i++; continue }
        if ($argument.StartsWith('-')) { continue }
        $positional += $argument
    }

    # Without a refspec, git pushes the current branch, or only the tags with --tags.
    $refspecs = @($positional | Select-Object -Skip 1)
    if ($refspecs.Count -eq 0) {
        return (-not $tags) -and $branch -eq $mainBranch
    }

    foreach ($refspec in $refspecs) {
        $parts = $refspec.TrimStart('+') -split ':', 2
        $destination = $parts[-1]
        # A lone ":" pushes every branch that also exists on the remote.
        if ($refspec -match '^\+?:$') { return $true }
        if ($destination -in 'HEAD', '@') { $destination = $branch }
        if (($destination -replace '^(refs/)?heads/', '') -eq $mainBranch) { return $true }
    }
    return $false
}

# Returns the reasons to block a command line, read from the directory of the
# hook input.
function Get-BlockReason([string] $text) {
    $directory = $hookInput.cwd
    $branches = @{}
    $reasons = @()

    foreach ($words in (Split-Command $text)) {
        # Skip leading environment variable assignments, such as FOO=bar git push.
        $start = 0
        while ($start -lt $words.Count -and $words[$start] -match '^[A-Za-z_]\w*=') { $start++ }
        if ($start -ge $words.Count) { continue }

        $program = [System.IO.Path]::GetFileNameWithoutExtension($words[$start])
        $arguments = @($words | Select-Object -Skip ($start + 1))

        if ($program -in 'cd', 'chdir', 'pushd', 'Set-Location', 'sl', 'Push-Location') {
            $path = $arguments | Where-Object { -not $_.StartsWith('-') } | Select-Object -First 1
            if ($path) { $directory = Resolve-Directory $path $directory }
            continue
        }
        if ($program -ne 'git') { continue }

        # Skip the options of git itself, such as -C <path> or -c <name>=<value>.
        $gitDirectory = $directory
        $i = 0
        while ($i -lt $arguments.Count -and $arguments[$i].StartsWith('-')) {
            if ($arguments[$i] -ceq '-C') {
                $gitDirectory = Resolve-Directory $arguments[$i + 1] $gitDirectory
                $i += 2
            }
            elseif ($arguments[$i] -in '-c', '--git-dir', '--work-tree', '--namespace', '--config-env') { $i += 2 }
            else { $i++ }
        }
        if ($i -ge $arguments.Count) { continue }

        $subcommand = $arguments[$i]
        $subArguments = @($arguments | Select-Object -Skip ($i + 1))
        $branch = Get-Branch $gitDirectory

        switch ($subcommand) {
            { $_ -in 'switch', 'checkout' } {
                $target = Get-SwitchTarget $subcommand $subArguments $gitDirectory
                if ($target) { $branches[$gitDirectory] = $target }
            }
            'commit' {
                if ($branch -eq $mainBranch) {
                    $reasons += "Committing on $mainBranch is not allowed: create a branch first."
                }
            }
            'push' {
                if (Test-PushUpdatesMain $subArguments $branch) {
                    $reasons += "Pushing to $mainBranch is not allowed: push a branch and open a pull request."
                }
            }
        }
    }
    return $reasons
}

$hookInput = [Console]::In.ReadToEnd() | ConvertFrom-Json
$commandLine = [string] $hookInput.tool_input.command

try {
    # The command line is checked as written, then with its line continuations
    # joined. Joining catches a command split over several lines; the reading
    # as written catches a command that joining would hide, such as one that
    # follows a comment ending with the continuation character.
    $text = Remove-HereDocument $commandLine
    $joined = Join-ContinuedLine $text $hookInput.tool_name
    $reasons = @(Get-BlockReason $text)
    if ($joined -ne $text) { $reasons += Get-BlockReason $joined }
}
catch {
    # When the command cannot be checked, block it only if it may commit or push.
    if ($commandLine -match '\b(commit|push)\b') {
        [Console]::Error.WriteLine("protect_main.ps1 could not check this command: $_")
        exit 2
    }
    exit 0
}

if ($reasons) {
    $reasons += 'See .github/conventions/branch.md.'
    [Console]::Error.WriteLine(($reasons | Select-Object -Unique) -join "`n")
    exit 2
}
exit 0

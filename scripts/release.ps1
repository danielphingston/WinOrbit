# Releases WinOrbit: sets its version, checks everything, commits, tags and pushes. GitHub then builds and publishes the
# installer (.github/workflows/release.yml).
#   release.ps1 0.3.0            does all of it
#   release.ps1 0.3.0 -DryRun    everything except the commit, the tag and the push
param([Parameter(Mandatory)][string]$Version, [switch]$DryRun)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw 'version must look like 0.3.0' }
$tag = "winorbit-v$Version"
$toml = "$PWD\plugins\winorbit\Cargo.toml"

if (git status --porcelain) { throw 'commit or undo your changes first' }
if (-not $DryRun) {
    # only the fork: its programs must never end up in a WinRust release
    if ("$(git remote get-url origin)" -notmatch 'github\.com[/:]danielphingston/WinOrbit(\.git)?$') { throw 'origin is not danielphingston/WinOrbit' }
    if ((git branch --show-current) -ne 'main') { throw 'not on main' }
    git fetch -q origin main; if ($LASTEXITCODE) { throw 'git fetch failed' }
    git merge-base --is-ancestor origin/main HEAD
    if ($LASTEXITCODE) { throw 'main on GitHub has commits that are missing here: merge origin/main first' }
}
if (git tag -l $tag) { throw "$tag exists already" }

$text = [IO.File]::ReadAllText($toml)
[IO.File]::WriteAllText($toml, ([regex]'(?m)^version = "[^"]*"').Replace($text, "version = `"$Version`"", 1))
try {
    Push-Location plugins\winorbit
    try { cargo update --workspace --offline } finally { Pop-Location } # its own entry in Cargo.lock
    if ($LASTEXITCODE) { throw 'cargo update failed' }
    # what GitHub checks first
    foreach ($check in 'check-zh-tw.py', 'check-adr-lines.py') {
        python -X utf8 "$PSScriptRoot\$check"
        if ($LASTEXITCODE) { throw "$check failed" }
    }
    & "$PSScriptRoot\check.ps1"
    if ($LASTEXITCODE) { throw 'the checks failed' }
} catch {
    git checkout -q -- plugins/winorbit/Cargo.toml plugins/winorbit/Cargo.lock
    throw
}
if ($DryRun) {
    git diff --stat
    git checkout -q -- plugins/winorbit/Cargo.toml plugins/winorbit/Cargo.lock
    Write-Host "dry run: $tag would be released"
    return
}
if (git status --porcelain) { git commit -q -a -m "WinOrbit $Version"; if ($LASTEXITCODE) { throw 'git commit failed' } }
git tag -a $tag -m "WinOrbit $Version"
git push -q --atomic origin main $tag # both or neither
if ($LASTEXITCODE) { throw "git push failed. The commit and the tag $tag exist only here" }
Write-Host "pushed $tag. GitHub builds and publishes it now"

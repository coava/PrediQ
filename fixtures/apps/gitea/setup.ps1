# Start the local Gitea and seed it with synthetic users, repositories and issues
# (all content written for PrediQ). Safe to rerun: existing repositories are skipped.
# Held out: mine and score it, but never run teachers on it or train on it.
# Gitea: http://localhost:8083
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$Base = "http://localhost:8083"

# Local-only secrets, kept in a gitignored .env next to compose.yaml.
if (-not (Test-Path .env)) {
    $rand = { param($n) -join ((48..57) + (65..90) + (97..122) | Get-Random -Count $n | ForEach-Object { [char]$_ }) }
    Set-Content .env "SECRET_KEY=$(& $rand 48)`nINTERNAL_TOKEN=$(& $rand 60)`nADMIN_PASSWORD=$(& $rand 24)"
}
$envFile = @{}
Get-Content .env | ForEach-Object { $k, $v = $_ -split "=", 2; $envFile[$k] = $v }
$admin = "prediq-admin"   # "admin" is a reserved name in Gitea

docker compose up -d
if ($LASTEXITCODE -ne 0) { throw "docker compose failed. Is Docker Desktop running?" }

Write-Host "Waiting for Gitea on $Base ..."
$ready = $false
for ($i = 0; $i -lt 60; $i++) {
    try {
        if ((Invoke-WebRequest "$Base/api/healthz" -UseBasicParsing -TimeoutSec 5).StatusCode -eq 200) { $ready = $true; break }
    } catch { }
    Start-Sleep 3
}
if (-not $ready) { throw "Gitea did not start. Check: docker compose logs gitea" }

# The admin account comes from Gitea's CLI; it fails harmlessly when it exists.
docker compose exec -T -u git gitea gitea admin user create --admin --username $admin `
    --password $envFile.ADMIN_PASSWORD --email "$admin@example.test" --must-change-password=false 2>$null | Out-Null

$auth = "Basic " + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("${admin}:$($envFile.ADMIN_PASSWORD)"))
# Admin API call; -As acts as another user (Gitea's Sudo header), so issues and
# comments show their real authors.
function Invoke-Gitea([string] $Method, [string] $Path, $Body = $null, [string] $As = "") {
    $headers = @{ Authorization = $auth }
    if ($As) { $headers.Sudo = $As }
    $call = @{ Method = $Method; Uri = "$Base/api/v1$Path"; Headers = $headers; ContentType = "application/json" }
    if ($null -ne $Body) { $call.Body = [Text.Encoding]::UTF8.GetBytes(($Body | ConvertTo-Json -Depth 6)) }
    Invoke-RestMethod @call
}
function Test-Gitea([string] $Path) {
    try { Invoke-Gitea GET $Path | Out-Null; $true } catch { $false }
}
if (-not (Test-Gitea "/user")) {
    throw "Cannot sign in as $admin. Check: docker compose exec -u git gitea gitea admin user list"
}

# --- People and the organization -------------------------------------------------
$people = @{
    iris  = "Iris Okafor"; jonah = "Jonah Brandt"; kim = "Kim Sato"
    lena  = "Lena Varga";  milo  = "Milo Reyes";   nora = "Nora Lindqvist"
}
foreach ($u in $people.Keys) {
    if (-not (Test-Gitea "/users/$u")) {
        $pw = -join ((48..57) + (97..122) | Get-Random -Count 20 | ForEach-Object { [char]$_ })
        Invoke-Gitea POST "/admin/users" @{ username = $u; full_name = $people[$u]; email = "$u@example.test"
            password = $pw; must_change_password = $false } | Out-Null
    }
}
if (-not (Test-Gitea "/orgs/tilecraft")) {
    Invoke-Gitea POST "/orgs" @{ username = "tilecraft"; full_name = "Tilecraft"; visibility = "public"
        description = "A small studio making grid puzzle games."; website = "" } | Out-Null
}

# --- Content ----------------------------------------------------------------------
$labels = @(
    @{ name = "bug"; color = "#d73a4a"; description = "Something does not work" },
    @{ name = "feature"; color = "#0e8a16"; description = "A new capability" },
    @{ name = "docs"; color = "#0075ca"; description = "Documentation only" },
    @{ name = "help wanted"; color = "#e4b429"; description = "Extra attention is welcome" }
)
$milestones = @("v1.0", "v1.1")
$said = @(
    "I can reproduce this on the latest build.",
    "Thanks, that explains it. I will send a patch this week.",
    "Could you attach the level file that triggers it?",
    "This would help a lot for the daily puzzles.",
    "Closing, fixed by the last release.",
    "I looked into this and the cause is in the move history."
)
# Issue: title, author, labels, assignee, milestone (0 none), comment authors, closed.
$repos = [ordered]@{
    "tilecraft/engine" = @{ description = "Puzzle board engine: grids, moves, undo and scoring."; issues = @(
        @("Undo stack loses the last move after resume", "jonah", @("bug"), "iris", 2, @("kim", "iris"), $false),
        @("Add hint cost to the scoring API", "lena", @("feature"), "kim", 2, @("milo"), $false),
        @("Board renderer flickers on high refresh screens", "milo", @("bug"), "iris", 1, @("iris"), $true),
        @("Document the move validation rules", "nora", @("docs", "help wanted"), "", 0, @(), $false),
        @("Support hexagonal grids", "kim", @("feature"), "", 0, @("jonah", "lena", "kim"), $false),
        @("Crash when the grid has zero columns", "iris", @("bug"), "jonah", 1, @("jonah"), $true),
        @("Expose a seed for reproducible shuffles", "jonah", @("feature"), "kim", 1, @(), $true),
        @("Benchmark move generation on large boards", "lena", @("help wanted"), "", 0, @("milo"), $false),
        @("Typo in the README build steps", "nora", @("docs"), "nora", 0, @(), $true),
        @("Rotate pieces with keyboard shortcuts", "milo", @("feature"), "iris", 2, @("nora", "milo"), $false)
    ) }
    "tilecraft/levels" = @{ description = "Level packs and the level file format."; issues = @(
        @("Level 37 has two solutions", "kim", @("bug"), "lena", 1, @("lena"), $false),
        @("Winter pack: ten new grids", "lena", @("feature"), "lena", 2, @("iris", "kim"), $false),
        @("Validate level files in CI", "iris", @("feature", "help wanted"), "", 0, @(), $false),
        @("Describe the tile codes in the format guide", "nora", @("docs"), "nora", 1, @("jonah"), $false),
        @("Level 12 cannot be finished after the last change", "milo", @("bug"), "kim", 1, @("kim"), $true),
        @("Rename the tutorial pack", "jonah", @("docs"), "", 0, @(), $true)
    ) }
    "tilecraft/website" = @{ description = "The studio website and the player guide."; issues = @(
        @("Broken link on the download page", "nora", @("bug"), "milo", 1, @("milo"), $false),
        @("Add a press kit page", "milo", @("feature"), "", 2, @(), $false),
        @("Player guide: explain hint scoring", "kim", @("docs"), "nora", 2, @("lena", "nora"), $false),
        @("Footer shows last year", "iris", @("bug"), "milo", 1, @(), $true),
        @("Translate the guide into Spanish", "lena", @("feature", "help wanted"), "", 0, @("jonah"), $false)
    ) }
    "iris/dotfiles" = @{ description = "Editor and shell settings."; issues = @() }
    "jonah/recipes" = @{ description = "Recipes I keep coming back to."; issues = @() }
    # The leading comma keeps a one-issue list a list (PowerShell flattens @(@(...))).
    "kim/sketches" = @{ description = "Rough ideas for new puzzle mechanics."; issues = @(
        , @("Idea: tiles that swap colours every third move", "kim", @(), "", 0, @("iris"), $false)
    ) }
}

foreach ($full in $repos.Keys) {
    $owner, $name = $full -split "/"
    $spec = $repos[$full]
    if (Test-Gitea "/repos/$full") { Write-Host "exists: $full"; continue }
    $repo = @{ name = $name; description = $spec.description; auto_init = $true; readme = "Default"; default_branch = "main" }
    if ($owner -eq "tilecraft") { Invoke-Gitea POST "/orgs/tilecraft/repos" $repo | Out-Null }
    else { Invoke-Gitea POST "/admin/users/$owner/repos" $repo | Out-Null }
    if ($spec.issues.Count -eq 0) { Write-Host "created: $full"; continue }

    # Everyone may open and comment on issues; the org's repositories get assignable members.
    foreach ($u in $people.Keys) {
        if ($u -ne $owner) { Invoke-Gitea PUT "/repos/$full/collaborators/$u" @{ permission = "write" } | Out-Null }
    }
    $labelIds = @{}
    $milestoneIds = @{}
    if ($owner -eq "tilecraft") {
        foreach ($l in $labels) { $labelIds[$l.name] = (Invoke-Gitea POST "/repos/$full/labels" $l).id }
        $m = 0
        foreach ($t in $milestones) { $m++; $milestoneIds[$m] = (Invoke-Gitea POST "/repos/$full/milestones" @{ title = $t; description = "Release $t" }).id }
    }
    $n = 0
    foreach ($i in $spec.issues) {
        $title, $author, $issueLabels, $assignee, $milestone, $commenters, $closed = $i
        $issue = @{ title = $title; body = "$title.`n`nSeen on the current main branch." }
        if ($issueLabels.Count -gt 0) { $issue.labels = @($issueLabels | ForEach-Object { $labelIds[$_] }) }
        if ($assignee) { $issue.assignees = @($assignee) }
        if ($milestone -gt 0) { $issue.milestone = $milestoneIds[$milestone] }
        $made = Invoke-Gitea POST "/repos/$full/issues" $issue $author
        $c = 0
        foreach ($who in $commenters) {
            Invoke-Gitea POST "/repos/$full/issues/$($made.number)/comments" @{ body = $said[($n + $c) % $said.Count] } $who | Out-Null
            $c++
        }
        if ($closed) { Invoke-Gitea PATCH "/repos/$full/issues/$($made.number)" @{ state = "closed" } | Out-Null }
        $n++
    }
    Write-Host "created: $full with $n issues"
}

Write-Host "Gitea ready at $Base (admin user: $admin, password in .env)"
Write-Host "Mine it: .\scripts\learn\exp9-record-sitemap.ps1 -Site gitea"

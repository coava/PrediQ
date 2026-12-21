# Experiment 9b: run propose on every task mined from one page or a whole site
# (learning notes 8, 9 and 10). Compares repeated labels (needs structure) with unique ones.
# -Name is a page folder under target\learn\sites, or a pattern such as igood/*.
# Examples:
#   .\scripts\learn\exp9-run-tasks.ps1 -Name igood-home
#   .\scripts\learn\exp9-run-tasks.ps1 -Name igood/* -Provider openai
#   .\scripts\learn\exp9-run-tasks.ps1 -Name igood-home -Provider nvidia
param(
    [Parameter(Mandatory)] [string] $Name,
    [ValidateSet("local", "openai", "nvidia")] [string] $Provider = "local",
    [string] $Model,
    [int] $Attempts = 3,
    [int] $Limit = 0
)
. (Join-Path $PSScriptRoot "common.ps1")

if (-not $Model -and $Provider -eq "openai") { $Model = "gpt-6.3-astra" }
if (-not $Model -and $Provider -eq "nvidia") { $Model = "nvidia/nemotron-3.5-super-vl-120b-a12b" }
$pages = @(Get-Item (Join-Path $Out "sites\$Name") -ErrorAction SilentlyContinue |
    Where-Object { $_.PSIsContainer -and (Test-Path (Join-Path $_.FullName "snapshot.json")) } |
    Sort-Object FullName)
if ($pages.Count -eq 0) { throw "No mined pages match $Name. Run exp9-record-site.ps1 or exp9-record-sitemap.ps1 first." }

$tag = if ($Model) { "$Provider-$($Model -replace '[\\/:]', '_')" } else { $Provider }
$extra = @("--provider", $Provider, "--attempts", "$Attempts")
if ($Model) { $extra += @("--model", $Model) }

$results = @()
$count = 0
foreach ($page in $pages) {
    $snapshot = Join-Path $page.FullName "snapshot.json"
    $log = Join-Path $page.FullName "runs-$tag.jsonl"
    Remove-Item $log -ErrorAction SilentlyContinue
    $tasks = @(Get-Content (Join-Path $page.FullName "tasks.jsonl") | ForEach-Object { $_ | ConvertFrom-Json })
    if ($tasks.Count -eq 0) { continue }
    if ($pages.Count -gt 1) { Write-Host "== $($page.Name)" }
    foreach ($t in $tasks) {
        if ($Limit -gt 0 -and $count -ge $Limit) { break }
        $count++
        $answer = Join-Path $page.FullName $t.answer
        $before = if (Test-Path $log) { @(Get-Content $log).Count } else { 0 }
        $query = & $P $snapshot $answer @extra --log $log 2>$null
        $after = if (Test-Path $log) { @(Get-Content $log).Count } else { 0 }
        # No new log line means the run failed before logging (for example an HTTP error).
        $run = if ($after -gt $before) { Get-Content $log -Tail 1 | ConvertFrom-Json } else { $null }
        $ok = [bool]$query
        $used = if ($run) { $run.attempts.Count } else { 0 }
        $results += [pscustomobject]@{ Label = $t.label; Repeats = $t.repeats; Verified = $ok; Attempts = $used }
        $mark = if ($ok) { "ok  " } elseif ($run) { "FAIL" } else { "ERR " }
        Write-Host ("{0} attempts={1} repeats={2,-2} {3} {4}" -f $mark, $used, $t.repeats, $t.tag, $t.label)
    }
    if ($Limit -gt 0 -and $count -ge $Limit) { break }
}

Write-Host ""
foreach ($kind in @(@{ N = "repeated label"; F = { $_.Repeats -gt 1 } }, @{ N = "unique label"; F = { $_.Repeats -eq 1 } })) {
    $set = @($results | Where-Object $kind.F)
    if ($set.Count -eq 0) { continue }
    $ok = @($set | Where-Object Verified)
    $first = @($set | Where-Object { $_.Verified -and $_.Attempts -eq 1 })
    Write-Host ("{0,-15} verified {1}/{2}  first-try {3}/{2}" -f $kind.N, $ok.Count, $set.Count, $first.Count)
}
$errors = @($results | Where-Object { $_.Attempts -eq 0 }).Count
if ($errors -gt 0) { Write-Host "$errors task(s) ended with an error before any attempt (ERR): check the server or API key." }
Write-Host "Runs logged as runs-$tag.jsonl in each page folder ($($pages.Count) page(s))."

# Experiment 9c: compare models task by task (learning notes 8, 9 and 9a).
# Reads every runs-*.jsonl written by exp9-run-tasks.ps1 for one page and shows,
# per task, the attempt each model verified on (1-3) or x for a failure.
# The coverage lines answer: how many tasks would two teachers label together?
# Example: .\scripts\learn\exp9-compare.ps1 -Name igood-home
param([Parameter(Mandatory)] [string] $Name)
$ErrorActionPreference = "Stop"
$site = Join-Path (Resolve-Path (Join-Path $PSScriptRoot "..\..")) "target\learn\sites\$Name"
$logs = @(Get-ChildItem (Join-Path $site "runs-*.jsonl") -ErrorAction SilentlyContinue)
if ($logs.Count -eq 0) { throw "No runs for $Name. Run exp9-run-tasks.ps1 first." }

# source name -> (target id -> attempts used, or 0 when not verified)
$sources = [ordered]@{}
foreach ($file in $logs) {
    $name = $file.BaseName -replace '^runs-', ''
    $byTask = @{}
    foreach ($line in Get-Content $file) {
        $run = $line | ConvertFrom-Json
        $id = $run.record.targets[0]
        $byTask[$id] = if ($run.query) { $run.attempts.Count } else { 0 }
    }
    $sources[$name] = $byTask
}

$tasks = Get-Content (Join-Path $site "tasks.jsonl") | ForEach-Object { $_ | ConvertFrom-Json }
$names = @($sources.Keys)
# Columns are letters; the legend below maps them to full model names.
$letters = for ($i = 0; $i -lt $names.Count; $i++) { [string][char](65 + $i) }
Write-Host ("{0,-8} {1}  task" -f "repeats", (($letters | ForEach-Object { "{0,-3}" -f $_ }) -join ""))
$solvedBy = @{}
$ranBy = @{}
foreach ($t in $tasks) {
    $cells = foreach ($n in $names) {
        if (-not $sources[$n].ContainsKey($t.id)) { "{0,-3}" -f "-" }
        elseif ($sources[$n][$t.id] -gt 0) { "{0,-3}" -f $sources[$n][$t.id] }
        else { "{0,-3}" -f "x" }
    }
    $solvedBy[$t.id] = @($names | Where-Object { $sources[$_][$t.id] -gt 0 })
    $ranBy[$t.id] = @($names | Where-Object { $sources[$_].ContainsKey($t.id) })
    Write-Host ("{0,-8} {1}  {2} {3}" -f $t.repeats, ($cells -join ""), $t.tag, $t.label)
}
Write-Host "(1-3 = verified on that attempt, x = failed, - = not run)"

Write-Host ""
for ($i = 0; $i -lt $names.Count; $i++) {
    $n = $names[$i]
    $ran = $sources[$n].Count
    $ok = @($sources[$n].Values | Where-Object { $_ -gt 0 }).Count
    $first = @($sources[$n].Values | Where-Object { $_ -eq 1 }).Count
    Write-Host ("{0}  {1,-48} verified {2}/{3}  first-try {4}/{3}" -f $letters[$i], $n, $ok, $ran, $first)
}
$run = @($tasks | Where-Object { $ranBy[$_.id].Count -gt 0 })
$notRun = $tasks.Count - $run.Count
$any = @($run | Where-Object { $solvedBy[$_.id].Count -gt 0 }).Count
$none = @($run | Where-Object { $solvedBy[$_.id].Count -eq 0 })
Write-Host ("tasks run by at least one model: {0}/{1} ({2} not run yet)" -f $run.Count, $tasks.Count, $notRun)
Write-Host ("of those, solved by at least one: {0}/{1}   failed by every model that ran them: {2}" -f $any, $run.Count, $none.Count)
if ($none.Count -gt 0) {
    Write-Host "Failed everywhere (inspect by hand; some may be impossible to tell apart):"
    $none | ForEach-Object { Write-Host ("  {0} {1} {2}" -f $_.answer, $_.tag, $_.label) }
}

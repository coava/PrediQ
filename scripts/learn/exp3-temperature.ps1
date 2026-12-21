# Experiment 3: temperature and variety (learning note 3).
# Low temperature: the same answer every time, good for using the model.
# GRPO needs a group of *different* answers to compare, so training samples hotter.
param([int] $Runs = 8, [double[]] $Temperatures = @(0, 1.0))
. (Join-Path $PSScriptRoot "common.ps1")

foreach ($t in $Temperatures) {
    $log = Join-Path $Out "temperature-$t.jsonl"
    Remove-Item $log -ErrorAction SilentlyContinue
    for ($i = 1; $i -le $Runs; $i++) {
        Invoke-Propose @("--attempts", "1", "--temperature", "$t", "--log", $log) | Out-Null
        Write-Host -NoNewline "."
    }
    Write-Host ""
    $first = Read-Runs $log | ForEach-Object { $_.attempts[0] }
    $distinct = ($first.response | Sort-Object -Unique).Count
    $verified = ($first | Where-Object { $_.verdict.verdict -eq "verified" }).Count
    Write-Host "temperature=$t  distinct answers=$distinct / $Runs  verified=$verified / $Runs"
}
Write-Host "Answers are in $Out\temperature-*.jsonl"

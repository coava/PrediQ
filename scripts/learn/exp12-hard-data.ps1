# Experiment 12b: build a training set weighted toward the hardest tasks: those the
# reference model (-Model) did not verify on its first attempt. It contains
#   every verified final answer from the development pages and their hard variants,
#   the hardest tasks' final answers a second time, and
#   the hardest tasks' repair conversations (loss on the verified last reply only).
# Held-out sites and NVIDIA output are refused by the sft example, as in exp8.
# Writes target\learn\sft-hard.jsonl for exp11-train-qwen4.ps1 -Data.
# Example: .\scripts\learn\exp12-hard-data.ps1 -Model q4sft1-e1
param(
    [string] $Model = "q4sft1-e1"
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root
$sites = Join-Path $Root "target\learn\sites"
$tmp = Join-Path $Root "target\learn\sft-parts"
New-Item -ItemType Directory -Force $tmp | Out-Null
$tag = "local-$Model"

$parts = [ordered]@{
    "all finals"   = @("--mode", "final")
    "hard finals"  = @("--mode", "final", "--hard", $tag)
    "hard repairs" = @("--mode", "repair", "--hard", $tag)
}
$rows = [ordered]@{}
foreach ($name in $parts.Keys) {
    $file = Join-Path $tmp (($name -replace " ", "-") + ".jsonl")
    $sftArgs = @($file, $sites) + $parts[$name]
    cargo run --quiet -p prediq-assist --example sft -- @sftArgs | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sft failed for $name" }
    $rows[$name] = @(Get-Content $file | Where-Object { $_.Trim() })
}
# A one-attempt repair conversation is the same as its final answer: keep real repairs.
$rows["hard repairs"] = @($rows["hard repairs"] | Where-Object { ($_ | ConvertFrom-Json).metadata.attempts -gt 1 })
if ($rows["hard finals"].Count -eq 0) {
    throw "No hard tasks for $Model. Run exp9-run-tasks.ps1 -Name hard/* -Model $Model first."
}

$out = Join-Path $Root "target\learn\sft-hard.jsonl"
$all = @($rows.Values | ForEach-Object { $_ })
[IO.File]::WriteAllLines($out, [string[]] $all)
foreach ($name in $rows.Keys) { Write-Host ("{0,-13} {1}" -f $name, $rows[$name].Count) }
Write-Host "total         $($all.Count) -> $out"
Write-Host "Train (stop llama-server first):"
Write-Host "  .\scripts\learn\exp11-train-qwen4.ps1 -Name q4sft2 -Data sft-hard -Epochs 1"

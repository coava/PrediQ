# Experiment 8: build a supervised fine-tuning dataset from your run logs (notes 9, 9a, 12).
# Keeps verified runs only, re-verifies each label on its snapshot, refuses NVIDIA output
# and held-out sites (geostem, forum, gitea, wiki), and removes duplicate labels.
# Example: .\scripts\learn\exp8-sft.ps1            (final answers only)
#          .\scripts\learn\exp8-sft.ps1 -Mode repair (whole conversations, failures weight 0)
#          .\scripts\learn\exp8-sft.ps1 -Exclude igood-home (also drop these folders)
param(
    [ValidateSet("final", "repair")] [string] $Mode = "final",
    [string[]] $Exclude = @()
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root
$sites = Join-Path $Root "target\learn\sites"
$out = Join-Path $Root "target\learn\sft-$Mode.jsonl"
if (-not (Test-Path $sites)) { throw "No run logs yet. Run exp9-run-tasks.ps1 first." }

$extra = @($Exclude | ForEach-Object { "--exclude", $_ })
cargo run --quiet -p prediq-assist --example sft -- $out $sites --mode $Mode @extra
if ($LASTEXITCODE -ne 0) { throw "sft conversion failed" }

$rows = @(Get-Content $out | ForEach-Object { $_ | ConvertFrom-Json })
Write-Host ""
Write-Host "Examples by model:"
$rows | Group-Object { $_.metadata.model } | ForEach-Object { Write-Host ("  {0,-24} {1}" -f $_.Name, $_.Count) }
if ($rows.Count -gt 0) {
    $first = $rows[0]
    Write-Host ""
    Write-Host "First example: $($first.messages.Count) messages, roles:" (($first.messages | ForEach-Object { if ($null -ne $_.weight) { "$($_.role)(w=$($_.weight))" } else { $_.role } }) -join ", ")
    Write-Host "Trained reply:" $first.messages[-1].content.Substring(0, [Math]::Min(160, $first.messages[-1].content.Length))
}
Write-Host "Dataset: $out"

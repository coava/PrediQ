# Experiment 12a: make hard variants of the development pages (woo, igood). Each copies
# the block around a task's target into another named region of the page, so the page
# holds an exact copy and only a scope by owner can find the target (spec section 8.2).
# Writes page folders to target\learn\sites\hard. Held-out sites are never used.
# Then run the model and the teacher on them (see scripts\learn\README.md, exp12).
# Example: .\scripts\learn\exp12-harden.ps1
param(
    [int] $PerPage = 4,
    [switch] $Force
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root
$out = Join-Path $Root "target\learn\sites\hard"
if ((Test-Path $out) -and -not $Force) {
    throw "$out exists (with any runs logged in it). Use -Force to delete and remake it."
}
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue

$pages = @("woo", "igood") | ForEach-Object {
    Get-ChildItem (Join-Path $Root "target\learn\sites\$_") -Directory -ErrorAction SilentlyContinue |
        Where-Object { Test-Path (Join-Path $_.FullName "tasks.jsonl") } |
        ForEach-Object { $_.FullName }
}
if (-not $pages) { throw "No mined development pages. Run exp9-record-sitemap.ps1 -Site woo first." }

cargo run --quiet -p prediq-assist --example harden -- $out @pages --per-page $PerPage
if ($LASTEXITCODE -ne 0) { throw "harden failed" }
Write-Host "Next: .\scripts\learn\exp9-run-tasks.ps1 -Name hard/* -Model q4sft1-e1"

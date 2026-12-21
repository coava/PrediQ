# Experiment 9a: turn a page of your own site into tasks (learning notes 5 and 9).
# Records the page with headless Chrome (read-only, no clicks), then mines
# single-element find tasks into target\learn\sites\<Name>.
# Example: .\scripts\learn\exp9-record-site.ps1 -Url https://igood.us/ -Name igood-home
param(
    [Parameter(Mandatory)] [string] $Url,
    [Parameter(Mandatory)] [string] $Name,
    [int] $Max = 40
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root

$site = Join-Path $Root "target\learn\sites\$Name"
if (Test-Path $site) { throw "$site exists. Pick a new -Name or delete the folder." }
$recording = Join-Path $site "recording"
New-Item -ItemType Directory -Force $site | Out-Null

cargo run --quiet --locked --example record -- $Url $recording
if ($LASTEXITCODE -ne 0) { throw "recording failed" }
cargo run --quiet -p prediq-assist --example mine -- (Join-Path $recording "snapshot.json") $site --max $Max
if ($LASTEXITCODE -ne 0) { throw "mining failed" }
Write-Host "Tasks: $site\tasks.jsonl  (run: .\scripts\learn\exp9-run-tasks.ps1 -Name $Name)"

# Shared setup for the learning experiments. Dot-sourced by each exp*.ps1.
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root

$P = Join-Path $Root "target\debug\examples\propose.exe"
$S = "conformance\customers.json"
$A = "conformance\alex.answer.json"
$Out = Join-Path $Root "target\learn"
New-Item -ItemType Directory -Force $Out | Out-Null

# Load KEY=VALUE lines from scripts\.env or the repo root .env into this process.
# Variables already set in the environment win. Values are never printed.
function Import-DotEnv {
    foreach ($path in (Join-Path $Root "scripts\.env"), (Join-Path $Root ".env")) {
        if (-not (Test-Path $path)) { continue }
        foreach ($line in Get-Content $path) {
            $text = $line.Trim()
            if (-not $text -or $text.StartsWith("#")) { continue }
            if ($text.StartsWith("export ")) { $text = $text.Substring(7).Trim() }
            $eq = $text.IndexOf("=")
            if ($eq -lt 1) { continue }
            $name = $text.Substring(0, $eq).Trim()
            $value = $text.Substring($eq + 1).Trim()
            if ($value.Length -ge 2 -and $value[0] -eq $value[-1] -and $value[0] -in '"', "'") {
                $value = $value.Substring(1, $value.Length - 2)
            }
            if (-not (Get-Item "env:$name" -ErrorAction SilentlyContinue)) {
                Set-Item "env:$name" $value
            }
        }
    }
}
Import-DotEnv

try {
    Invoke-RestMethod http://127.0.0.1:8080/health -TimeoutSec 3 | Out-Null
} catch {
    throw "llama-server is not running on port 8080. Start it first (see scripts\learn\README.md)."
}

cargo build --quiet -p prediq-assist --example propose
if ($LASTEXITCODE -ne 0) { throw "build failed" }

# Run one proposal. Returns $true when a verified query was printed.
function Invoke-Propose([string[]] $Arguments) {
    $query = & $P $S $A @Arguments 2>$null
    return [bool]$query
}

# Read a --log file: one object per run.
function Read-Runs([string] $Path) {
    Get-Content $Path | ForEach-Object { $_ | ConvertFrom-Json }
}

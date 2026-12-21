# Run propose with a hosted teacher model (learning note 9a, distillation).
# The key is read from OPENAI_API_KEY or NVIDIA_API_KEY: from scripts\.env (or a
# .env at the repo root), else your user environment (setx). Never paste keys into chat.
# Examples:
#   .\scripts\learn\teacher.ps1 -Provider openai -ListModels
#   .\scripts\learn\teacher.ps1                  (OpenAI gpt-6.3-astra)
#   .\scripts\learn\teacher.ps1 -Provider openai -Model <name>
param(
    [ValidateSet("openai", "nvidia")] [string] $Provider = "openai",
    [string] $Model,
    [switch] $ListModels,
    [int] $Attempts = 3
)
. (Join-Path $PSScriptRoot "common.ps1")

# common.ps1 already loaded .env. Fall back to a key saved with setx.
$var = if ($Provider -eq "openai") { "OPENAI_API_KEY" } else { "NVIDIA_API_KEY" }
if (-not (Get-Item "env:$var" -ErrorAction SilentlyContinue)) {
    $value = [Environment]::GetEnvironmentVariable($var, "User")
    if (-not $value) { throw "$var is not set. Add $var=your-key to scripts\.env" }
    Set-Item "env:$var" $value
}

if ($ListModels) {
    & $P --provider $Provider --list-models
    return
}
# Default teachers: gpt-6.3-astra was the best OpenAI model on the Alex task (2026-12-15).
if (-not $Model -and $Provider -eq "openai") { $Model = "gpt-6.3-astra" }
if (-not $Model -and $Provider -eq "nvidia") { $Model = "nvidia/nemotron-3.5-super-vl-120b-a12b" }
if (-not $Model) { throw "Pass -Model, or -ListModels to see the names." }

$log = Join-Path $Out "teacher-$Provider.jsonl"
& $P $S $A --provider $Provider --model $Model --attempts $Attempts --verbose --log $log
Write-Host "Logged to $log"

# Experiment 11: fine-tune Qwen4-35B-A3B on the same SFT dataset as sft1, with Unsloth
# training directly on the 4-bit GGUF (learning note 14). Layers that do not fit the
# 12 GB GPU stream from system RAM. Writes target\learn\lora\<Name>\lora.gguf.
# Needs Unsloth's UD-Q4_K_XL GGUF in D:\zModels\Qwen\Qwen4-35B-A3B-unsloth-GGUF.
# Run them in this order:
#   .\scripts\learn\exp11-train-qwen4.ps1 -DryRun        (install, load, time 2 examples)
#   .\scripts\learn\exp11-train-qwen4.ps1 -Steps 3       (timing trial: s/step, then stop)
#   .\scripts\learn\exp11-train-qwen4.ps1                (full run, name q4sft1)
# If an earlier epoch had the lower validation loss, export it as <Name>-e<N>:
#   .\scripts\learn\exp11-train-qwen4.ps1 -Export 1      (writes lora\q4sft1-e1\lora.gguf)
# Hard-task data from exp12 (one epoch; later epochs overfit):
#   .\scripts\learn\exp11-train-qwen4.ps1 -Name q4sft2 -Data sft-hard -Epochs 1
param(
    [string] $Name = "q4sft1",
    [string] $Data = "target\learn\sft-final.jsonl",
    [int] $Epochs = 3,
    [int] $MaxLen = 3072,
    [int] $Steps = 0,
    [double] $WeightsGiB = 0,
    [switch] $Experts,
    [switch] $DryRun,
    [int] $Export = 0
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root
# -Data also takes a short name: sft-hard means target\learn\sft-hard.jsonl.
if (-not (Test-Path $Data) -and (Test-Path "target\learn\$Data.jsonl")) { $Data = "target\learn\$Data.jsonl" }
if (-not (Test-Path $Data)) { throw "No dataset at $Data. Run exp8-sft.ps1 first." }
if (-not (Get-Command uv -ErrorAction SilentlyContinue)) { throw "uv is not on PATH." }
if (Get-Process llama-server -ErrorAction SilentlyContinue) {
    throw "llama-server is running and holds GPU memory. Stop it first, then rerun."
}
$out = Join-Path $Root "target\learn\lora\$Name"
$flags = @("--epochs", "$Epochs", "--max-len", "$MaxLen", "--weights-gib", "$WeightsGiB")
if ($Steps -gt 0) { $flags += @("--max-steps", "$Steps"); $out = "$out-trial" }
if ($Experts) { $flags += "--experts" }
if ($DryRun) { $flags += "--dry-run" }
if ($Export -gt 0) {
    $saved = Join-Path $out "epoch-$Export"
    if (-not (Test-Path $saved)) { throw "No saved adapter at $saved." }
    $flags += @("--export", $saved)
    $Name = "$Name-e$Export"
    $out = Join-Path $Root "target\learn\lora\$Name"
}
uv run (Join-Path $PSScriptRoot "sft_unsloth.py") $Data $out @flags
if ($LASTEXITCODE -ne 0) { throw "training failed" }
if ($DryRun -or $Steps -gt 0) { return }

Write-Host ""
Write-Host "Serve it (in its own terminal): .\scripts\learn\serve.ps1 -Qwen4 -Lora $Name"
Write-Host "Then score it with: .\scripts\learn\exp9-run-tasks.ps1 -Name forum/* -Model $Name"

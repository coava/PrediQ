# Experiment 10: fine-tune Qwen3.5-9B with QLoRA on your SFT dataset (learning note 13).
# Trains a LoRA adapter, converts it to GGUF and prints the llama-server command to serve it.
# Needs uv; the first run downloads PyTorch (~3 GB) into uv's cache.
# Examples:
#   .\scripts\learn\exp10-train.ps1 -DryRun        (token counts and split only; seconds)
#   .\scripts\learn\exp10-train.ps1                (train sft1, then convert; ~1-3 hours)
#   .\scripts\learn\exp10-train.ps1 -Name sft2 -Epochs 2
param(
    [string] $Name = "sft1",
    [string] $Data = "target\learn\sft-final.jsonl",
    [string] $Base = "D:\zModels\Qwen\Qwen3.5-9B",
    [int] $Epochs = 3,
    [int] $MaxLen = 4096,
    [string] $LlamaTag = "b13358",
    [switch] $DryRun,
    [switch] $ConvertOnly
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root
if (-not (Test-Path $Data)) { throw "No dataset at $Data. Run exp8-sft.ps1 first." }
if (-not (Get-Command uv -ErrorAction SilentlyContinue)) { throw "uv is not on PATH." }
$out = Join-Path $Root "target\learn\lora\$Name"
$train = Join-Path $PSScriptRoot "sft_lora.py"

if (-not $ConvertOnly) {
    if (-not $DryRun -and (Get-Process llama-server -ErrorAction SilentlyContinue)) {
        throw "llama-server is running and holds GPU memory. Stop it first, then rerun."
    }
    $flags = @("--base", $Base, "--epochs", "$Epochs", "--max-len", "$MaxLen")
    if ($DryRun) { $flags += "--dry-run" }
    uv run $train $Data $out @flags
    if ($LASTEXITCODE -ne 0) { throw "training failed" }
    if ($DryRun) { return }
}

# Convert the PEFT adapter to GGUF with llama.cpp's converter, from the release you run.
$llama = Join-Path $Root "target\learn\llama.cpp"
if (-not (Test-Path (Join-Path $llama "convert_lora_to_gguf.py"))) {
    git clone --quiet --depth 1 --branch $LlamaTag https://github.com/ggml-org/llama.cpp $llama
    if ($LASTEXITCODE -ne 0) { throw "could not fetch llama.cpp $LlamaTag" }
}
$gguf = Join-Path $out "lora.gguf"
uv run --no-project --python 3.12 --with torch --with numpy --with safetensors `
    --with sentencepiece --with transformers --with protobuf `
    python (Join-Path $llama "convert_lora_to_gguf.py") `
    --base $Base --outtype f16 --outfile $gguf (Join-Path $out "adapter")
if ($LASTEXITCODE -ne 0) { throw "adapter conversion failed" }

Write-Host ""
Write-Host "Adapter: $gguf"
Write-Host "Serve it (in its own terminal): .\scripts\learn\serve.ps1 -Lora $Name"
Write-Host "Then score it with: .\scripts\learn\exp9-run-tasks.ps1 -Name forum/* -Model $Name"

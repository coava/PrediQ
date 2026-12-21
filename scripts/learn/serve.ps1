# Start llama-server with Qwen3.5-9B, optionally with a trained LoRA adapter (note 13),
# or with Qwen4-35B-A3B (mixture of experts) for the model-size comparison.
# Run it in its own terminal; stop it with Ctrl+C.
# Examples:
#   .\scripts\learn\serve.ps1               (base Qwen3.5-9B, alias qwen3.5-9b)
#   .\scripts\learn\serve.ps1 -Lora sft1    (9B + target\learn\lora\sft1\lora.gguf, alias sft1)
#   .\scripts\learn\serve.ps1 -Qwen4        (Qwen4-35B-A3B, experts in system RAM, alias qwen4)
#   .\scripts\learn\serve.ps1 -Qwen4 -Lora q4sft1   (Unsloth's Qwen4 GGUF it was trained on + adapter)
#   .\scripts\learn\serve.ps1 -Qwen38       (dense Qwen3.8-27B split between GPU and CPU, alias qwen3.8-27b)
param(
    [string] $Lora,
    [switch] $Qwen4,
    [switch] $Qwen38,
    [string] $Model,
    [int] $Port = 8080
)
$ErrorActionPreference = "Stop"
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
# An adapter only fits the base it was trained on: 9B adapters come from exp10, Qwen4
# adapters from exp11, which trains on Unsloth's UD-Q4_K_XL file.
if ($Qwen4 -and $Qwen38) { throw "Choose one of -Qwen4 and -Qwen38." }
if (-not $Model) {
    $Model = if ($Qwen38) {
        "D:\zModels\Qwen\Qwen3.8-27B-GGUF\Qwen3.8-27B-UD-Q4_K_XL.gguf"
    } elseif ($Qwen4 -and $Lora) {
        "D:\zModels\Qwen\Qwen4-35B-A3B-unsloth-GGUF\UD-Q4_K_XL\Qwen4-35B-A3B-UD-Q4_K_XL-00001-of-00002.gguf"
    } elseif ($Qwen4) {
        # Split GGUF: pass the first part; llama.cpp loads the rest.
        "D:\zModels\Qwen\Qwen4-35B-A3B-GGUF\Qwen4-35B-A3B-Q4_K_M-00001-of-00003.gguf"
    } else {
        "D:\zModels\Qwen\Qwen3.5-9B-GGUF\Qwen3.5-9B-Q8_0.gguf"
    }
}
if (-not (Test-Path $Model)) { throw "Model not found: $Model" }
$flags = @("-m", $Model, "-c", "8192", "-fa", "on", "--jinja", "--port", "$Port")
# A dense 27B (17.7 GB) cannot fit the 12 GB GPU: --fit puts as many layers on it as
# fit and runs the rest on the CPU. Every other model fits once experts are in RAM.
$flags += if ($Qwen38) { @("-fit", "on") } else { @("-ngl", "99") }
if ($Qwen4) {
    # ~31 GB of weights: keep the expert weights in system RAM and the rest on the
    # 12 GB GPU. Only ~3B parameters are active per token, so this stays usable.
    $flags += "--cpu-moe"
}
if ($Lora) {
    $adapter = Join-Path $Root "target\learn\lora\$Lora\lora.gguf"
    if (-not (Test-Path $adapter)) { throw "No adapter at $adapter. Train it first (exp10 for 9B, exp11 for Qwen4)." }
    $flags += @("--alias", $Lora, "--lora", $adapter)
    Write-Host "Serving $(Split-Path $Model -Leaf) + adapter $Lora on port $Port"
} elseif ($Qwen38) {
    $flags += @("--alias", "qwen3.8-27b")
    Write-Host "Serving Qwen3.8-27B (layers split between GPU and CPU) on port $Port"
} elseif ($Qwen4) {
    $flags += @("--alias", "qwen4")
    Write-Host "Serving Qwen4-35B-A3B (experts in system RAM) on port $Port"
} else {
    $flags += @("--alias", "qwen3.5-9b")
    Write-Host "Serving base Qwen3.5-9B on port $Port"
}
# Use llama-server from PATH, else the usual install folder (a terminal opened before
# PATH was updated will not see it).
$server = (Get-Command llama-server -ErrorAction SilentlyContinue).Source
if (-not $server) {
    $server = Join-Path $env:LOCALAPPDATA "Programs\llama.cpp\llama-server.exe"
    if (-not (Test-Path $server)) { throw "llama-server not found on PATH or at $server" }
}
& $server @flags

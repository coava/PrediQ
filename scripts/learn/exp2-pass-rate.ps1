# Experiment 2: one try vs three tries with feedback (learning note 8).
# pass@1 = verified with a single attempt. "pass@3 with feedback" = verified within 3.
# The gap is what the feedback loop adds, and roughly what training should build in.
param([int] $Runs = 10)
. (Join-Path $PSScriptRoot "common.ps1")

foreach ($attempts in 1, 3) {
    $ok = 0
    for ($i = 1; $i -le $Runs; $i++) {
        if (Invoke-Propose @("--attempts", $attempts)) { $ok++ }
        Write-Host -NoNewline "."
    }
    Write-Host ""
    Write-Host "attempts=$attempts  verified $ok / $Runs"
}
Write-Host "Before you look: what did you expect? Is the difference bigger than noise (note 8)?"

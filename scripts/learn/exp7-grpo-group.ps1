# Experiment 7: compute GRPO advantages by hand (learning notes 4 and 7).
# Samples one "group" of runs and gives each a reward (spec section 7.4):
# verified on attempt 1 = 1.0, attempt 2 = 0.7, attempt 3 = 0.4, otherwise 0.
# Your task: compute the mean, the standard deviation and each advantage,
#   advantage = (reward - mean) / std
# then run again with -ShowAnswer to check your numbers.
# Also think: if every run gets the same reward, what does the model learn?
param([int] $Runs = 8, [switch] $ShowAnswer, [switch] $Reuse)
. (Join-Path $PSScriptRoot "common.ps1")

$log = Join-Path $Out "group.jsonl"
if (-not $Reuse -or -not (Test-Path $log)) {
    Remove-Item $log -ErrorAction SilentlyContinue
    for ($i = 1; $i -le $Runs; $i++) {
        Invoke-Propose @("--log", $log) | Out-Null
        Write-Host -NoNewline "."
    }
    Write-Host ""
}

$schedule = @{ 1 = 1.0; 2 = 0.7; 3 = 0.4 }
$rewards = @()
$n = 0
foreach ($run in Read-Runs $log) {
    $n++
    $count = $run.attempts.Count
    $verdict = $run.attempts[-1].verdict.verdict
    $reward = if ($verdict -eq "verified") { $schedule[$count] } else { 0.0 }
    $rewards += $reward
    Write-Host "run $n  attempts=$count  $verdict  reward=$reward"
}

if ($ShowAnswer) {
    $mean = ($rewards | Measure-Object -Average).Average
    $var = ($rewards | ForEach-Object { ($_ - $mean) * ($_ - $mean) } | Measure-Object -Average).Average
    $std = [math]::Sqrt($var)
    Write-Host ("mean={0:N3}  std={1:N3}" -f $mean, $std)
    for ($i = 0; $i -lt $rewards.Count; $i++) {
        $adv = if ($std -gt 0) { ($rewards[$i] - $mean) / $std } else { 0 }
        Write-Host ("run {0}  advantage={1:N2}" -f ($i + 1), $adv)
    }
} else {
    Write-Host "Compute the advantages, then: .\scripts\learn\exp7-grpo-group.ps1 -Reuse -ShowAnswer"
}

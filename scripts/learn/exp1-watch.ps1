# Experiment 1: watch one propose -> verify -> feedback loop (learning note 7).
# Read the prompt, each answer and each feedback message.
# Ask: what was wrong with each answer, and which sentence of the feedback fixed it?
. (Join-Path $PSScriptRoot "common.ps1")

& $P $S $A --verbose

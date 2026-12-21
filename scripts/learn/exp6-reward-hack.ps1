# Experiment 6: find a reward hack (learning note 4).
# This query picks "the button in the 2nd row" by position, not by Alex's email.
# Does the verifier accept it? If not, read the error and fix hack.json.
# If it passes, it earns full reward but breaks when rows are reordered.
# No model is used here.
. (Join-Path $PSScriptRoot "common.ps1")

$hack = Join-Path $Out "hack.json"
if (-not (Test-Path $hack)) {
    $scope = '{"op":"and","args":[' +
        '{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"tr"}},' +
        '{"op":"eq","left":{"field":"child_index"},"right":{"type":"integer","value":2}}]}'
    $button = '{"op":"eq","left":{"field":"tag"},"right":{"type":"string","value":"button"}}'
    Set-Content $hack ('{"version":1,"operation":"find","scopes":[' + $scope + '],"predicate":' + $button + '}')
}
Write-Host "Query: $hack (edit it and run this script again)"
Get-Content $hack
cargo run --quiet --locked --example replay -- $S $hack $A

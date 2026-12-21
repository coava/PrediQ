#Requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$message = $env:PREDIQ_COMMIT_MESSAGE
if ([string]::IsNullOrWhiteSpace($message)) {
    throw 'Usage: make git-push "Your commit message"'
}
Set-Location -LiteralPath (Join-Path $PSScriptRoot '..')
if ((git branch --show-current) -ne 'local-dev') {
    throw 'Start on local-dev. No changes were staged.'
}
git add -A
git commit -m $message
git push origin local-dev:main
git checkout main
try {
    git pull
} finally {
    git checkout local-dev
}

#Requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Build this bundle on Windows x64.'
}
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$version = ([xml](Get-Content "$PSScriptRoot/Package.props" -Raw)).Project.PropertyGroup.Version
$stage = [IO.Directory]::CreateTempSubdirectory('prediq-pack-').FullName
$feed = Join-Path $stage packages
foreach ($name in 'PrediQ','PrediQ.Cdp','PrediQ.Selenium','PrediQ.Playwright','PrediQ.Windows') {
    dotnet pack "$PSScriptRoot/$name/$name.csproj" -c Release -o $feed --artifacts-path "$root/target/nuget-build"
}
Copy-Item "$PSScriptRoot/feed.config.xml" "$stage/NuGet.Config"
Copy-Item "$PSScriptRoot/README.md" $stage
$output = "$root/target/PrediQ-$version-win-x64.zip"
Compress-Archive -Path "$stage/*" -DestinationPath $output -Force
Write-Host "Built $output"

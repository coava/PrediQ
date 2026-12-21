#Requires -Version 7.3
param([string]$Feed)
# Section 6.2 gate 1. Only the package producer runs inside the checkout.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Requires Windows x64 and PowerShell 7.3 or later.'
}
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$target = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $root) } else { Join-Path $root 'target' }
if (!$Feed) {
    $Feed = Join-Path $target 'csharp-feed'
    foreach ($name in 'PrediQ', 'PrediQ.Cdp') {
        dotnet pack (Join-Path $PSScriptRoot "$name/$name.csproj") -c Release -o $Feed --artifacts-path "$target/dotnet"
    }
}
$Feed = (Resolve-Path -LiteralPath $Feed).Path

$work = [IO.Directory]::CreateTempSubdirectory('prediq-consumer-').FullName
Write-Host "Clean consumer in $work"
foreach ($file in 'Customer.csproj', 'Program.cs', 'Gates.cs') {
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot "consumer/$file") -Destination $work
}
Copy-Item -LiteralPath (Join-Path $root 'conformance/BuilderVectors.cs') -Destination $work
Copy-Item -LiteralPath (Join-Path $root 'conformance/Generated.cs') -Destination $work
foreach ($file in 'customers.html','gates.html','boundaries.html','gates.json','customers.json','invoices.json','alex.query.json','alex.answer.json') {
    Copy-Item -LiteralPath (Join-Path $root "conformance/$file") -Destination $work
}
Push-Location $work
try {
    # No inherited sources, fallback folders, existing package cache or project references.
    '<configuration><packageSources><clear/></packageSources><fallbackPackageFolders><clear/></fallbackPackageFolders></configuration>' |
        Set-Content -LiteralPath NuGet.Config
    dotnet restore Customer.csproj --configfile NuGet.Config --source $feed --packages "$work/packages" -p:NuGetAudit=false
    $assets = Get-Content -Raw -LiteralPath obj/project.assets.json | ConvertFrom-Json
    $libraries = $assets.libraries.PSObject.Properties
    if ($assets.libraries.PSObject.Properties.Name.Count -ne 2 -or
        $libraries.Name -notcontains 'PrediQ.Cdp/0.3.0' -or $libraries.Name -notcontains 'PrediQ/0.3.0' -or
        ($libraries | Where-Object { $_.Value.type -ne 'package' })) {
        throw "Unexpected dependency graph: $($libraries.Name)"
    }
    dotnet publish Customer.csproj --no-restore -c Release -o app
    $asset = 'packages/prediq.cdp/0.3.0/runtimes/win-x64/native/prediq_native.dll'
    if ((Get-FileHash $asset).Hash -ne (Get-FileHash app/prediq_native.dll).Hash) {
        throw 'The native library in the published app differs from the NuGet asset.'
    }
    Set-Location app
    dotnet Customer.dll
} finally {
    Pop-Location
}

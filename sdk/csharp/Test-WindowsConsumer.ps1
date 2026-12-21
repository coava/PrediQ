#Requires -Version 7.3
param([string]$Feed)
# Build a local feed and test the UIA fixture without project references or Selenium.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Requires Windows x64 and a logged-in desktop.'
}
$work = [IO.Directory]::CreateTempSubdirectory('prediq-windows-').FullName
if (!$Feed) {
    $Feed = Join-Path $work 'feed'
    foreach ($name in 'PrediQ', 'PrediQ.Windows') {
        dotnet pack (Join-Path $PSScriptRoot "$name/$name.csproj") -c Release -o $Feed -p:NuGetAudit=false
    }
}
$Feed = (Resolve-Path -LiteralPath $Feed).Path
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '../../conformance/native-csharp/Program.cs') -Destination $work
Push-Location $work
try {
    @'
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net11.0-windows</TargetFramework>
    <RuntimeIdentifier>win-x64</RuntimeIdentifier>
    <SelfContained>false</SelfContained>
    <UseWPF>true</UseWPF>
    <OutputType>Exe</OutputType>
    <ImplicitUsings>enable</ImplicitUsings>
    <Nullable>enable</Nullable>
    <DefineConstants>WINDOWS_CONSUMER</DefineConstants>
  </PropertyGroup>
  <ItemGroup>
    <PackageReference Include="PrediQ.Windows" Version="0.3.0" />
  </ItemGroup>
</Project>
'@ | Set-Content -LiteralPath WindowsConsumer.csproj
    '<configuration><packageSources><clear/></packageSources><fallbackPackageFolders><clear/></fallbackPackageFolders></configuration>' |
        Set-Content -LiteralPath NuGet.Config
    dotnet restore WindowsConsumer.csproj --configfile NuGet.Config --source $feed --packages "$work/packages" -p:NuGetAudit=false
    dotnet publish WindowsConsumer.csproj --no-restore -c Release -o app
    $asset = 'packages/prediq.windows/0.3.0/runtimes/win-x64/native/prediq_native.dll'
    if ((Get-FileHash $asset).Hash -ne (Get-FileHash app/prediq_native.dll).Hash) {
        throw 'Published UIA runtime differs from the NuGet asset.'
    }
    dotnet app/WindowsConsumer.dll windows
} finally {
    Pop-Location
}

#Requires -Version 7.3
param([string]$Archive)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = (Resolve-Path "$PSScriptRoot/../..").Path
$version = ([xml](Get-Content "$PSScriptRoot/Package.props" -Raw)).Project.PropertyGroup.Version
if (!$Archive) { $Archive = "$root/target/PrediQ-$version-win-x64.zip" }
$work = [IO.Directory]::CreateTempSubdirectory('prediq-release-').FullName
$bundle = Join-Path $work bundle
$feed = Join-Path $bundle packages
Expand-Archive -LiteralPath $Archive -DestinationPath $bundle
$expected = @{
    'PrediQ' = @()
    'PrediQ.Selenium' = @('PrediQ','Selenium.WebDriver')
    'PrediQ.Playwright' = @('PrediQ.Cdp','Microsoft.Playwright')
    'PrediQ.Cdp' = @('PrediQ')
    'PrediQ.Windows' = @('PrediQ')
}
if (@(Get-ChildItem $feed -Filter *.nupkg).Count -ne $expected.Count) { throw 'Unexpected package count' }
foreach ($name in $expected.Keys) {
    $zip = [IO.Compression.ZipFile]::OpenRead("$feed/$name.$version.nupkg")
    try {
        $reader = [IO.StreamReader]::new($zip.GetEntry("$name.nuspec").Open())
        try { $metadata = ([xml]$reader.ReadToEnd()).package.metadata } finally { $reader.Dispose() }
        if ($metadata.id -cne $name -or $metadata.version -ne $version -or $metadata.readme -ne 'README.md') {
            throw "Invalid metadata in $name"
        }
        $ids = @($metadata.dependencies.group.dependency | Where-Object { $_ } | ForEach-Object {
            if ($_.id -like 'PrediQ*' -and $_.version -ne $version) { throw "Mixed versions in $name" }
            $_.id
        })
        if ((($ids | Sort-Object) -join ',') -ne (($expected[$name] | Sort-Object) -join ',')) {
            throw "Unexpected dependencies in $name [$ids]"
        }
        foreach ($file in 'README.md','LICENSE-APACHE','LICENSE-MIT',"lib/net11.0*/$name.dll") {
            if (!($zip.Entries.FullName -like $file)) { throw "Missing $file in $name" }
        }
        $native = $zip.GetEntry('runtimes/win-x64/native/prediq_native.dll')
        if ([bool]$native -ne ($name -in 'PrediQ.Cdp','PrediQ.Windows')) { throw "Runtime mismatch in $name" }
        if ($native) {
            $stream = $native.Open()
            try { $hash = (Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if ($runtimeHash -and $runtimeHash -ne $hash) { throw 'Native runtime hashes differ' }
            $runtimeHash = $hash
        }
    } finally { $zip.Dispose() }
}
Write-Host "PASS package identities, dependencies, notices, runtimes and assemblies"

foreach ($id in 'PrediQ','PrediQ.Selenium','PrediQ.Playwright') {
    $app = New-Item -ItemType Directory -Path "$work/$id"
    Push-Location $app.FullName
    try {
        @"
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net11.0</TargetFramework>
    <Nullable>enable</Nullable>
    <ImplicitUsings>enable</ImplicitUsings>
    <DefineConstants>SELENIUM_CONSUMER</DefineConstants>
    <RuntimeIdentifier>win-x64</RuntimeIdentifier>
    <SelfContained>false</SelfContained>
  </PropertyGroup>
  <ItemGroup>
    <None Update="*.html" CopyToOutputDirectory="PreserveNewest" />
  </ItemGroup>
</Project>
"@ | Set-Content Consumer.csproj
        switch ($id) {
            'PrediQ' {
                @'
using PrediQ;
using static PrediQ.Builders;
var q = Row().HasCell(Cell().Text("alex@example.test")).HasChild(AnyButton().Enabled());
if (q is null || !typeof(Query).Assembly.GetManifestResourceNames().Contains("PrediQ.evaluate.js"))
    throw new Exception("Missing query builder or evaluator");
Console.WriteLine("PASS standalone PrediQ builders");
'@ | Set-Content Program.cs
            }
            'PrediQ.Selenium' {
                Copy-Item "$root/conformance/native-csharp/Program.cs","$root/conformance/customers.html" .
            }
            'PrediQ.Playwright' {
                Copy-Item "$root/conformance/playwright-csharp/Program.cs","$root/conformance/customers.html","$root/conformance/approval.html" .
            }
        }
        dotnet package add $id --version $version --no-restore
        if ($id -ne 'PrediQ') { Copy-Item "$root/conformance/gates.html","$root/conformance/boundaries.html" . }
        dotnet restore --configfile "$bundle/NuGet.Config" --packages "$work/cache-$id" -p:NuGetAudit=false
        $assets = (Get-Content obj/project.assets.json -Raw | ConvertFrom-Json).libraries.PSObject.Properties
        if ($assets.Name -notcontains "$id/$version" -or ($assets | Where-Object { $_.Value.type -ne 'package' })) {
            throw "Expected an isolated installation of $id"
        }
        dotnet publish --no-restore -c Release -o app
        if ($id -eq 'PrediQ.Playwright' -and (Get-FileHash app/prediq_native.dll).Hash -ne $runtimeHash) {
            throw 'Playwright runtime mismatch'
        }
        dotnet app/Consumer.dll selenium
    } finally { Pop-Location }
}
& "$PSScriptRoot/Test-Consumer.ps1" -Feed $feed
& "$PSScriptRoot/Test-WindowsConsumer.ps1" -Feed $feed
Write-Host "PASS all five packages from $Archive"

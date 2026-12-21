# Firefox itself must already be installed. Keep the driver local to this checkout.
$ErrorActionPreference = 'Stop'
$dir = Join-Path $PSScriptRoot '../.drivers'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$zip = Join-Path $dir 'geckodriver-v0.37.1-win64.zip'
Invoke-WebRequest -Uri 'https://github.com/mozilla/geckodriver/releases/download/v0.37.1/geckodriver-v0.37.1-win64.zip' -OutFile $zip
if ((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne 'dfed9315abe8d2fbc1b6161a2ee8002452e79cf05ee92fdc653a4e26bc35edd8') {
    throw 'Unexpected geckodriver checksum'
}
Expand-Archive -LiteralPath $zip -DestinationPath $dir -Force
& (Join-Path $dir 'geckodriver.exe') --version

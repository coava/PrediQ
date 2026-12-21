# Start the local Discourse forum and seed it with synthetic topics.
# Safe to rerun. The first start precompiles assets and takes several minutes.
# Forum: http://localhost:8082   Sitemap: http://localhost:8082/sitemap.xml
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

# Local-only secrets, kept in a gitignored .env next to compose.yaml.
if (-not (Test-Path .env)) {
    $rand = { -join ((48..57) + (65..90) + (97..122) | Get-Random -Count 24 | ForEach-Object { [char]$_ }) }
    Set-Content .env "DB_PASSWORD=$(& $rand)`nADMIN_PASSWORD=$(& $rand)"
}

docker compose up -d
if ($LASTEXITCODE -ne 0) { throw "docker compose failed. Is Docker Desktop running?" }

Write-Host "Waiting for Discourse to answer on http://localhost:8082 (first start: 5-15 minutes)..."
$ready = $false
for ($i = 0; $i -lt 180; $i++) {
    try {
        $r = Invoke-WebRequest http://localhost:8082/srv/status -UseBasicParsing -TimeoutSec 5
        if ($r.StatusCode -eq 200) { $ready = $true; break }
    } catch { }
    Start-Sleep 10
}
if (-not $ready) { throw "Discourse did not start. Check: docker compose logs discourse" }

# Bitnami's bin/rails is a Bundler stub that only prints help, so load Rails directly.
$out = docker compose exec -T discourse bash -c "cd /opt/bitnami/discourse && RAILS_ENV=production bundle exec ruby -e \"require './config/environment'; load '/seed.rb'\"" 2>$null
$summary = $out | Where-Object { $_ -like "categories:*" }
if (-not $summary) { throw "seeding failed: run the seed command by hand to see the error" }
Write-Host $summary
Write-Host "Forum ready at http://localhost:8082"
Write-Host "Mine it: .\scripts\learn\exp9-record-sitemap.ps1 -Site forum"

# Start the local WooCommerce shop and seed it with WooCommerce's sample catalog.
# Safe to rerun: finished steps are skipped. Shop: http://localhost:8081
# Sitemap for exp9-record-sitemap.ps1: http://localhost:8081/wp-sitemap.xml
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

# Local-only secrets, kept in a gitignored .env next to compose.yaml.
if (-not (Test-Path .env)) {
    $rand = { -join ((48..57) + (65..90) + (97..122) | Get-Random -Count 24 | ForEach-Object { [char]$_ }) }
    Set-Content .env "DB_PASSWORD=$(& $rand)`nADMIN_PASSWORD=$(& $rand)"
}
$admin = (Get-Content .env | Where-Object { $_ -like "ADMIN_PASSWORD=*" }) -replace "^ADMIN_PASSWORD=", ""

docker compose up -d db wordpress
if ($LASTEXITCODE -ne 0) { throw "docker compose failed. Is Docker Desktop running?" }

function Invoke-Wp([string[]] $Arguments) {
    docker compose run --rm cli wp @Arguments
    if ($LASTEXITCODE -ne 0) { throw "wp $($Arguments -join ' ') failed" }
}

# Wait until WordPress has copied its files and the database answers.
for ($i = 0; $i -lt 60; $i++) {
    docker compose run --rm cli wp db check *> $null
    if ($LASTEXITCODE -eq 0) { break }
    Start-Sleep 3
}

docker compose run --rm cli wp core is-installed *> $null
if ($LASTEXITCODE -ne 0) {
    Invoke-Wp @("core", "install", "--url=http://localhost:8081", "--title=PrediQ Practice Shop",
        "--admin_user=admin", "--admin_password=$admin", "--admin_email=admin@example.test", "--skip-email")
}
# The data volume keeps the WordPress version it was created with; bring it current.
Invoke-Wp @("core", "update")
Invoke-Wp @("core", "update-db")
Invoke-Wp @("rewrite", "structure", "/%postname%/")
Invoke-Wp @("theme", "install", "storefront", "--activate")
Invoke-Wp @("plugin", "install", "woocommerce", "wordpress-importer", "--activate")
# New stores start in "coming soon" mode, which hides the shop from visitors.
Invoke-Wp @("option", "update", "woocommerce_coming_soon", "no")
Invoke-Wp @("wc", "tool", "run", "install_pages", "--user=admin")

$products = docker compose run --rm cli wp post list --post_type=product --format=count
if ([int]$products -eq 0) {
    Invoke-Wp @("import", "wp-content/plugins/woocommerce/sample-data/sample_products.xml", "--authors=create")
}
Invoke-Wp @("rewrite", "flush")

$count = docker compose run --rm cli wp post list --post_type=product --format=count
Write-Host "Shop ready at http://localhost:8081 with $count products."
Write-Host "Mine it: .\scripts\learn\exp9-record-sitemap.ps1 -Site woo"

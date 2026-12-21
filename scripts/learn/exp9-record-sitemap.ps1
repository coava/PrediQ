# Experiment 9a+: record and mine every page listed in a sitemap (learning note 10).
# Pages go to target\learn\sites\<Site>\<page>. One shared <Site>\seen.txt removes
# near-duplicates across pages, so header and footer links become tasks once.
# Pages already recorded are skipped, so you can stop and rerun to resume.
# Known sites need no -Sitemap: igood, woo (local shop), forum (local Discourse),
# geostem, gitea (local Gitea) and wiki (local MediaWiki); forum, geostem, gitea and
# wiki are held out.
# Example: .\scripts\learn\exp9-record-sitemap.ps1 -Site woo
param(
    [string] $Sitemap,
    [Parameter(Mandatory)] [string] $Site,
    [int] $MaxPages = 0,
    [int] $MaxTasks = 40
)
$ErrorActionPreference = "Stop"
$known = @{
    igood = "https://igood.us/sitemap.xml"
    woo   = "http://localhost:8081/wp-sitemap.xml"
    forum = "http://localhost:8082/sitemap.xml"
}
# Sites without a sitemap list their pages. geostem is a single-page app with hash
# routes (every path, sitemap.xml included, serves the same index.html). Held out:
# never run teachers on it.
$pages = @{
    geostem = @("https://geostem.app/#/", "https://geostem.app/#/stats", "https://geostem.app/#/groups",
                "https://geostem.app/#/pro", "https://geostem.app/#/community")
    # Local Gitea (fixtures/apps/gitea), held out like forum. Its sitemap lists only
    # profiles and repositories, so name the pages: lists, issues, labels, milestones.
    gitea = @("explore/repos", "explore/users", "explore/organizations", "tilecraft",
              "tilecraft/engine", "tilecraft/engine/issues", "tilecraft/engine/issues/1",
              "tilecraft/engine/issues/5", "tilecraft/engine/labels", "tilecraft/engine/milestones",
              "tilecraft/levels", "tilecraft/levels/issues", "tilecraft/levels/issues/2",
              "tilecraft/website/issues", "tilecraft/website/issues/3", "iris", "kim") |
        ForEach-Object { "http://localhost:8083/$_" }
    # Local MediaWiki (fixtures/apps/mediawiki), held out like forum: articles,
    # tables, a talk page, a category, special pages and a revision history.
    wiki = @(@("Main_Page", "Trails", "Cedar_Loop", "Falcon_Ridge", "Mill_Creek_Path", "Saddle_Pass",
               "Huts", "Gear_checklist", "Glossary", "Club_meetings", "Category:Trails",
               "Talk:Falcon_Ridge", "Special:AllPages", "Special:RecentChanges", "Special:ListUsers") |
        ForEach-Object { "http://localhost:8084/index.php/$_" }) +
        "http://localhost:8084/index.php?title=Falcon_Ridge&action=history"
}
if (-not $Sitemap -and -not $pages.ContainsKey($Site)) {
    $all = @($known.Keys) + @($pages.Keys)
    if (-not $known.ContainsKey($Site)) { throw "Give -Sitemap, or use one of: $($all -join ', ')" }
    $Sitemap = $known[$Site]
}
$Root = Resolve-Path (Join-Path $PSScriptRoot "..\..")
Set-Location $Root

# A sitemap is either a list of pages (urlset) or an index of sitemaps
# (sitemapindex, as WordPress and Discourse publish). Follow indexes one level.
function Get-SitemapUrls([string] $Url) {
    [xml] $xml = (Invoke-WebRequest $Url -UseBasicParsing -TimeoutSec 30).Content
    if ($xml.sitemapindex) {
        foreach ($s in $xml.sitemapindex.sitemap) { Get-SitemapUrls $s.loc.Trim() }
    } else {
        $xml.urlset.url | ForEach-Object { $_.loc.Trim() }
    }
}
$urls = if ($Sitemap) { @(Get-SitemapUrls $Sitemap | Select-Object -Unique) } else { $pages[$Site] }
if ($urls.Count -eq 0) { throw "No <loc> entries in $Sitemap" }
if ($MaxPages -gt 0) { $urls = $urls | Select-Object -First $MaxPages }

$siteDir = Join-Path $Root "target\learn\sites\$Site"
New-Item -ItemType Directory -Force $siteDir | Out-Null
$seen = Join-Path $siteDir "seen.txt"
cargo build --quiet --locked --example record
cargo build --quiet -p prediq-assist --example mine

$done = 0; $skipped = 0; $failed = 0
foreach ($url in $urls) {
    $u = [uri]$url
    # Hash routes and query strings (?action=history) are separate pages.
    $path = ($u.AbsolutePath + $u.Query + $u.Fragment).Trim("/#")
    $slug = if ($path) { ($path -replace '[^A-Za-z0-9]+', '-').Trim("-").ToLower() } else { "home" }
    $page = Join-Path $siteDir $slug
    if (Test-Path (Join-Path $page "tasks.jsonl")) { $skipped++; continue }
    Remove-Item $page -Recurse -Force -ErrorAction SilentlyContinue
    New-Item -ItemType Directory -Force $page | Out-Null
    Write-Host "== $url -> $Site/$slug"
    cargo run --quiet --locked --example record -- $url (Join-Path $page "recording")
    if ($LASTEXITCODE -ne 0) { Write-Host "   recording failed, skipped"; $failed++; continue }
    cargo run --quiet -p prediq-assist --example mine -- (Join-Path $page "recording\snapshot.json") $page --max $MaxTasks --seen $seen
    if ($LASTEXITCODE -ne 0) { Write-Host "   mining failed, skipped"; $failed++; continue }
    $done++
}

$tasks = 0
Get-ChildItem $siteDir -Directory | ForEach-Object {
    $list = Join-Path $_.FullName "tasks.jsonl"
    if (Test-Path $list) { $tasks += @(Get-Content $list).Count }
}
Write-Host "pages: $done new, $skipped already done, $failed failed. Tasks in $Site`: $tasks"
Write-Host "Run them: .\scripts\learn\exp9-run-tasks.ps1 -Name $Site/*"

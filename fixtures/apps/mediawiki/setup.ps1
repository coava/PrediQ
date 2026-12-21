# Start the local MediaWiki, install it and seed it with a small hiking-club wiki
# (all content written for PrediQ). Safe to rerun: an installed and seeded wiki is
# left as it is. Held out: mine and score it, but never run teachers on it or train on it.
# MediaWiki: http://localhost:8084
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
$Base = "http://localhost:8084"

# Local-only secrets, kept in a gitignored .env next to compose.yaml.
if (-not (Test-Path .env)) {
    $rand = { param($n) -join ((48..57) + (65..90) + (97..122) | Get-Random -Count $n | ForEach-Object { [char]$_ }) }
    Set-Content .env "ADMIN_PASSWORD=$(& $rand 24)`nEDITOR_PASSWORD=$(& $rand 24)"
}
$envFile = @{}
Get-Content .env | ForEach-Object { $k, $v = $_ -split "=", 2; $envFile[$k] = $v }

docker compose up -d
if ($LASTEXITCODE -ne 0) { throw "docker compose failed. Is Docker Desktop running?" }

function Invoke-Wiki([string[]] $Arguments, [string] $Text = $null) {
    $cmd = @("compose", "exec", "-T", "-u", "www-data", "mediawiki", "php", "maintenance/run.php") + $Arguments
    if ($null -ne $Text) { $Text | docker @cmd | Out-Null } else { docker @cmd | Out-Null }
    if ($LASTEXITCODE -ne 0) { throw "maintenance script failed: $($Arguments[0])" }
}

Write-Host "Waiting for the MediaWiki container ..."
for ($i = 0; $i -lt 40; $i++) {
    docker compose exec -T mediawiki true 2>$null
    if ($LASTEXITCODE -eq 0) { break }
    Start-Sleep 2
}

# --- Install (once) ---------------------------------------------------------------
docker compose exec -T mediawiki test -f /var/www/data/LocalSettings.php
if ($LASTEXITCODE -ne 0) {
    Write-Host "Installing MediaWiki ..."
    docker compose exec -T mediawiki sh -c "mkdir -p /var/www/data && chown -R www-data:www-data /var/www/data"
    Invoke-Wiki @("install", "--dbtype", "sqlite", "--dbpath", "/var/www/data", "--dbname", "ridgeline",
        "--server", $Base, "--scriptpath", "", "--lang", "en", "--pass", $envFile.ADMIN_PASSWORD,
        "--confpath", "/var/www/data", "Ridgeline Wiki", "Admin")
    $extra = @'

# PrediQ fixture: readable by anyone, editable only by seeded accounts.
$wgArticlePath = "/index.php/$1";
$wgGroupPermissions['*']['edit'] = false;
$wgGroupPermissions['*']['createaccount'] = false;
$wgEnableEmail = false;
$wgEnableUploads = false;
'@
    $extra | docker compose exec -T -u www-data mediawiki sh -c "cat >> /var/www/data/LocalSettings.php"
    if ($LASTEXITCODE -ne 0) { throw "could not extend LocalSettings.php" }
}

$ready = $false
for ($i = 0; $i -lt 30; $i++) {
    try {
        # The "LocalSettings.php not found" page also answers 200, so look for the wiki's name.
        if ((Invoke-WebRequest "$Base/index.php/Main_Page" -UseBasicParsing -TimeoutSec 5).Content -match "Ridgeline Wiki") { $ready = $true; break }
    } catch { }
    Start-Sleep 2
}
if (-not $ready) { throw "MediaWiki is not answering. Check: docker compose logs mediawiki" }

# --- Seed (once) ------------------------------------------------------------------
$glossary = (Invoke-RestMethod "$Base/api.php?action=query&titles=Glossary&format=json&formatversion=2").query.pages[0]
if (-not $glossary.missing) { Write-Host "Ridgeline Wiki is already seeded: $Base/index.php/Main_Page"; return }

$editors = @("Rowan", "Priya", "Tomas", "Hedda", "Sol")
foreach ($u in $editors) { Invoke-Wiki @("createAndPromote", "--force", $u, $envFile.EDITOR_PASSWORD) }

function Edit-Page([string] $Title, [string] $User, [string] $Summary, [string] $Text) {
    Invoke-Wiki @("edit", "--user", $User, "--summary", $Summary, $Title) $Text
}

Edit-Page "Template:Trail" "Rowan" "Trail infobox" @'
{| class="wikitable infobox" style="float:right; margin-left:1em"
! colspan="2" | {{{name}}}
|-
| Region || {{{region}}}
|-
| Distance || {{{distance}}} km
|-
| Climb || {{{climb}}} m
|-
| Difficulty || {{{difficulty}}}
|-
| Season || {{{season}}}
|}<noinclude>Infobox for trail articles. Parameters: name, region, distance, climb, difficulty, season.</noinclude>
'@

Edit-Page "Main Page" "Rowan" "Club front page" @'
Welcome to the '''Ridgeline Wiki''', the notebook of the Ridgeline Trail Club. Members keep route notes, hut details and gear lists here.

== Start here ==
* [[Trails]] - every route the club maintains, with distance and climb
* [[Huts]] - shelters, beds and water
* [[Gear checklist]] - what to pack for summer and winter
* [[Glossary]] - words you will hear on club walks
* [[Club meetings]] - dates and places

== Featured trail ==
{{Trail|name=Falcon Ridge|region=North Spur|distance=14.2|climb=820|difficulty=Hard|season=June to September}}
[[Falcon Ridge]] follows the crest of the North Spur above the tree line. Start early: afternoon storms build quickly over the ridge.

== Club news ==
* The bridge on [[Mill Creek Path]] reopened after repairs.
* [[Saddle Pass]] hut now has a rain tank.
* New members walk [[Cedar Loop]] on the first Saturday of each month.
'@

$trails = @(
    @{ Title = "Cedar Loop"; Region = "Low Valley"; Km = "6.5"; Climb = "180"; Level = "Easy"; Season = "All year"; By = "Priya"
       Route = "The loop leaves the car park by the visitor board and climbs gently through cedar woods to a viewpoint over the lake, then returns along the shore."
       Access = "Car park at the end of Lake Road. The village bus stops 400 m away on weekends."
       Hazards = "Roots are slippery after rain. The shore section floods in early spring." },
    @{ Title = "Falcon Ridge"; Region = "North Spur"; Km = "14.2"; Climb = "820"; Level = "Hard"; Season = "June to September"; By = "Rowan"
       Route = "From Spur Gate the path climbs steep switchbacks to the first saddle, then follows the open crest over three summits before dropping to the Falcon hut."
       Access = "Spur Gate trailhead, reached by gravel road. Parking for twelve cars."
       Hazards = "Exposed crest with no shelter between the saddle and the hut. Turn back if storms build." },
    @{ Title = "Mill Creek Path"; Region = "Low Valley"; Km = "9.8"; Climb = "310"; Level = "Moderate"; Season = "April to November"; By = "Tomas"
       Route = "The path follows the old mill race upstream past two ruined mills and crosses Mill Creek on the rebuilt footbridge before climbing to the orchard."
       Access = "Start at the old mill in Brookfield village. Trains stop at Brookfield every hour."
       Hazards = "The ford below the second mill is impassable after heavy rain; use the bridge." },
    @{ Title = "Saddle Pass"; Region = "High Basin"; Km = "11.4"; Climb = "640"; Level = "Moderate"; Season = "May to October"; By = "Hedda"
       Route = "A steady climb up the basin floor to Saddle Pass hut, then over the pass and down the scree path to the upper lakes."
       Access = "Basin trailhead at the end of the forest road. The road closes in winter."
       Hazards = "Loose scree on the descent. Snow lingers on the north side of the pass until July." }
)
foreach ($t in $trails) {
    $text = @"
{{Trail|name=$($t.Title)|region=$($t.Region)|distance=$($t.Km)|climb=$($t.Climb)|difficulty=$($t.Level)|season=$($t.Season)}}
'''$($t.Title)''' is a club trail in the $($t.Region) area, maintained by the Ridgeline Trail Club.

== Route ==
$($t.Route)

== Access ==
$($t.Access)

== Hazards ==
$($t.Hazards)

== Notes ==
* Last walked by the club this season.
* Report fallen trees or damaged signs on the talk page.

[[Category:Trails]]
"@
    Edit-Page $t.Title $t.By "New trail page" $text
}
# Second edits, so pages have a history with several authors.
Edit-Page "Falcon Ridge" "Sol" "Add water note" (@'
{{Trail|name=Falcon Ridge|region=North Spur|distance=14.2|climb=820|difficulty=Hard|season=June to September}}
'''Falcon Ridge''' is a club trail in the North Spur area, maintained by the Ridgeline Trail Club.

== Route ==
From Spur Gate the path climbs steep switchbacks to the first saddle, then follows the open crest over three summits before dropping to the Falcon hut.

== Access ==
Spur Gate trailhead, reached by gravel road. Parking for twelve cars.

== Hazards ==
Exposed crest with no shelter between the saddle and the hut. Turn back if storms build.

== Water ==
There is no water on the crest. Fill up at the spring below the first saddle; the hut tank is often empty by August.

== Notes ==
* Last walked by the club this season.
* Report fallen trees or damaged signs on the talk page.

[[Category:Trails]]
'@)
Edit-Page "Falcon Ridge" "Priya" "Fix spring location" ((Invoke-RestMethod "$Base/index.php?title=Falcon_Ridge&action=raw") -replace "below the first saddle", "50 m below the first saddle, east side")

Edit-Page "Trails" "Rowan" "List of trails" @'
The club maintains these trails. Distances are one way unless the trail is a loop.

{| class="wikitable sortable"
! Trail !! Region !! Distance (km) !! Climb (m) !! Difficulty
|-
| [[Cedar Loop]] || Low Valley || 6.5 || 180 || Easy
|-
| [[Mill Creek Path]] || Low Valley || 9.8 || 310 || Moderate
|-
| [[Saddle Pass]] || High Basin || 11.4 || 640 || Moderate
|-
| [[Falcon Ridge]] || North Spur || 14.2 || 820 || Hard
|-
| Orchard Steps || Low Valley || 3.1 || 150 || Easy
|-
| Lantern Gully || High Basin || 7.7 || 590 || Hard
|-
| Heron Marsh Boardwalk || Low Valley || 2.4 || 10 || Easy
|-
| Spur Traverse || North Spur || 18.9 || 1140 || Hard
|}

== Grading ==
* '''Easy''': good paths, little climbing.
* '''Moderate''': some rough ground and a sustained climb.
* '''Hard''': steep, exposed or long; experience needed.

[[Category:Trails]]
'@

Edit-Page "Huts" "Hedda" "Hut list" @'
Club huts are open to members. Book through the club secretary.

{| class="wikitable"
! Hut !! Trail !! Beds !! Water !! Open
|-
| Falcon hut || [[Falcon Ridge]] || 8 || Tank || June to September
|-
| Saddle Pass hut || [[Saddle Pass]] || 12 || Tank || May to October
|-
| Gully bivouac || Lantern Gully || 4 || None || All year
|-
| Orchard shelter || [[Mill Creek Path]] || 0 || Tap || All year
|}

== Hut rules ==
# Leave the hut cleaner than you found it.
# Carry out all rubbish.
# Close the shutters and the door when you leave.

[[Category:Huts]]
'@

Edit-Page "Gear checklist" "Tomas" "Packing lists" @'
Pack for the worst weather you might meet, not the forecast.

== Summer ==
* Rain jacket
* Warm layer
* Sun hat
* Map and compass
* Water, at least 2 litres
* First aid kit
* Head torch

== Winter ==
* Rain jacket
* Warm layer
* Insulated jacket
* Gloves and spare gloves
* Map and compass
* Water, at least 1 litre, in an insulated bottle
* First aid kit
* Head torch
* Microspikes

== Group kit ==
The walk leader carries a group shelter, a phone with a full battery and a spare map.
'@

Edit-Page "Glossary" "Sol" "Start a glossary" @'
Words you will hear on club walks.

; Cairn
: A pile of stones marking the route where the path is faint.
; Col
: A low point on a ridge between two summits. Also called a saddle.
; Scree
: Loose broken rock on a slope. Step carefully and keep a gap from the person in front.
; Switchback
: A sharp turn in a path climbing a steep slope.
; Tank
: A rainwater tank at a hut. Treat the water before drinking it.
; Trailhead
: The place where a trail starts, usually with parking.
'@

Edit-Page "Club meetings" "Priya" "Meeting dates" @'
Meetings are held in the Brookfield village hall at 19:30 unless noted.

{| class="wikitable"
! Date !! Place !! Topic
|-
| 14 January || Village hall || Winter walking safety
|-
| 11 February || Village hall || Trail repairs plan
|-
| 11 March || Village hall || Hut bookings for the season
|-
| 8 April || Mill Creek bridge || Bridge reopening walk
|-
| 13 May || Village hall || New members evening
|}

== Minutes ==
Minutes are posted here after each meeting. Ask the secretary for older minutes.
'@

Edit-Page "Talk:Falcon Ridge" "Tomas" "Question about the descent" @'
== Descent to the hut ==
Is the path from the third summit down to the hut still marked? Last year the cairns were hard to follow in mist. --[[User:Tomas|Tomas]] 18:20, 2 June

:I walked it last week. New cairns every fifty metres or so, easy to follow. --[[User:Rowan|Rowan]] 09:05, 4 June

== Spring ==
The spring below the first saddle was dry in late August. Worth a warning on the page? --[[User:Hedda|Hedda]] 21:40, 30 August

:Added a Water section. --[[User:Sol|Sol]] 08:15, 31 August
'@

Edit-Page "Category:Trails" "Rowan" "Category page" "Routes maintained by the Ridgeline Trail Club. See [[Trails]] for distances and grades."
Edit-Page "Category:Huts" "Hedda" "Category page" "Club huts and shelters. See [[Huts]] for beds and water."

Invoke-Wiki @("runJobs")
Write-Host "Ridgeline Wiki ready: $Base/index.php/Main_Page"

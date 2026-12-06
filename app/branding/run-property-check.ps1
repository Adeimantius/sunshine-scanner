# Checks property records (ticket #11) in the built app: starts it on a throwaway data folder, loads
# the example record with the loader, adds, edits and archives a record over HTTP the way the
# interface does, then takes screenshots of the property pages.
# Usage (from the app folder, after `cargo build -p sunshine-scanner`):
#   powershell -ExecutionPolicy Bypass -File branding/run-property-check.ps1 [-NoShots]
param([switch]$NoShots)

$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."
$exe = (Resolve-Path (Join-Path $root "target\debug\sunshine-scanner.exe")).Path
$data = Join-Path $root "target\property-data"
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
New-Item -ItemType Directory -Path $data | Out-Null
$data = (Resolve-Path $data).Path
$env:SUNSHINE_DATA_DIR = $data
$example = (Resolve-Path (Join-Path $root "..\data\manual\housing-examples\1646-grandview-road.property.json")).Path

$base = "http://127.0.0.1:8787"
$origin = @{ Origin = $base; "X-Profile" = "p1" }
function Say($text) { Write-Host $text }
function Check($ok, $text) { if ($ok) { Write-Host "ok   $text" } else { Write-Host "FAIL $text"; $script:failed = $true } }
$failed = $false

$proc = Start-Process -FilePath $exe -PassThru
try {
    $up = $false
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 500
        try { $null = Invoke-RestMethod "$base/api/health" -TimeoutSec 2; $up = $true; break } catch {}
    }
    if (-not $up) { throw "The app did not answer on $base" }

    # The loader opens the same database the app has open. Saved files land with no profile.
    Push-Location $root
    # A refusal is written to stderr, which PowerShell would treat as a failure of this script.
    $ErrorActionPreference = "Continue"
    cargo run -q -p sunshine-core --example add_property -- $data $example
    Check ($LASTEXITCODE -eq 0) "the example record loads"
    $again = cargo run -q -p sunshine-core --example add_property -- $data $example 2>&1
    Check ($LASTEXITCODE -ne 0 -and ($again -join " ") -match "already used") "loading it again is refused"
    $ErrorActionPreference = "Stop"
    Pop-Location

    $list = Invoke-RestMethod "$base/api/properties"
    Check ($list.properties.Count -eq 1) "the list shows one property"
    $p = $list.properties[0]
    Check ($p.address -eq "1646 Grandview Road" -and $p.pid -eq "008-724-806") "address and PID are stored"
    Check (($null -eq $p.created_by) -and ($p.collection_method -eq "imported")) "a loaded record has no profile and says it was imported"

    $detail = Invoke-RestMethod "$base/api/properties/$($p.id)"
    Check (@($detail.notes).Count -eq 3) "its source notes are kept"
    Check (($p.lot_size_sqft -eq 43560) -and ($p.lot_frontage_ft -eq 306) -and ($p.floor_area_sqft -eq 1903)) "the lot's sizes and the house's floor area are separate details"
    $l = $detail.listings[0]
    Check (@($detail.listings).Count -eq 1 -and $l.listing_number -eq "R3164590" -and $l.property_id -eq $p.id) "the sale listing is its own record, mapped to the property"
    Check (($l.current.asking_price -eq 949000) -and ($l.current.status -eq "active") -and ($l.current.observed_on -eq "2026-12-06")) "its price and status are dated sightings, not property details"
    Check ($null -eq $p.asking_price) "the property itself carries no price"

    # What the interface does: one request per action, with the app's own Origin and a profile.
    $new = @{ address = "99 Test Road"; community = "sechelt"; bedrooms = 2; lot_size_sqft = 10890; notes = @() } | ConvertTo-Json
    $made = Invoke-RestMethod -Method Post -Uri "$base/api/properties" -Headers $origin -ContentType "application/json" -Body $new
    Check ($made.property.created_by -eq "p1") "a record added in the app is attributed to the selected profile"

    try {
        Invoke-RestMethod -Method Post -Uri "$base/api/properties" -Headers @{ Origin = "http://evil.example"; "X-Profile" = "p1" } -ContentType "application/json" -Body $new | Out-Null
        Check $false "a foreign origin is refused"
    } catch { Check ($_.Exception.Response.StatusCode.value__ -eq 403) "a foreign origin is refused" }

    $edit = @{ address = "99 Test Road"; community = "sechelt"; bedrooms = 3; lot_size_sqft = 10890 } | ConvertTo-Json
    $edited = Invoke-RestMethod -Method Put -Uri "$base/api/properties/$($made.property.id)" -Headers $origin -ContentType "application/json" -Body $edit
    Check ($edited.property.bedrooms -eq 3 -and $edited.changes.Count -eq 2) "an edit is recorded in the history"

    # A listing is added to the new property by mistake, seen again, then moved to the right one.
    $listing = @{ listing_number = "R99"; observation = @{ observed_on = "2026-12-05"; status = "active"; asking_price = 500000; source_name = "Check" } } | ConvertTo-Json -Depth 5
    $listed = Invoke-RestMethod -Method Post -Uri "$base/api/properties/$($made.property.id)/listings" -Headers $origin -ContentType "application/json" -Body $listing
    $lid = $listed.listings[0].id
    Check (@($listed.listings).Count -eq 1 -and $listed.property.bedrooms -eq 3) "a listing can be added to a property without changing it"
    $again = @{ observed_on = "2026-12-06"; status = "active"; asking_price = 475000; source_name = "Check" } | ConvertTo-Json
    $seenAgain = Invoke-RestMethod -Method Post -Uri "$base/api/listings/$lid/observations" -Headers $origin -ContentType "application/json" -Body $again
    Check (($seenAgain.listings[0].current.asking_price -eq 475000) -and (@($seenAgain.listings[0].observations).Count -eq 2)) "seeing it again adds history and updates its current state"
    $move = @{ property_id = $p.id; reason = "check" } | ConvertTo-Json
    $moved = Invoke-RestMethod -Method Post -Uri "$base/api/listings/$lid/move" -Headers $origin -ContentType "application/json" -Body $move
    Check (($moved.property.id -eq $p.id) -and (@($moved.listings).Count -eq 2)) "a wrongly mapped listing can be moved to the right property"
    Check (@((Invoke-RestMethod "$base/api/properties/$($made.property.id)").listings).Count -eq 0) "and it is gone from the wrong one"

    $archived = Invoke-RestMethod -Method Post -Uri "$base/api/properties/$($made.property.id)/archive" -Headers $origin -ContentType "application/json" -Body (@{ reason = "check" } | ConvertTo-Json)
    Check ($archived.property.archived_at -ne $null) "a record can be archived"
    $active = Invoke-RestMethod "$base/api/properties"
    Check ($active.properties.Count -eq 1 -and $active.archived_count -eq 1) "an archived record leaves the list"
    $page = Invoke-WebRequest "$base/properties/$($p.id)" -UseBasicParsing
    Check ($page.StatusCode -eq 200) "the property page is served"

    if (-not $NoShots) {
        $env:SHOTS_PAGES = "property"
        $ErrorActionPreference = "Continue"
        node (Join-Path $PSScriptRoot "shots.mjs")
    }
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
if ($failed) { exit 1 }

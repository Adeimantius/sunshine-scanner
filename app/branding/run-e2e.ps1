# Starts the built app on a throwaway data folder, runs a browser end-to-end check, stops the app.
# Usage (from the app folder, after `cargo build -p sunshine-scanner`):
#   powershell -ExecutionPolicy Bypass -File branding/run-e2e.ps1                    # the full check
#   powershell -ExecutionPolicy Bypass -File branding/run-e2e.ps1 -Scenario stale    # stale-data behaviour
param([ValidateSet("main", "stale")][string]$Scenario = "main")

$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."
$exe = (Resolve-Path (Join-Path $root "target\debug\sunshine-scanner.exe")).Path
$data = Join-Path $root "target\e2e-data"
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
New-Item -ItemType Directory -Path $data | Out-Null
$env:SUNSHINE_DATA_DIR = (Resolve-Path $data).Path

# The checks import real data from the project's downloads/ cache, so they need no network.
$cache = Join-Path $root "..\downloads"
if (-not (Test-Path (Join-Path $cache "municipal_monthly_2026.csv"))) {
    throw "The downloads/ cache is missing. Run py scripts/build_ptt_dataset.py --refresh first."
}

if ($Scenario -eq "stale") {
    # Copy the cache and date every file 200 days ago, so the data was "collected" long ago.
    $old = Join-Path $root "target\stale-cache"
    if (Test-Path $old) { Remove-Item -Recurse -Force $old }
    New-Item -ItemType Directory -Path $old | Out-Null
    $when = (Get-Date).AddDays(-200)
    foreach ($year in 2019..2026) {
        foreach ($name in @("pkg_$year.json", "municipal_monthly_$year.csv")) {
            $copy = Join-Path $old $name
            Copy-Item (Join-Path $cache $name) $copy
            (Get-Item $copy).LastWriteTime = $when
        }
    }
    $env:SUNSHINE_PTT_CACHE = (Resolve-Path $old).Path
    $script = "e2e-stale.mjs"
} else {
    $env:SUNSHINE_PTT_CACHE = (Resolve-Path $cache).Path
    $script = "e2e.mjs"
}

$proc = Start-Process -FilePath $exe -PassThru
$code = 1
try {
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 500
        try { $null = Invoke-RestMethod "http://127.0.0.1:8787/api/health" -TimeoutSec 2; break } catch {}
    }
    $ErrorActionPreference = "Continue"
    node (Join-Path $PSScriptRoot $script)
    $code = $LASTEXITCODE
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}
exit $code

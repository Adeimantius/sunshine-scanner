# Starts the built app on a throwaway data folder, runs shots.mjs against it, and stops the app.
# Usage (from the app folder, after `cargo build -p sunshine-scanner`):
#   powershell -ExecutionPolicy Bypass -File branding/run-shots.ps1
$ErrorActionPreference = "Stop"
$root = Join-Path $PSScriptRoot ".."
$exe = (Resolve-Path (Join-Path $root "target\debug\sunshine-scanner.exe")).Path
$data = Join-Path $root "target\shots-data"
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
New-Item -ItemType Directory -Path $data | Out-Null
$env:SUNSHINE_DATA_DIR = (Resolve-Path $data).Path
$cache = Join-Path $root "..\downloads"
if (Test-Path (Join-Path $cache "municipal_monthly_2026.csv")) { $env:SUNSHINE_PTT_CACHE = (Resolve-Path $cache).Path }

$proc = Start-Process -FilePath $exe -PassThru
try {
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 500
        try { $null = Invoke-RestMethod "http://127.0.0.1:8787/api/health" -TimeoutSec 2; break } catch {}
    }
    if ($env:SUNSHINE_PTT_CACHE) {
        $null = Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:8787/api/sync" -Headers @{ Origin = "http://127.0.0.1:8787" } -ContentType "application/json" -Body "{}"
    }
    $ErrorActionPreference = "Continue"
    node (Join-Path $PSScriptRoot "shots.mjs")
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}

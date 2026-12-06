# Builds Sunshine Scanner for Windows.
#
# Output (under app\target\release):
#   sunshine-scanner.exe                                 standalone executable (interface embedded)
#   bundle\nsis\Sunshine Scanner_<version>_x64-setup.exe installer (skipped with -NoInstaller)
#
# Usage (from anywhere):
#   powershell -ExecutionPolicy Bypass -File app\scripts\build-windows.ps1
#   powershell -ExecutionPolicy Bypass -File app\scripts\build-windows.ps1 -NoInstaller
#   powershell -ExecutionPolicy Bypass -File app\scripts\build-windows.ps1 -Clean
#
# Prerequisites: Rust (MSVC toolchain, with the Visual Studio C++ build tools), Node, and WebView2
# (already on current Windows). The NSIS installer tool is downloaded by Tauri on first use.
param(
    [switch]$NoInstaller,  # build only the .exe, skip the NSIS installer
    [switch]$Clean         # remove node_modules and run a clean install first
)

$ErrorActionPreference = "Stop"
$app = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $app

function Require($name) {
    if (-not (Get-Command $name -ErrorAction SilentlyContinue)) {
        throw "'$name' was not found on PATH. Install it and try again."
    }
}
function Run($label, [scriptblock]$cmd) {
    Write-Host "`n==> $label" -ForegroundColor Cyan
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$label failed (exit code $LASTEXITCODE)" }
}

Require "node"
Require "npm.cmd"
Require "cargo"

if ($Clean -and (Test-Path "node_modules")) {
    Write-Host "Removing node_modules" -ForegroundColor Yellow
    Remove-Item -Recurse -Force "node_modules"
}

# `npm ci` installs exactly what package-lock.json says; fall back to `npm install` only if there
# is no lock file.
if (Test-Path "package-lock.json") {
    if ($Clean -or -not (Test-Path "node_modules")) { Run "npm ci" { npm.cmd ci } }
} else {
    Run "npm install" { npm.cmd install }
}

# Tauri runs `npm run build` (type-check + vite build into dist\) itself via beforeBuildCommand.
if ($NoInstaller) {
    Run "tauri build (exe only)" { npm.cmd run tauri -- build --no-bundle }
} else {
    Run "tauri build (exe + NSIS installer)" { npm.cmd run tauri -- build --bundles nsis }
}

$exe = Join-Path $app "target\release\sunshine-scanner.exe"
Write-Host "`nDone." -ForegroundColor Green
if (Test-Path $exe) { Write-Host "Executable: $exe" }
$installer = Get-ChildItem (Join-Path $app "target\release\bundle\nsis") -Filter "*-setup.exe" -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($installer) { Write-Host "Installer:  $($installer.FullName)" }

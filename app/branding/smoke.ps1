# Starts the built app against a throwaway data folder, checks it over HTTP, and stops it.
# Usage (from the app folder, after `cargo build -p sunshine-scanner`):
#   powershell -ExecutionPolicy Bypass -File branding/smoke.ps1 [-Screenshot out.png]
param([string]$Screenshot = "")

$ErrorActionPreference = "Stop"
$exe = Join-Path $PSScriptRoot "..\target\debug\sunshine-scanner.exe"
$data = Join-Path $PSScriptRoot "..\target\smoke-data"
if (Test-Path $data) { Remove-Item -Recurse -Force $data }
New-Item -ItemType Directory -Path $data | Out-Null
$env:SUNSHINE_DATA_DIR = (Resolve-Path $data).Path

$proc = Start-Process -FilePath (Resolve-Path $exe).Path -PassThru
try {
    $base = "http://127.0.0.1:8787"
    $ok = $false
    for ($i = 0; $i -lt 40; $i++) {
        Start-Sleep -Milliseconds 500
        try { $null = Invoke-RestMethod "$base/api/health" -TimeoutSec 2; $ok = $true; break } catch {}
    }
    if (-not $ok) { throw "The app did not answer on $base" }

    $session = Invoke-RestMethod "$base/api/session"
    "profiles: " + (($session.profiles | ForEach-Object { $_.name }) -join ", ") + "; is_local=" + $session.is_local
    $page = Invoke-WebRequest "$base/" -UseBasicParsing
    "index.html: $($page.StatusCode), $($page.Content.Length) bytes, CSP: " + $page.Headers["Content-Security-Policy"]
    $dash = Invoke-RestMethod "$base/api/dashboard"
    "community: $($dash.community.name); measures: $($dash.measures.Count)"
    $data = Invoke-RestMethod "$base/api/data"
    "next scan: $($data.schedule.next_run)"

    try { Invoke-WebRequest "$base/api/session" -Headers @{ Host = "evil.example:8787" } -UseBasicParsing | Out-Null; "BAD: foreign host accepted" }
    catch { "foreign Host header refused: $($_.Exception.Response.StatusCode.value__)" }

    $window = $null
    for ($i = 0; $i -lt 20 -and -not $window; $i++) {
        Start-Sleep -Milliseconds 500
        $proc.Refresh()
        if ($proc.MainWindowHandle -ne 0) { $window = $proc.MainWindowHandle }
    }
    "window handle found: $([bool]$window)"

    if ($Screenshot -and $window) {
        Add-Type -AssemblyName System.Drawing
        Add-Type @"
using System; using System.Runtime.InteropServices;
public struct RECT { public int Left, Top, Right, Bottom; }
public class Win { [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags); }
"@
        # PrintWindow asks the window to draw itself, so only the app is captured, never other
        # windows on screen. (CopyFromScreen would copy whatever is in front, including other apps.)
        Start-Sleep -Milliseconds 1500
        $r = New-Object RECT
        [Win]::GetWindowRect($window, [ref]$r) | Out-Null
        $w = $r.Right - $r.Left; $h = $r.Bottom - $r.Top
        $bmp = New-Object System.Drawing.Bitmap $w, $h
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $hdc = $g.GetHdc()
        $PW_RENDERFULLCONTENT = 2
        [Win]::PrintWindow($window, $hdc, $PW_RENDERFULLCONTENT) | Out-Null
        $g.ReleaseHdc($hdc)
        $bmp.Save($Screenshot, [System.Drawing.Imaging.ImageFormat]::Png)
        "screenshot saved: $Screenshot ($w x $h)"
    }
}
finally {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}

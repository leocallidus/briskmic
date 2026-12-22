$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$icoDir = Join-Path $root "assets\brand\ico"
$required = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
$files = @("briskmic.ico", "mic-active.ico", "mic-muted.ico", "mic-waiting.ico")
$failed = $false
foreach ($file in $files) {
    $path = Join-Path $icoDir $file
    if (-not (Test-Path $path)) { Write-Host "MISSING $file"; $failed = $true; continue }
    $bytes = [System.IO.File]::ReadAllBytes($path)
    $count = [BitConverter]::ToUInt16($bytes, 4)
    $sizes = @()
    for ($i = 0; $i -lt $count; $i++) {
        $off = 6 + 16 * $i
        $w = [int]$bytes[$off]
        if ($w -eq 0) { $w = 256 }
        $h = [int]$bytes[$off + 1]
        if ($h -eq 0) { $h = 256 }
        if ($w -ne $h) { Write-Host "NON-SQUARE $file $w x $h"; $failed = $true }
        $sizes += $w
    }
    $missing = $required | Where-Object { $_ -notin $sizes }
    if ($missing) { Write-Host "MISSING SIZES $file : $($missing -join ',')"; $failed = $true }
    else { Write-Host "OK $file sizes=$($sizes -join ',')" }
}
# State icons must differ byte-for-byte (silhouette/overlay, not just color).
$hashes = @{}
foreach ($state in @("mic-active", "mic-muted", "mic-waiting")) {
    $p = Join-Path $icoDir "$state.ico"
    if (Test-Path $p) { $hashes[$state] = (Get-FileHash $p -Algorithm SHA256).Hash }
}
if (($hashes.Values | Select-Object -Unique).Count -ne $hashes.Count) {
    Write-Host "STATE ICONS NOT DISTINCT"; $failed = $true
} else { Write-Host "OK distinct tray states: $($hashes.Keys -join ',')" }
if ($failed) { exit 1 }
Write-Host "PASS brand icon set"

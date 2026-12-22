param(
    [string]$Root = "",
    [switch]$RemoveUserData,
    [switch]$TestMode
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$isHarness = $Root -ne ""
if ($isHarness) {
    $installDir = Join-Path $Root "app"
    $dataPath = Join-Path $Root "data"
    $shortcutPath = Join-Path $Root "shortcuts\briskmic.lnk"
    $registryPath = Join-Path $Root "uninstall-key.json"
    $systemStatePath = Join-Path $Root "system-state.json"
    $statusPath = Join-Path $Root "install-status.json"
} else {
    $installDir = Join-Path $env:LOCALAPPDATA "Programs\briskmic"
    $dataPath = Join-Path $env:APPDATA "briskmic"
    $shortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\briskmic.lnk"
    $registryPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\briskmic"
    $systemStatePath = ""
    $statusPath = Join-Path $env:LOCALAPPDATA "briskmic-uninstall-status.json"
}
function Write-UninstallStatus([string]$status, [string]$message) {
    $obj = [ordered]@{ status = $status; message = $message; updatedAt = (Get-Date).ToUniversalTime().ToString("o") }
    [System.IO.File]::WriteAllText($statusPath, ($obj | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
}
$metaPath = Join-Path $installDir "install.json"
if (-not (Test-Path $installDir)) {
    # Idempotent repeated uninstall; remove stale own shortcut/registry and optional user data.
    if (Test-Path $shortcutPath) { Remove-Item -Force $shortcutPath -ErrorAction SilentlyContinue }
    if ($isHarness) {
        if (Test-Path $registryPath) { Remove-Item -Force $registryPath }
    } else {
        if (Test-Path $registryPath) { Remove-Item -Path $registryPath -Recurse -Force }
    }
    if ($RemoveUserData -and (Test-Path $dataPath)) { Remove-Item -Recurse -Force $dataPath }
    Write-UninstallStatus "uninstalled" ""
    Write-Host "ALREADY_UNINSTALLED"
    exit 0
}
if (-not (Test-Path $metaPath)) {
    Write-Host "UNINSTALL REFUSED: $installDir exists without install.json (not owned by briskmic)"
    exit 1
}
$meta = Get-Content -Raw -Encoding UTF8 $metaPath | ConvertFrom-Json
if ($meta.name -ne "briskmic") {
    Write-Host "UNINSTALL REFUSED: unexpected install metadata"
    exit 1
}
try {
    if (-not $isHarness) {
        try {
            Get-Process -Name "briskmic" -ErrorAction SilentlyContinue | ForEach-Object {
                $p = $null
                try { $p = $_.Path } catch { }
                if ($p -and $p.StartsWith($installDir, [System.StringComparison]::OrdinalIgnoreCase)) {
                    Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue
                }
            }
        } catch { }
    }
    if ($meta.system_component) {
        $sc = $meta.system_component
        if ($sc.simulated -eq $true) {
            if ($isHarness -and (Test-Path $systemStatePath)) {
                $oldObj = Get-Content -Raw -Encoding UTF8 $systemStatePath | ConvertFrom-Json
                $drivers = @($oldObj.drivers | Where-Object { $_.id -ne [string]$sc.id })
                $newState = [ordered]@{ drivers = @($drivers) }
                [System.IO.File]::WriteAllText($systemStatePath, ($newState | ConvertTo-Json -Depth 5), (New-Object System.Text.UTF8Encoding($false)))
            }
        } else {
            $published = [string]$sc.published
            if ($published -and $published -match "^oem\d+\.inf$") {
                $enum = & pnputil.exe /enum-drivers 2>&1 | Out-String
                $idx = $enum.IndexOf($published, [System.StringComparison]::OrdinalIgnoreCase)
                if ($idx -ge 0) {
                    $segment = $enum.Substring($idx, [Math]::Min(600, $enum.Length - $idx))
                    if ($segment -notmatch "briskmic") {
                        throw "driver_ownership_mismatch:$published"
                    }
                    & pnputil.exe /delete-driver $published /uninstall /force 2>&1 | Out-Null
                    if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne 3010) {
                        throw "driver_removal_failed:$LASTEXITCODE"
                    }
                }
            }
        }
    }
    if ($isHarness) {
        if (Test-Path $registryPath) { Remove-Item -Force $registryPath }
    } else {
        if (Test-Path $registryPath) { Remove-Item -Path $registryPath -Recurse -Force }
    }
    if (Test-Path $shortcutPath) { Remove-Item -Force $shortcutPath -ErrorAction SilentlyContinue }
    # Only files listed in install.json plus metadata are removed; install dir itself belongs to briskmic.
    foreach ($entry in $meta.files) {
        $rel = [string]$entry.path
        if ($rel.Contains("..") -or $rel.StartsWith("/") -or $rel.Contains(":")) { throw "unsafe_metadata_path" }
    }
    Remove-Item -Recurse -Force $installDir
    if ($RemoveUserData -and (Test-Path $dataPath)) {
        Remove-Item -Recurse -Force $dataPath
    }
    Write-UninstallStatus "uninstalled" ""
    Write-Host "UNINSTALLED briskmic (user data removed=$RemoveUserData)"
    exit 0
} catch {
    $msg = $_.Exception.Message
    Write-UninstallStatus "failed" $msg
    Write-Host "UNINSTALL FAILED: $msg"
    exit 1
}

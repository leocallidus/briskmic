param(
    [string]$PackageDir = $PSScriptRoot,
    [string]$Root = "",
    [string]$DataDir = "",
    [switch]$AllowUnsignedTest,
    [switch]$TestMode,
    [string]$SystemComponentDir = ""
)
$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest

function Fail-At([string]$stage) {
    if ($env:BRISKMIC_INSTALL_FAIL_AT -eq $stage) {
        throw "injected failure at $stage"
    }
}
function Is-Admin {
    $id = [Security.Principal.WindowsIdentity]::GetCurrent()
    $p = New-Object Security.Principal.WindowsPrincipal($id)
    return $p.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}
function Write-StatusFile([string]$path, [string]$status, [string]$message, [bool]$reboot) {
    $obj = [ordered]@{
        status = $status
        message = $message
        version = $version
        rebootRequired = $reboot
        updatedAt = (Get-Date).ToUniversalTime().ToString("o")
    }
    [System.IO.File]::WriteAllText($path, ($obj | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
}

$isHarness = $Root -ne ""
if ($isHarness) {
    if (-not $TestMode -and -not $AllowUnsignedTest) { throw "harness root requires -TestMode or -AllowUnsignedTest" }
    $installDir = Join-Path $Root "app"
    $dataPath = if ($DataDir) { $DataDir } else { Join-Path $Root "data" }
    $shortcutPath = Join-Path $Root "shortcuts\briskmic.lnk"
    $registryPath = Join-Path $Root "uninstall-key.json"
    $systemStatePath = Join-Path $Root "system-state.json"
    $backupDir = Join-Path $Root "app.backup"
    $statusPath = Join-Path $Root "install-status.json"
    $lockPath = Join-Path $Root "install.lock"
} else {
    $installDir = Join-Path $env:LOCALAPPDATA "Programs\briskmic"
    $dataPath = if ($DataDir) { $DataDir } else { Join-Path $env:APPDATA "briskmic" }
    $shortcutPath = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\briskmic.lnk"
    $registryPath = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\briskmic"
    $systemStatePath = ""
    $backupDir = Join-Path (Split-Path -Parent $installDir) "briskmic.backup"
    $statusPath = Join-Path $env:LOCALAPPDATA "briskmic-install-status.json"
    $lockPath = Join-Path (Split-Path -Parent $installDir) "briskmic.install.lock"
}
$version = "unknown"
$lockStream = $null
$hadOld = $false
$swapped = $false
$newDir = "$installDir.new"
$shortcutWritten = $false
$registryWritten = $false
$newDriverPublished = $null
$oldSystemState = $null
$oldInstallMeta = $null
$manifest = $null
$rebootRequired = $false
$systemStateWritten = $false

try {
    $parent = Split-Path -Parent $lockPath
    if (-not (Test-Path $parent)) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
    $lockStream = [System.IO.File]::Open($lockPath, [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::None)
    $manifestPath = Join-Path $PackageDir "manifest.json"
    if (-not (Test-Path $manifestPath)) { throw "manifest_missing" }
    $manifest = Get-Content -Raw -Encoding UTF8 $manifestPath | ConvertFrom-Json
    if ($manifest.name -ne "briskmic") { throw "manifest_name_invalid" }
    if ($manifest.arch -ne "x64") { throw "unsupported_architecture" }
    $version = [string]$manifest.version
    if (-not $version) { throw "manifest_version_missing" }
    if ([Environment]::Is64BitOperatingSystem -eq $false) { throw "64bit_windows_required" }
    $osBuild = [Environment]::OSVersion.Version.Build
    if ($osBuild -lt 22000) { throw "windows11_required" }

    # Integrities before touching disk/system.
    foreach ($entry in $manifest.files) {
        $rel = [string]$entry.path
        if ($rel.StartsWith("/") -or $rel.Contains("..") -or $rel.Contains(":")) { throw "unsafe_path_in_manifest" }
        $src = Join-Path $PackageDir $rel
        if (-not (Test-Path $src)) { throw "package_file_missing:$rel" }
        $actual = (Get-FileHash $src -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($actual -ne ([string]$entry.sha256).ToLowerInvariant()) { throw "package_hash_mismatch:$rel" }
    }

    if ($manifest.mode -eq "release") {
        if (-not $AllowUnsignedTest -and [string]$manifest.mode -ne "release") { throw "release_package_required" }
        if (-not $manifest.system_component -or $manifest.system_component.simulated -eq $true) {
            throw "missing_signed_system_component"
        }
        $verify = Join-Path $PackageDir "verify-signatures.ps1"
        & powershell -NoProfile -ExecutionPolicy Bypass -File $verify -Path (Join-Path $PackageDir "bin\briskmic.exe") -RequireValid
        if ($LASTEXITCODE -ne 0) { throw "client_signature_invalid" }
        $sysDir = Join-Path $PackageDir "system"
        if ($SystemComponentDir) { $sysDir = $SystemComponentDir }
        & powershell -NoProfile -ExecutionPolicy Bypass -File $verify -Path $sysDir -RequireValid -DriverPackage
        if ($LASTEXITCODE -ne 0) { throw "system_component_signature_invalid" }
    } elseif ($manifest.mode -eq "test-unsigned") {
        if (-not $AllowUnsignedTest -and -not $TestMode) { throw "unsigned_test_package_requires_explicit_flag" }
        Write-Host "WARNING: TEST-UNSIGNED package - local test stand only, not for release"
    } else {
        throw "unknown_package_mode"
    }

    if (-not (Test-Path $dataPath)) { New-Item -ItemType Directory -Force -Path $dataPath | Out-Null }

    # Stop only our own running client (never other processes).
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
    Fail-At "after-stop"

    $hadOld = Test-Path (Join-Path $installDir "install.json")
    if ($hadOld) {
        $oldInstallMeta = Get-Content -Raw -Encoding UTF8 (Join-Path $installDir "install.json") | ConvertFrom-Json
        if (Test-Path $backupDir) { Remove-Item -Recurse -Force $backupDir }
        Copy-Item -Recurse -Force $installDir $backupDir
    } elseif (Test-Path $installDir) {
        throw "install_directory_not_owned"
    }

    if (Test-Path $newDir) { Remove-Item -Recurse -Force $newDir }
    New-Item -ItemType Directory -Force -Path $newDir | Out-Null
    foreach ($entry in $manifest.files) {
        $rel = [string]$entry.path
        $src = Join-Path $PackageDir $rel
        $dst = Join-Path $newDir $rel
        $dstParent = Split-Path -Parent $dst
        if (-not (Test-Path $dstParent)) { New-Item -ItemType Directory -Force -Path $dstParent | Out-Null }
        Copy-Item -Force $src $dst
    }
    # Verify copied files before activation.
    foreach ($entry in $manifest.files) {
        $dst = Join-Path $newDir ([string]$entry.path)
        if (-not (Test-Path $dst)) { throw "copy_missing:$($entry.path)" }
        $h = (Get-FileHash $dst -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($h -ne ([string]$entry.sha256).ToLowerInvariant()) { throw "copy_hash_mismatch:$($entry.path)" }
    }
    Fail-At "after-app-copy"

    if ($hadOld) { Remove-Item -Recurse -Force $installDir }
    Move-Item -Path $newDir -Destination $installDir
    $swapped = $true
    Fail-At "after-swap"

    # System component transaction.
    $systemRecord = $null
    if ($manifest.system_component) {
        $sc = $manifest.system_component
        if ($sc.simulated -eq $true) {
            if (-not $TestMode) { throw "simulated_system_component_forbidden_outside_test_mode" }
            if (Test-Path $systemStatePath) { $oldSystemState = Get-Content -Raw -Encoding UTF8 $systemStatePath }
            $drivers = @()
            if ($oldSystemState) {
                $oldObj = $oldSystemState | ConvertFrom-Json
                $drivers = @($oldObj.drivers | Where-Object { $_.id -ne [string]$sc.name })
            }
            $rec = [ordered]@{ id = [string]$sc.name; version = [string]$sc.version; simulated = $true }
            $newState = [ordered]@{ drivers = @($drivers) + @($rec) }
            [System.IO.File]::WriteAllText($systemStatePath, ($newState | ConvertTo-Json -Depth 5), (New-Object System.Text.UTF8Encoding($false)))
            $systemStateWritten = $true
            $systemRecord = $rec
            Fail-At "after-component"
        } else {
            if (-not (Is-Admin)) { throw "elevation_required" }
            $inf = Join-Path $installDir ([string]$sc.inf)
            if (-not (Test-Path $inf)) { throw "system_inf_missing" }
            $before = & pnputil.exe /enum-drivers 2>&1 | Out-String
            $out = & pnputil.exe /add-driver $inf /install 2>&1 | Out-String
            $code = $LASTEXITCODE
            if ($code -eq 3010) { $rebootRequired = $true }
            elseif ($code -ne 0) { throw "pnputil_add_driver_failed:$code" }
            $m = [regex]::Match($out, "oem\d+\.inf", [System.Text.RegularExpressions.RegexOptions]::IgnoreCase)
            if ($m.Success) { $newDriverPublished = $m.Value }
            $systemRecord = @{ id = [string]$sc.name; version = [string]$sc.version; published = $newDriverPublished; simulated = $false }
            Fail-At "after-component"
        }
    } elseif ($manifest.mode -eq "release") {
        throw "missing_signed_system_component"
    }

    $installMeta = [ordered]@{
        name = "briskmic"
        version = $version
        mode = [string]$manifest.mode
        files = $manifest.files
        system_component = $systemRecord
        installedAt = (Get-Date).ToUniversalTime().ToString("o")
    }
    [System.IO.File]::WriteAllText((Join-Path $installDir "install.json"), ($installMeta | ConvertTo-Json -Depth 8), (New-Object System.Text.UTF8Encoding($false)))
    Fail-At "after-commit"

    if (-not $isHarness) {
        $shell = New-Object -ComObject WScript.Shell
        $shortcutParent = Split-Path -Parent $shortcutPath
        if (-not (Test-Path $shortcutParent)) { New-Item -ItemType Directory -Force -Path $shortcutParent | Out-Null }
        $lnk = $shell.CreateShortcut($shortcutPath)
        $lnk.TargetPath = Join-Path $installDir "bin\briskmic.exe"
        $ico = Get-ChildItem $installDir -Recurse -Filter "briskmic.ico" | Select-Object -First 1
        if ($ico) { $lnk.IconLocation = $ico.FullName }
        $lnk.WorkingDirectory = Split-Path -Parent $installDir
        $lnk.Save()
        $shortcutWritten = $true
        New-Item -Path $registryPath -Force | Out-Null
        Set-ItemProperty -Path $registryPath -Name DisplayName -Value "briskmic"
        Set-ItemProperty -Path $registryPath -Name DisplayVersion -Value $version
        Set-ItemProperty -Path $registryPath -Name InstallLocation -Value $installDir
        Set-ItemProperty -Path $registryPath -Name UninstallString -Value "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$installDir\uninstall.ps1`""
        Set-ItemProperty -Path $registryPath -Name Publisher -Value "briskmic"
        $registryWritten = $true
    } else {
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $shortcutPath) | Out-Null
        [System.IO.File]::WriteAllText($shortcutPath, "shortcut -> " + (Join-Path $installDir "bin\briskmic.exe"), (New-Object System.Text.UTF8Encoding($false)))
        $shortcutWritten = $true
        $reg = [ordered]@{
            DisplayName = "briskmic"
            DisplayVersion = $version
            InstallLocation = $installDir
            UninstallString = "uninstall.ps1"
            Publisher = "briskmic"
        }
        [System.IO.File]::WriteAllText($registryPath, ($reg | ConvertTo-Json -Depth 4), (New-Object System.Text.UTF8Encoding($false)))
        $registryWritten = $true
    }
    Fail-At "after-shortcut"

    if (Test-Path $backupDir) { Remove-Item -Recurse -Force $backupDir }
    Write-StatusFile $statusPath "installed" "" $rebootRequired
    Write-Host "INSTALLED briskmic $version ($($manifest.mode)) -> $installDir"
    if ($rebootRequired) {
        Write-Host "REBOOT_REQUIRED: system component will finish after reboot; audio is not started automatically"
        exit 3010
    }
    exit 0
} catch {
    $msg = $_.Exception.Message
    try {
        if (-not $isHarness -and $newDriverPublished) {
            & pnputil.exe /delete-driver $newDriverPublished /uninstall /force 2>&1 | Out-Null
        }
        if ($systemStateWritten -and $systemStatePath) {
            if ($oldSystemState -ne $null) {
                [System.IO.File]::WriteAllText($systemStatePath, $oldSystemState, (New-Object System.Text.UTF8Encoding($false)))
            } elseif (Test-Path $systemStatePath) {
                Remove-Item -Force $systemStatePath -ErrorAction SilentlyContinue
            }
        }
        if ($hadOld -and -not $swapped -and (Test-Path $backupDir)) {
            Remove-Item -Recurse -Force $backupDir -ErrorAction SilentlyContinue
        }
        if ($registryWritten) {
            if ($isHarness) { if (Test-Path $registryPath) { Remove-Item -Force $registryPath } }
            else { if (Test-Path $registryPath) { Remove-Item -Path $registryPath -Recurse -Force } }
        }
        if ($shortcutWritten -and (Test-Path $shortcutPath)) { Remove-Item -Force $shortcutPath -ErrorAction SilentlyContinue }
        if (Test-Path $newDir) { Remove-Item -Recurse -Force $newDir -ErrorAction SilentlyContinue }
        if ($swapped) {
            if (Test-Path $installDir) { Remove-Item -Recurse -Force $installDir -ErrorAction SilentlyContinue }
            if ($hadOld -and (Test-Path $backupDir)) { Move-Item -Path $backupDir -Destination $installDir }
        }
        Write-StatusFile $statusPath "failed" $msg $false
    } catch { }
    Write-Host "INSTALL FAILED: $msg"
    if ($msg -eq "elevation_required") { exit 2 }
    exit 1
} finally {
    if ($lockStream) { $lockStream.Dispose() }
}

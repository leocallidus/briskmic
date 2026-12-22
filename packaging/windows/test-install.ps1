$ErrorActionPreference = "Stop"
Set-StrictMode -Version Latest
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$installScript = Join-Path $scriptDir "install.ps1"
$uninstallScript = Join-Path $scriptDir "uninstall.ps1"
$tempBase = Join-Path $env:TEMP ("briskmic-install-test-" + $PID)
if (Test-Path $tempBase) { Remove-Item -Recurse -Force $tempBase }
New-Item -ItemType Directory -Force -Path $tempBase | Out-Null
$failures = New-Object System.Collections.Generic.List[string]
function Check([bool]$cond, [string]$label) {
    if ($cond) { Write-Host "PASS $label" } else { Write-Host "FAIL $label"; $failures.Add($label) }
}
function New-Package([string]$dir, [string]$version, [string]$content, [bool]$simulated, [string]$mode = "test-unsigned", [switch]$BadHash) {
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory -Force -Path (Join-Path $dir "bin") | Out-Null
    $exePath = Join-Path $dir "bin\briskmic.exe"
    [System.IO.File]::WriteAllText($exePath, $content, (New-Object System.Text.UTF8Encoding($false)))
    $hash = (Get-FileHash $exePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($BadHash) { $hash = ("0" * 64) }
    $files = @([ordered]@{ path = "bin/briskmic.exe"; sha256 = $hash; bytes = (Get-Item $exePath).Length })
    $sc = $null
    if ($simulated) {
        $sc = [ordered]@{ name = "briskmic-audio"; version = $version; inf = "system/briskmic-audio.inf"; sys = "system/briskmic-audio.sys"; cat = "system/briskmic-audio.cat"; simulated = $true }
    }
    $manifest = [ordered]@{
        name = "briskmic"; version = $version; arch = "x64"; os = "windows11"
        mode = $mode; marker = "TEST-ONLY"; system_component = $sc; files = $files
    }
    [System.IO.File]::WriteAllText((Join-Path $dir "manifest.json"), ($manifest | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding($false)))
}
function Invoke-Install([string]$pkg, [string]$root, [string]$failAt = "") {
    $env:BRISKMIC_INSTALL_FAIL_AT = $failAt
    $args = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $installScript, "-PackageDir", $pkg, "-Root", $root, "-TestMode", "-AllowUnsignedTest")
    $out = & powershell.exe @args 2>&1 | Out-String
    $code = $LASTEXITCODE
    $env:BRISKMIC_INSTALL_FAIL_AT = ""
    return @{ Code = $code; Output = $out }
}
function Invoke-Uninstall([string]$root, [switch]$RemoveUserData) {
    $args = @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $uninstallScript, "-Root", $root, "-TestMode")
    if ($RemoveUserData) { $args += "-RemoveUserData" }
    $out = & powershell.exe @args 2>&1 | Out-String
    return @{ Code = $LASTEXITCODE; Output = $out }
}
function AppContent([string]$root) {
    $p = Join-Path $root "app\bin\briskmic.exe"
    if (Test-Path $p) { return (Get-Content -Raw -Encoding UTF8 $p) } else { return "<none>" }
}
try {
    $root = Join-Path $tempBase "stand"
    New-Item -ItemType Directory -Force -Path (Join-Path $root "data") | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $root "data\settings.json"), "USER-DATA-SENTINEL", (New-Object System.Text.UTF8Encoding($false)))
    $pkg1 = Join-Path $tempBase "pkg-0.1.0"
    $pkg2 = Join-Path $tempBase "pkg-0.1.1"
    $pkg3 = Join-Path $tempBase "pkg-0.1.2"
    $pkgBad = Join-Path $tempBase "pkg-bad"
    $pkgRelease = Join-Path $tempBase "pkg-release"
    New-Package $pkg1 "0.1.0" "MOCK-APP-V1" $false
    New-Package $pkg2 "0.1.1" "MOCK-APP-V2" $true
    New-Package $pkg3 "0.1.2" "MOCK-APP-V3" $true
    New-Package $pkgBad "0.1.2" "MOCK-APP-BAD" $true -BadHash
    New-Package $pkgRelease "0.1.2" "MOCK-APP-REL" $false -mode "release"

    $r = Invoke-Install $pkg1 $root
    Check ($r.Code -eq 0) "clean install v0.1.0 exit 0 ($($r.Output.Trim()))"
    Check ((AppContent $root) -eq "MOCK-APP-V1") "installed v0.1.0 binary"
    Check ((Test-Path (Join-Path $root "app\install.json"))) "install metadata present"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "clean install preserves user data"
    Check ((Get-Content -Raw (Join-Path $root "install-status.json") | ConvertFrom-Json).status -eq "installed") "status installed"
    Check (-not (Test-Path (Join-Path $root "app.new"))) "no staging dir left"

    $r = Invoke-Install $pkg1 $root
    Check ($r.Code -eq 0) "idempotent repeat install exit 0"
    $apps = @(Get-ChildItem $root -Directory | Where-Object { $_.Name -like "app*" })
    Check ($apps.Count -eq 1) "repeat install leaves single app dir"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "repeat install keeps data"

    $r = Invoke-Install $pkg2 $root
    Check ($r.Code -eq 0) "upgrade N -> N+1 exit 0 ($($r.Output.Trim()))"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "upgrade replaced binary"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "upgrade preserves settings/trust"
    $sys = Get-Content -Raw (Join-Path $root "system-state.json") | ConvertFrom-Json
    Check (@($sys.drivers).Count -eq 1 -and $sys.drivers[0].version -eq "0.1.1") "system component recorded after upgrade"
    Check ((Get-Content -Raw (Join-Path $root "app\install.json") | ConvertFrom-Json).version -eq "0.1.1") "metadata version 0.1.1"

    $r = Invoke-Install $pkg3 $root -failAt "after-app-copy"
    Check ($r.Code -ne 0) "failure after app copy returns non-zero"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "failure after app copy rolls back binary"
    $sys = Get-Content -Raw (Join-Path $root "system-state.json") | ConvertFrom-Json
    Check ($sys.drivers[0].version -eq "0.1.1") "failure after app copy leaves system component unchanged"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "failed update preserves user data"
    Check (-not (Test-Path (Join-Path $root "app.new"))) "failed update removes staging dir"

    $r = Invoke-Install $pkg3 $root -failAt "after-component"
    Check ($r.Code -ne 0) "failure after component install returns non-zero"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "failure after component rolls back app binary"
    $sys = Get-Content -Raw (Join-Path $root "system-state.json") | ConvertFrom-Json
    Check ($sys.drivers[0].version -eq "0.1.1") "failure after component rolls back simulated system state"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "failed component update preserves data"

    $r = Invoke-Install $pkgBad $root
    Check ($r.Code -ne 0) "invalid package hash rejected"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "invalid package leaves working version"

    $r = Invoke-Install $pkgRelease $root
    Check ($r.Code -ne 0) "unsigned/componentless release package rejected"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "rejected release leaves working version"

    $r = Invoke-Install $pkg3 $root -failAt "after-stop"
    Check ($r.Code -ne 0) "failure before changes rejected"
    Check ((AppContent $root) -eq "MOCK-APP-V2") "early failure leaves existing version"

    $u = Invoke-Uninstall $root
    Check ($u.Code -eq 0) "uninstall exit 0 ($($u.Output.Trim()))"
    Check (-not (Test-Path (Join-Path $root "app"))) "uninstall removes app dir"
    Check ((Get-Content -Raw (Join-Path $root "data\settings.json")) -eq "USER-DATA-SENTINEL") "default uninstall keeps user data"
    Check (-not (Test-Path (Join-Path $root "shortcuts\briskmic.lnk"))) "uninstall removes shortcut"
    Check (-not (Test-Path (Join-Path $root "uninstall-key.json"))) "uninstall removes registration"
    $sys = Get-Content -Raw (Join-Path $root "system-state.json") | ConvertFrom-Json
    Check (@($sys.drivers).Count -eq 0) "uninstall removes owned system component record"
    $u2 = Invoke-Uninstall $root
    Check ($u2.Code -eq 0) "repeat uninstall idempotent"

    $r = Invoke-Install $pkg2 $root
    Check ($r.Code -eq 0) "reinstall after uninstall works"
    $u3 = Invoke-Uninstall $root -RemoveUserData
    Check ($u3.Code -eq 0) "uninstall with data removal exit 0"
    Check (-not (Test-Path (Join-Path $root "data"))) "explicit uninstall removes user data"
    Check (-not (Test-Path (Join-Path $root "app"))) "app removed after second cycle"

    if ($failures.Count -gt 0) {
        Write-Host "FAILED checks: $($failures -join '; ')"
        exit 1
    }
    Write-Host "PASS T18 transaction scenarios (isolated harness; no system changes, no signature claims)"
    exit 0
} finally {
    $env:BRISKMIC_INSTALL_FAIL_AT = ""
    if ($failures.Count -eq 0 -and (Test-Path $tempBase)) { Remove-Item -Recurse -Force $tempBase -ErrorAction SilentlyContinue }
}

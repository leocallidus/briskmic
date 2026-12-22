param(
    [ValidateSet("release", "test-unsigned")][string]$Mode = "release",
    [string]$SystemComponentDir = "",
    [string]$OutputRoot = ""
)
$ErrorActionPreference = "Stop"
$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent (Split-Path -Parent $scriptDir)
if (-not $OutputRoot) { $OutputRoot = Join-Path $root "dist" }
$version = "0.1.0"
$name = "briskmic-$version-windows-x64"
$modeSuffix = if ($Mode -eq "test-unsigned") { "-test" } else { "" }
$stage = Join-Path $OutputRoot ($name + $modeSuffix)
$zipPath = Join-Path $OutputRoot ($name + $modeSuffix + ".zip")

Write-Host "== build release client ($Mode) =="
Push-Location $root
try {
    & cargo build --locked --release -p bm-desktop --target x86_64-pc-windows-msvc
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)" }
} finally {
    Pop-Location
}
$exe = Join-Path $root "target\x86_64-pc-windows-msvc\release\briskmic.exe"
if (-not (Test-Path $exe)) { throw "built executable not found: $exe" }

if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force -Path (Join-Path $stage "bin") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "docs") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $stage "icons") | Out-Null
Copy-Item -Force $exe (Join-Path $stage "bin\briskmic.exe")
Copy-Item -Force (Join-Path $scriptDir "install.ps1") (Join-Path $stage "install.ps1")
Copy-Item -Force (Join-Path $scriptDir "uninstall.ps1") (Join-Path $stage "uninstall.ps1")
Copy-Item -Force (Join-Path $scriptDir "verify-signatures.ps1") (Join-Path $stage "verify-signatures.ps1")
Copy-Item -Force (Join-Path $scriptDir "NOTICES.txt") (Join-Path $stage "NOTICES.txt")
$guideRu = Join-Path $root "docs\USER-GUIDE.md"
$guideEn = Join-Path $root "docs\USER-GUIDE-EN.md"
if (Test-Path $guideRu) { Copy-Item -Force $guideRu (Join-Path $stage "docs\USER-GUIDE.md") }
if (Test-Path $guideEn) { Copy-Item -Force $guideEn (Join-Path $stage "docs\USER-GUIDE-EN.md") }
Copy-Item -Force (Join-Path $root "assets\brand\ico\*") (Join-Path $stage "icons\")

$component = $null
if ($Mode -eq "release") {
    if (-not $SystemComponentDir -or -not (Test-Path $SystemComponentDir)) {
        throw "RELEASE BLOCKED: signed system audio component package (-SystemComponentDir) is required"
    }
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $scriptDir "verify-signatures.ps1") -Path (Join-Path $stage "bin\briskmic.exe") -RequireValid
    if ($LASTEXITCODE -ne 0) { throw "RELEASE BLOCKED: client executable is not signed with a valid publisher chain" }
    & powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $scriptDir "verify-signatures.ps1") -Path $SystemComponentDir -RequireValid -DriverPackage
    if ($LASTEXITCODE -ne 0) { throw "RELEASE BLOCKED: system audio component signature/catalog check failed" }
    New-Item -ItemType Directory -Force -Path (Join-Path $stage "system") | Out-Null
    Copy-Item -Recurse -Force (Join-Path $SystemComponentDir "*") (Join-Path $stage "system\")
    $inf = Get-ChildItem (Join-Path $stage "system") -Recurse -Filter *.inf | Select-Object -First 1
    if (-not $inf) { throw "RELEASE BLOCKED: system component package has no INF" }
    $sys = Get-ChildItem (Join-Path $stage "system") -Recurse -Filter *.sys | Select-Object -First 1
    $cat = Get-ChildItem (Join-Path $stage "system") -Recurse -Filter *.cat | Select-Object -First 1
    if (-not $sys -or -not $cat) { throw "RELEASE BLOCKED: system component requires INF, SYS and CAT" }
    $component = [ordered]@{
        name = "briskmic-audio"
        version = $version
        inf = ("system/" + $inf.Name)
        sys = ("system/" + $sys.Name)
        cat = ("system/" + $cat.Name)
        simulated = $false
    }
}

$manifestFiles = @()
$allFiles = Get-ChildItem $stage -Recurse -File | Sort-Object FullName
foreach ($f in $allFiles) {
    $rel = $f.FullName.Substring($stage.Length + 1).Replace("\", "/")
    if ($rel -eq "manifest.json" -or $rel -eq "SHA256SUMS.txt") { continue }
    $hash = (Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $manifestFiles += [ordered]@{ path = $rel; sha256 = $hash; bytes = $f.Length }
}
$manifest = [ordered]@{
    name = "briskmic"
    version = $version
    arch = "x64"
    os = "windows11"
    mode = $Mode
    marker = if ($Mode -eq "test-unsigned") { "TEST-UNSIGNED - NOT FOR RELEASE" } else { "RELEASE-REQUIRES-VERIFIED-SIGNATURES" }
    system_component = $component
    files = $manifestFiles
}
$manifestJson = $manifest | ConvertTo-Json -Depth 8
[System.IO.File]::WriteAllText((Join-Path $stage "manifest.json"), $manifestJson, (New-Object System.Text.UTF8Encoding($false)))

$sums = New-Object System.Collections.Generic.List[string]
foreach ($f in (Get-ChildItem $stage -Recurse -File | Sort-Object FullName)) {
    if ($f.Name -eq "SHA256SUMS.txt") { continue }
    $rel = $f.FullName.Substring($stage.Length + 1).Replace("\", "/")
    $h = (Get-FileHash $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $sums.Add("$h  $rel")
}
[System.IO.File]::WriteAllText((Join-Path $stage "SHA256SUMS.txt"), ($sums -join "`n") + "`n", (New-Object System.Text.UTF8Encoding($false)))

# Deterministic zip: sorted entries, fixed timestamp 1980-01-01, explicit compression level.
if (Test-Path $zipPath) { Remove-Item -Force $zipPath }
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
try {
    $zipFiles = Get-ChildItem $stage -Recurse -File | Sort-Object FullName
    foreach ($f in $zipFiles) {
        $rel = $f.FullName.Substring($stage.Length + 1).Replace("\", "/")
        $entry = $zip.CreateEntry($rel, [System.IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [DateTimeOffset]::Parse("1980-01-01T00:00:00Z")
        $out = $entry.Open()
        try {
            $bytes = [System.IO.File]::ReadAllBytes($f.FullName)
            $out.Write($bytes, 0, $bytes.Length)
        } finally { $out.Dispose() }
    }
} finally { $zip.Dispose() }
$zipHash = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
[System.IO.File]::WriteAllText("$zipPath.sha256", "$zipHash *briskmic-$version-windows-x64$modeSuffix.zip`n", (New-Object System.Text.UTF8Encoding($false)))
if ($Mode -eq "test-unsigned") {
    Write-Host "TEST PACKAGE (UNSIGNED, NOT FOR RELEASE): $zipPath"
} else {
    Write-Host "RELEASE PACKAGE: $zipPath"
}
Write-Host "SHA256 $zipHash"
Write-Host "STAGE $stage"
exit 0

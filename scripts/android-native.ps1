# Build libbriskmic.so for Android arm64-v8a using NDK r30 on Windows.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Set-Location $root
if (-not $env:ANDROID_HOME) {
    $raw = @(
        (Join-Path $env:LOCALAPPDATA "Android\Sdk"),
        $env:ANDROID_SDK_ROOT
    )
    $candidates = @($raw | Where-Object { $_ -and (Test-Path $_) })
    if ($candidates.Count -eq 0) { throw "ANDROID_HOME is not set and default SDK was not found" }
    $env:ANDROID_HOME = [string]$candidates[0]
}
if (-not $env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT = $env:ANDROID_HOME }
$ndkVersion = if ($env:BRISKMIC_NDK_VERSION) { $env:BRISKMIC_NDK_VERSION } else { "30.0.16248370" }
if (-not $env:BRISKMIC_NDK_BIN) {
    $candidates = @(
        "$env:ANDROID_HOME\ndk\$ndkVersion\toolchains\llvm\prebuilt\windows-x86_64\bin",
        "$env:ANDROID_HOME\ndk\$ndkVersion\toolchains\llvm\prebuilt\linux-x86_64\bin"
    )
    $found = @($candidates | Where-Object { Test-Path $_ }) | Select-Object -First 1
    if (-not $found) { throw "NDK $ndkVersion toolchain not found under $env:ANDROID_HOME\ndk" }
    $env:BRISKMIC_NDK_BIN = [string]$found
}
$clang = Join-Path $env:BRISKMIC_NDK_BIN "aarch64-linux-android29-clang.cmd"
if (-not (Test-Path $clang)) {
    $clang = Join-Path $env:BRISKMIC_NDK_BIN "aarch64-linux-android29-clang"
}
if (-not (Test-Path $clang)) { throw "NDK clang wrapper not found: $clang" }
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
$env:CC_aarch64_linux_android = $clang
$env:AR_aarch64_linux_android = Join-Path $env:BRISKMIC_NDK_BIN "llvm-ar.exe"
if (-not (Test-Path $env:AR_aarch64_linux_android)) { $env:AR_aarch64_linux_android = Join-Path $env:BRISKMIC_NDK_BIN "llvm-ar" }
& cargo build --locked --target aarch64-linux-android --release -p bm-android
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$outDir = "apps/android/app/build/native/arm64-v8a"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
Copy-Item -Force "target/aarch64-linux-android/release/libbriskmic.so" "$outDir/libbriskmic.so"
if ($env:CARGO_TARGET_DIR) {
    $alt = Join-Path $env:CARGO_TARGET_DIR "aarch64-linux-android/release/libbriskmic.so"
    if (Test-Path $alt) { Copy-Item -Force $alt "$outDir/libbriskmic.so" }
}
Write-Host "Android native library copied to $outDir/libbriskmic.so"

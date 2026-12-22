#!/usr/bin/env bash
# Source from any directory: locate the project relative to this file and keep
# an explicitly supplied ANDROID_HOME / ANDROID_SDK_ROOT.
_project_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
if [[ -d "$_project_root/.tools/rustup" && -d "$_project_root/.tools/cargo" && -x "$_project_root/.tools/rustup/toolchains/1.100.1-x86_64-unknown-linux-gnu/bin/rustc" && "$(uname -s)" == Linux ]]; then
    : "${RUSTUP_HOME:=$_project_root/.tools/rustup}"
    : "${CARGO_HOME:=$_project_root/.tools/cargo}"
    export RUSTUP_HOME CARGO_HOME
fi
if [[ -z "${ANDROID_HOME:-}" ]]; then
    if [[ -n "${ANDROID_SDK_ROOT:-}" ]]; then
        ANDROID_HOME="$ANDROID_SDK_ROOT"
    elif [[ -d "$HOME/Android/Sdk" ]]; then
        ANDROID_HOME="$HOME/Android/Sdk"
    elif [[ -d "${LOCALAPPDATA:-}/Android/Sdk" ]]; then
        ANDROID_HOME="${LOCALAPPDATA}/Android/Sdk"
    else
        ANDROID_HOME="$HOME/Android/Sdk"
    fi
fi
export ANDROID_HOME
: "${ANDROID_SDK_ROOT:=$ANDROID_HOME}"
export ANDROID_SDK_ROOT
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
: "${CARGO_BUILD_JOBS:=5}"
export CARGO_BUILD_JOBS
if [[ -n "${BRISKMIC_NDK_BIN:-}" ]]; then
    NDK_BIN="$BRISKMIC_NDK_BIN"
else
    _ndk_version="${BRISKMIC_NDK_VERSION:-30.0.16248370}"
    _host_tag="$(uname -s | tr '[:upper:]' '[:lower:]')"
    if [[ "$_host_tag" == mingw* || "$_host_tag" == msys* || "$_host_tag" == cygwin* ]]; then
        _prebuilt="windows-x86_64"
    else
        _prebuilt="linux-x86_64"
    fi
    NDK_BIN="$ANDROID_HOME/ndk/$_ndk_version/toolchains/llvm/prebuilt/$_prebuilt/bin"
    unset _ndk_version _host_tag _prebuilt
fi
export NDK_BIN
if [[ -x "$NDK_BIN/aarch64-linux-android29-clang" ]]; then
    _clang="$NDK_BIN/aarch64-linux-android29-clang"
else
    _clang="$NDK_BIN/aarch64-linux-android29-clang.cmd"
fi
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$_clang"
export CC_aarch64_linux_android="$_clang"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"
unset _clang _project_root

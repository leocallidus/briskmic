#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/dev-env.sh

cargo build --locked --target aarch64-linux-android --release -p bm-android
mkdir -p apps/android/app/build/native/arm64-v8a
cp -f target/aarch64-linux-android/release/libbriskmic.so apps/android/app/build/native/arm64-v8a/libbriskmic.so
if [[ -n "${CARGO_TARGET_DIR:-}" && -f "$CARGO_TARGET_DIR/aarch64-linux-android/release/libbriskmic.so" ]]; then
    cp -f "$CARGO_TARGET_DIR/aarch64-linux-android/release/libbriskmic.so" apps/android/app/build/native/arm64-v8a/libbriskmic.so
fi
echo "Android native library copied to apps/android/app/build/native/arm64-v8a/libbriskmic.so"

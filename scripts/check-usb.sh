#!/usr/bin/env bash
# Synthetic USB scenario on exactly one selected physical Pixel 8 Pro.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
source scripts/dev-env.sh
: "${BRISKMIC_TEST_SERIAL:?Specify the physical USB device via BRISKMIC_TEST_SERIAL}"
: "${BRISKMIC_ADB:=${ANDROID_HOME:-$HOME/Android/Sdk}/platform-tools/adb}"
[[ -x "$BRISKMIC_ADB" ]] || BRISKMIC_ADB="$(command -v adb || true)"
[[ -n "$BRISKMIC_ADB" && -x "$BRISKMIC_ADB" ]] || { echo "ADB not found" >&2; exit 1; }
phone=("$BRISKMIC_ADB" -s "$BRISKMIC_TEST_SERIAL")
[[ "$("${phone[@]}" get-state 2>/dev/null)" == device ]] || { echo "Target is not in device state" >&2; exit 1; }
[[ "$("${phone[@]}" get-devpath)" == usb:* ]] || { echo "Target is not a physical USB device" >&2; exit 1; }
[[ "$("${phone[@]}" shell getprop ro.product.device | tr -d '\r')" == husky ]] || { echo "Target codename is not husky" >&2; exit 1; }
[[ "$("${phone[@]}" shell getprop ro.product.model | tr -d '\r')" == 'Pixel 8 Pro' ]] || { echo "Target model is not Pixel 8 Pro" >&2; exit 1; }
sdk="$("${phone[@]}" shell getprop ro.build.version.sdk | tr -d '\r')"
echo "Pixel 8 Pro verified · API $sdk · physical USB"
before="$("${phone[@]}" reverse --list | sort)"
cargo build --locked --release --target aarch64-linux-android -p bm-session --example phone_fixture
cargo build --locked -p bm-linux --example usb_fixture
p="$("${phone[@]}" shell mktemp /data/local/tmp/briskmic-XXXXXXXX | tr -d '\r')"
[[ "$p" =~ ^/data/local/tmp/briskmic-[a-zA-Z0-9]+$ ]]
cleanup() {
    "${phone[@]}" shell rm -f "$p" >/dev/null 2>&1 || true
}
trap cleanup EXIT
"${phone[@]}" push target/aarch64-linux-android/release/examples/phone_fixture "$p" >/dev/null
"${phone[@]}" shell chmod 700 "$p"
target/debug/examples/usb_fixture "$p"
after="$("${phone[@]}" reverse --list | sort)"
[[ "$before" == "$after" ]]
echo 'PASS · reverse list unchanged'

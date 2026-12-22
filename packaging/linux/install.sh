#!/usr/bin/env bash
# Per-user installation without root. Removes nothing except installed files.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
prefix="${PREFIX:-$HOME/.local}"
binary="${BRISKMIC_BINARY:-$root/target/release/briskmic}"
[[ -x "$binary" ]] || { echo "Сначала соберите: cargo build --locked --release -p bm-desktop" >&2; exit 1; }
install -Dm755 "$binary" "$prefix/bin/briskmic"
install -Dm644 "$root/packaging/linux/briskmic.desktop" "$prefix/share/applications/briskmic.desktop"
install -Dm644 "$root/assets/brand/briskmic.svg" "$prefix/share/icons/hicolor/scalable/apps/briskmic.svg"
for size in 16 24 32 48 64 128 256 512; do
    install -Dm644 "$root/assets/brand/briskmic-$size.png" \
        "$prefix/share/icons/hicolor/${size}x${size}/apps/briskmic.png"
done
echo "Установлено в $prefix. Настройки пользователя не изменялись."

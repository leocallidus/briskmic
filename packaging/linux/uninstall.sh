#!/usr/bin/env bash
# Remove only files installed by install.sh from the selected prefix.
set -euo pipefail
prefix="${PREFIX:-$HOME/.local}"
rm -f "$prefix/bin/briskmic" "$prefix/share/applications/briskmic.desktop"
rm -f "$prefix/share/icons/hicolor/scalable/apps/briskmic.svg"
for size in 16 24 32 48 64 128 256 512; do
    rm -f "$prefix/share/icons/hicolor/${size}x${size}/apps/briskmic.png"
done
echo "Удалены файлы briskmic из $prefix. Конфигурация и пары не затрагивались."

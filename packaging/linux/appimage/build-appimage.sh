#!/usr/bin/env bash
# Build a portable AppImage from a prepared usr/ tree. Usage: build-appimage.sh <stage> <out> <version>
set -euo pipefail
stage="$(cd "${1:?stage}" && pwd)"
out="${2:?out}"
version="${3:?version}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../../.." && pwd)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Некорректная версия: $version" >&2; exit 1; }
[[ -d "$stage/usr" ]] || { echo "Нет подготовленного дерева $stage/usr" >&2; exit 1; }
tool="${APPIMAGETOOL:-appimagetool}"
command -v "$tool" >/dev/null || { echo "Нужен appimagetool" >&2; exit 1; }
runtime_args=()
if [[ -n "${APPIMAGE_RUNTIME_FILE:-}" ]]; then
  [[ -f "$APPIMAGE_RUNTIME_FILE" ]] || { echo "Нет runtime-файла: $APPIMAGE_RUNTIME_FILE" >&2; exit 1; }
  runtime_args=(--runtime-file "$APPIMAGE_RUNTIME_FILE")
fi
mkdir -p "$out"
work="$(mktemp -d /tmp/briskmic-appimage.XXXXXX)"
trap 'rm -rf "$work"' EXIT
appdir="$work/AppDir"
mkdir -p "$appdir"
cp -a "$stage/usr" "$appdir/usr"
install -m755 "$here/AppRun" "$appdir/AppRun"
install -m644 "$root/packaging/linux/briskmic.desktop" "$appdir/briskmic.desktop"
install -m644 "$root/assets/brand/briskmic-256.png" "$appdir/briskmic.png"
install -Dm644 "$root/assets/brand/briskmic.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/briskmic.svg"
target="$out/briskmic-${version}-x86_64.AppImage"
rm -f "$target"
ARCH=x86_64 "$tool" --no-appstream "${runtime_args[@]}" "$appdir" "$target" >&2
chmod 0755 "$target"
echo "$target"

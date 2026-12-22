#!/usr/bin/env bash
# Build a .deb from a prepared usr/ tree. Usage: build-deb.sh <stage> <out> <version> <revision>
set -euo pipefail
stage="${1:?stage}"
out="${2:?out}"
version="${3:?version}"
revision="${4:-1}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Некорректная версия: $version" >&2; exit 1; }
[[ "$revision" =~ ^[1-9][0-9]*$ ]] || { echo "Некорректная ревизия: $revision" >&2; exit 1; }
[[ -d "$stage/usr" ]] || { echo "Нет подготовленного дерева $stage/usr" >&2; exit 1; }
command -v dpkg-deb >/dev/null || { echo "Нужен dpkg-deb" >&2; exit 1; }
mkdir -p "$out"
work="$(mktemp -d /tmp/briskmic-deb.XXXXXX)"
trap 'rm -rf "$work"' EXIT
root="$work/root"
mkdir -p "$root/DEBIAN"
cp -a "$stage/usr" "$root/usr"
installed_size="$(du -sk "$root/usr" | awk '{print $1}')"
sed -e "s/@VERSION@/$version/g" -e "s/@REVISION@/$revision/g" -e "s/@INSTALLED_SIZE@/$installed_size/g" \
  "$here/control.in" > "$root/DEBIAN/control"
find "$root/usr" -type d -exec chmod 0755 {} +
find "$root/usr" -type f -exec chmod go-w {} +
chmod 0755 "$root/usr/bin/briskmic"
target="$out/briskmic_${version}-${revision}_amd64.deb"
rm -f "$target"
dpkg-deb --root-owner-group --build "$root" "$target" >/dev/null
echo "$target"

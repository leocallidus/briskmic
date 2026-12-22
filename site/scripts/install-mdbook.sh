#!/usr/bin/env bash
# Download a pinned mdBook binary and verify its SHA-256 before use.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
lock="$root/tools.lock.json"
version="$(node -p "require('$lock').mdbook.version")"
url="$(node -p "require('$lock').mdbook.url")"
expected="$(node -p "require('$lock').mdbook.sha256")"
dest="${MDBOOK_DIR:-$root/.tools/bin}"
mkdir -p "$dest"
if [[ -x "$dest/mdbook" ]] && "$dest/mdbook" --version 2>/dev/null | grep -q "v$version"; then
  echo "mdBook v$version уже установлен: $dest/mdbook"
  exit 0
fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
curl --fail --show-error --silent --location --retry 3 --max-time 180 -o "$tmp/mdbook.tar.gz" "$url"
actual="$(sha256sum "$tmp/mdbook.tar.gz" | awk '{print $1}')"
if [[ "$actual" != "$expected" ]]; then
  echo "Ошибка контрольной суммы mdBook: ожидалось $expected, получено $actual" >&2
  exit 1
fi
tar -xzf "$tmp/mdbook.tar.gz" -C "$tmp"
install -m 0755 "$tmp/mdbook" "$dest/mdbook"
echo "Установлен mdBook v$version: $dest/mdbook (SHA-256 архива $actual)"

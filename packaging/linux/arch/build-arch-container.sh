#!/usr/bin/env bash
# Build a .pkg.tar.zst inside an isolated Arch Linux container when makepkg is unavailable on host.
# Usage: build-arch-container.sh <PKGBUILD> <stage> <out> <version> <release>
set -euo pipefail
pkgbuild="$(cd "$(dirname "${1:?PKGBUILD}")" && pwd)/$(basename "$1")"
stage="$(cd "${2:?stage}" && pwd)"
out="$(cd "${3:?out}" && pwd)"
version="${4:?version}"
release="${5:-1}"
image="${ARCH_CONTAINER_IMAGE:-docker.io/library/archlinux:latest}"
target="briskmic-${version}-${release}-x86_64.pkg.tar.zst"
engine=""
if command -v podman >/dev/null 2>&1 && podman info >/dev/null 2>&1; then
  engine=podman
elif command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
  engine=docker
else
  echo "Нет makepkg и недоступен ни podman, ни docker для сборки Arch-пакета" >&2
  exit 1
fi
rm -f "$out/$target"
"$engine" run --rm \
  -e "BRISKMIC_VERSION=$version" \
  -e "BRISKMIC_PKGREL=$release" \
  -v "$pkgbuild:/input/PKGBUILD:ro" \
  -v "$stage:/stage:ro" \
  -v "$out:/out:rw" \
  "$image" bash -lc '
set -euo pipefail
pacman -Sy --noconfirm --needed fakeroot >/dev/null 2>&1
if ! id -u builder >/dev/null 2>&1; then useradd -m -u 1000 builder; fi
cp /input/PKGBUILD /home/builder/PKGBUILD
install -d -o builder -g builder /home/builder/out
chown builder:builder /home/builder/PKGBUILD
su builder -s /bin/bash -c "cd /home/builder && HOME=/home/builder BRISKMIC_VERSION=$BRISKMIC_VERSION BRISKMIC_PKGREL=$BRISKMIC_PKGREL BRISKMIC_STAGE_DIR=/stage PKGDEST=/home/builder/out PKGEXT=.pkg.tar.zst makepkg --nodeps --noconfirm --force --cleanbuild" >&2
cp "/home/builder/out/'"$target"'" "/out/'"$target"'"
chmod 0644 "/out/'"$target"'"
' >&2
[[ -s "$out/$target" ]] || { echo "Arch-пакет не создан в контейнере: $out/$target" >&2; exit 1; }
echo "$out/$target"

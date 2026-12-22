#!/usr/bin/env bash
# Build reproducible Linux packages into a separate output directory.
# Usage: packaging/linux/build-packages.sh
# Env:
#   BRISKMIC_BINARY   готовый x86-64 бинарник (иначе собирается из Cargo.lock)
#   PKG_RELEASE       положительная ревизия пакета (по умолчанию 1)
#   OUT_DIR           каталог результата (по умолчанию packaging/linux/out/<version>-<release>)
#   SKIP_ARCH / SKIP_DEB / SKIP_RPM / SKIP_APPIMAGE = 1 — пропустить формат
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$root"
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Не удалось прочитать версию из Cargo.toml" >&2; exit 1; }
release="${PKG_RELEASE:-1}"
[[ "$release" =~ ^[1-9][0-9]*$ ]] || { echo "PKG_RELEASE должен быть положительным целым" >&2; exit 1; }
if [[ "${GITHUB_REF_TYPE:-}" == "tag" || "${GITHUB_REF:-}" == refs/tags/* ]]; then
  case "${GITHUB_REF_NAME:-}" in
    "v$version"|"$version") ;;
    *) echo "Тег ${GITHUB_REF_NAME:-} не совпадает с версией Cargo.toml $version" >&2; exit 1 ;;
  esac
fi

out="${OUT_DIR:-$root/packaging/linux/out/$version-$release}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
work="$(mktemp -d /tmp/briskmic-build.XXXXXX)"
trap 'rm -rf "$work"' EXIT

if [[ -n "${BRISKMIC_BINARY:-}" ]]; then
  binary="$BRISKMIC_BINARY"
elif [[ "${BRISKMIC_NATIVE_BUILD:-0}" == "1" ]]; then
  source scripts/dev-env.sh
  cargo build --locked --release -p bm-desktop --bin briskmic >&2
  binary="${CARGO_TARGET_DIR:-$root/target}/release/briskmic"
else
  binary="$(bash "$root/packaging/linux/build-compatible-binary.sh")"
fi
[[ -x "$binary" ]] || { echo "Бинарник не найден или не исполняемый: $binary" >&2; exit 1; }
if ! file "$binary" | grep -q 'ELF 64-bit LSB.*x86-64'; then
  echo "Ожидался ELF x86-64: $binary" >&2
  exit 1
fi
max_glibc="$(objdump -T "$binary" | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1 || true)"
echo "[packages] версия=$version ревизия=$release бинарник=$binary макс.$max_glibc" >&2

stage="$work/stage"
mkdir -p "$stage"
PREFIX="$stage/usr" BRISKMIC_BINARY="$binary" bash "$root/packaging/linux/install.sh" >&2
install -Dm644 "$root/docs/USER-GUIDE.md" "$stage/usr/share/doc/briskmic/USER-GUIDE.md"
install -Dm644 "$root/docs/USER-GUIDE-EN.md" "$stage/usr/share/doc/briskmic/USER-GUIDE-EN.md"
install -Dm644 "$root/LICENSE" "$stage/usr/share/doc/briskmic/LICENSE"
if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "$stage/usr/share/applications/briskmic.desktop"
fi

# В пакет не должны попадать внутренние отчёты, ключи, временные файлы и деревья сборки.
if find "$stage" -type f | grep -Eq '(P[0-9]-(ACCEPTANCE|DECISIONS|IMPLEMENTATION)|work-docs|/\.tools/|SHA256SUMS|\.env$|\.log$|\.rs$|\.toml$)'; then
  echo "В подготовительное дерево попали служебные файлы:" >&2
  find "$stage" -type f | grep -E '(P[0-9]-(ACCEPTANCE|DECISIONS|IMPLEMENTATION)|work-docs|/\.tools/|SHA256SUMS|\.env$|\.log$|\.rs$|\.toml$)' >&2
  exit 1
fi
if ! grep -q '^Exec=briskmic$' "$stage/usr/share/applications/briskmic.desktop" || ! grep -q '^Icon=briskmic$' "$stage/usr/share/applications/briskmic.desktop"; then
  echo "desktop-файл не согласован с идентификатором briskmic" >&2
  exit 1
fi
for path in "$stage/usr/bin/briskmic" "$stage/usr/share/icons/hicolor/512x512/apps/briskmic.png" "$stage/usr/share/icons/hicolor/scalable/apps/briskmic.svg" "$stage/usr/share/doc/briskmic/USER-GUIDE.md" "$stage/usr/share/doc/briskmic/LICENSE"; do
  [[ -f "$path" ]] || { echo "Нет обязательного файла $path" >&2; exit 1; }
done

arch_out="$out/briskmic-${version}-${release}-x86_64.pkg.tar.zst"
deb_out="$out/briskmic_${version}-${release}_amd64.deb"
rpm_out="$out/briskmic-${version}-${release}.x86_64.rpm"
appimage_out="$out/briskmic-${version}-x86_64.AppImage"
rm -f "$arch_out" "$deb_out" "$rpm_out" "$appimage_out" "$out/SHA256SUMS"

if [[ "${SKIP_ARCH:-0}" != "1" ]]; then
  if command -v makepkg >/dev/null 2>&1; then
    archdir="$work/archbuild"
    mkdir -p "$archdir"
    cp "$root/packaging/linux/arch/PKGBUILD" "$archdir/PKGBUILD"
    (
      cd "$archdir"
      BRISKMIC_VERSION="$version" BRISKMIC_PKGREL="$release" BRISKMIC_STAGE_DIR="$stage" \
        PKGDEST="$out" PKGEXT='.pkg.tar.zst' makepkg --nodeps --noconfirm --force --cleanbuild >&2
    )
  else
    bash "$root/packaging/linux/arch/build-arch-container.sh" \
      "$root/packaging/linux/arch/PKGBUILD" "$stage" "$out" "$version" "$release" >&2
  fi
  [[ -f "$arch_out" ]] || { echo "Arch-пакет не создан: $arch_out" >&2; exit 1; }
  echo "[packages] Arch: $arch_out" >&2
fi
if [[ "${SKIP_DEB:-0}" != "1" ]]; then
  bash "$root/packaging/linux/deb/build-deb.sh" "$stage" "$out" "$version" "$release" >&2
  [[ -f "$deb_out" ]] || { echo "DEB-пакет не создан: $deb_out" >&2; exit 1; }
  echo "[packages] DEB: $deb_out" >&2
fi
if [[ "${SKIP_RPM:-0}" != "1" ]]; then
  bash "$root/packaging/linux/rpm/build-rpm.sh" "$stage" "$out" "$version" "$release" >&2
  [[ -f "$rpm_out" ]] || { echo "RPM-пакет не создан: $rpm_out" >&2; exit 1; }
  echo "[packages] RPM: $rpm_out" >&2
fi
if [[ "${SKIP_APPIMAGE:-0}" != "1" ]]; then
  bash "$root/packaging/linux/appimage/build-appimage.sh" "$stage" "$out" "$version" >&2
  [[ -f "$appimage_out" ]] || { echo "AppImage не создан: $appimage_out" >&2; exit 1; }
  echo "[packages] AppImage: $appimage_out" >&2
fi

(
  cd "$out"
  files=()
  for file in "$arch_out" "$deb_out" "$rpm_out" "$appimage_out"; do
    if [[ -f "$file" ]]; then files+=("$(basename "$file")"); fi
  done
  if [[ ${#files[@]} -gt 0 ]]; then
    sha256sum "${files[@]}" > SHA256SUMS
  fi
)
echo "$out"

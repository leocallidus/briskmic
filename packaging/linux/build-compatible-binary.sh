#!/usr/bin/env bash
# Build the Linux x86-64 release binary against glibc 2.31 with pinned zig/cargo-zigbuild.
# stdout: путь к готовому бинарнику; журнал сборки идёт в stderr.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
tools="${BRISKMIC_PACKAGING_TOOLS:-$root/packaging/linux/.tools}"
zig_version="0.14.1"
zig_url="https://ziglang.org/download/${zig_version}/zig-x86_64-linux-${zig_version}.tar.xz"
zig_sha="24aeeec8af16c381934a6cd7d95c807a8cb2cf7df9fa40d359aa884195c4716c"
cz_version="0.25.1"
cz_url="https://github.com/rust-cross/cargo-zigbuild/releases/download/v${cz_version}/cargo-zigbuild-x86_64-unknown-linux-gnu.tar.xz"
cz_sha="58b40e7992d49d967f0f024577d608524ef10dc125ea6edc5aa9ab5828c80ecd"
target_triple="${TARGET_TRIPLE:-x86_64-unknown-linux-gnu.2.31}"
target_cpu="${TARGET_CPU:-x86-64}"

mkdir -p "$tools"
verify_sha() {
  local file="$1" expected="$2"
  local actual
  actual="$(sha256sum "$file" | awk '{print $1}')"
  if [[ "$actual" != "$expected" ]]; then
    echo "Неверная SHA-256 для $file: $actual (ожидалось $expected)" >&2
    exit 1
  fi
}

zig_dir="$tools/zig-$zig_version"
if [[ ! -x "$zig_dir/zig" ]]; then
  echo "[compat] загрузка zig $zig_version" >&2
  curl --fail --show-error --silent --location --retry 3 -o "$tools/zig.tar.xz" "$zig_url"
  verify_sha "$tools/zig.tar.xz" "$zig_sha"
  rm -rf "$tools/zig-extract" && mkdir -p "$tools/zig-extract"
  tar -xJf "$tools/zig.tar.xz" -C "$tools/zig-extract"
  rm -rf "$zig_dir" && mv "$tools/zig-extract/zig-x86_64-linux-$zig_version" "$zig_dir"
fi

cz_bin="$tools/cargo-zigbuild-$cz_version/cargo-zigbuild"
if [[ ! -x "$cz_bin" ]]; then
  echo "[compat] загрузка cargo-zigbuild $cz_version" >&2
  curl --fail --show-error --silent --location --retry 3 -o "$tools/cargo-zigbuild.tar.xz" "$cz_url"
  verify_sha "$tools/cargo-zigbuild.tar.xz" "$cz_sha"
  rm -rf "$tools/cz-extract" && mkdir -p "$tools/cz-extract"
  tar -xJf "$tools/cargo-zigbuild.tar.xz" -C "$tools/cz-extract"
  mkdir -p "$tools/cargo-zigbuild-$cz_version"
  found="$(find "$tools/cz-extract" -type f -name cargo-zigbuild | head -1)"
  [[ -n "$found" ]] || { echo "cargo-zigbuild не найден в архиве" >&2; exit 1; }
  install -m 0755 "$found" "$cz_bin"
  rm -rf "$tools/cz-extract"
fi
"$cz_bin" --version >&2
"$zig_dir/zig" version >&2

source "$root/scripts/dev-env.sh"
export PATH="$zig_dir:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$tools/zig-target}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-$(nproc)}"
echo "[compat] сборка briskmic для $target_triple (glibc 2.31), Cargo.lock зафиксирован" >&2
"$cz_bin" zigbuild --locked --release -p bm-desktop --bin briskmic \
  --target "$target_triple" >&2
binary="$(find "$CARGO_TARGET_DIR" -path '*/release/briskmic' -type f | head -1)"
[[ -x "$binary" ]] || { echo "Бинарник не найден в $CARGO_TARGET_DIR" >&2; exit 1; }
max_glibc="$(objdump -T "$binary" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -Vu | tail -1 || true)"
target_glibc="$(printf '%s\n' "$target_triple" | sed -n 's/.*gnu\.\([0-9][0-9.]*\)$/\1/p')"
if [[ -n "$max_glibc" && "$target_glibc" =~ ^[0-9]+\.[0-9]+$ ]]; then
  if [[ "$(printf '%s\n%s\n' "$max_glibc" "$target_glibc" | sort -V | tail -1)" != "$target_glibc" ]]; then
    echo "[compat] бинарник требует GLIBC_$max_glibc, что новее цели $target_glibc" >&2
    exit 1
  fi
  echo "[compat] максимальная требуемая версия glibc: $max_glibc (цель <= $target_glibc)" >&2
fi
echo "$binary"

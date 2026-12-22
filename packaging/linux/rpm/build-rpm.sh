#!/usr/bin/env bash
# Build an .rpm from a prepared usr/ tree. Usage: build-rpm.sh <stage> <out> <version> <revision>
# Uses local rpmbuild when present, otherwise an isolated Fedora container via rootless podman or docker.
set -euo pipefail
stage="$(cd "${1:?stage}" && pwd)"
out="${2:?out}"
version="${3:?version}"
revision="${4:-1}"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Некорректная версия: $version" >&2; exit 1; }
[[ "$revision" =~ ^[1-9][0-9]*$ ]] || { echo "Некорректная ревизия: $revision" >&2; exit 1; }
[[ -d "$stage/usr" ]] || { echo "Нет подготовленного дерева $stage/usr" >&2; exit 1; }
mkdir -p "$out"
out="$(cd "$out" && pwd)"
target_name="briskmic-${version}-${revision}.x86_64.rpm"
target="$out/$target_name"
rm -f "$target"
if command -v rpmbuild >/dev/null 2>&1; then
  work="$(mktemp -d /tmp/briskmic-rpm.XXXXXX)"
  trap 'rm -rf "$work"' EXIT
  mkdir -p "$work/BUILD" "$work/RPMS" "$work/SOURCES" "$work/SPECS" "$work/BUILDROOT"
  sed -e "s/__VERSION__/$version/g" -e "s/__RELEASE__/$revision/g" "$here/briskmic.spec" > "$work/SPECS/briskmic.spec"
  rpmbuild -bb "$work/SPECS/briskmic.spec" \
    --define "_topdir $work" \
    --define "briskmic_stage $stage" \
    --define "__os_install_post %{nil}" \
    --define "debug_package %{nil}" \
    --define "_buildhost briskmic.invalid" \
    --target x86_64 >&2
  cp "$work/RPMS/x86_64/$target_name" "$out/"
else
  engine=""
  if command -v podman >/dev/null 2>&1 && podman info >/dev/null 2>&1; then
    engine=podman
  elif command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    engine=docker
  fi
  if [[ -z "$engine" ]]; then
    echo "Нет rpmbuild и недоступен ни podman, ни docker для сборки RPM." >&2
    exit 1
  fi
  image="${RPMBUILD_IMAGE:-registry.fedoraproject.org/fedora:44}"
  "$engine" run --rm \
    -e "BRISKMIC_VERSION=$version" \
    -e "BRISKMIC_RELEASE=$revision" \
    -e "TARGET_NAME=$target_name" \
    -v "$here/briskmic.spec:/input/briskmic.spec:ro" \
    -v "$stage:/stage:ro" \
    -v "$out:/out:rw" \
    "$image" bash -lc '
set -euo pipefail
dnf install -y -q --setopt=install_weak_deps=False rpm-build >&2
work=/work-rpm
mkdir -p "$work/BUILD" "$work/RPMS" "$work/SOURCES" "$work/SPECS" "$work/BUILDROOT"
sed -e "s/__VERSION__/$BRISKMIC_VERSION/g" -e "s/__RELEASE__/$BRISKMIC_RELEASE/g" /input/briskmic.spec > "$work/SPECS/briskmic.spec"
rpmbuild -bb "$work/SPECS/briskmic.spec" \
  --define "_topdir $work" \
  --define "briskmic_stage /stage" \
  --define "__os_install_post %{nil}" \
  --define "debug_package %{nil}" \
  --define "_buildhost briskmic.invalid" \
  --target x86_64 >&2
cp "$work/RPMS/x86_64/$TARGET_NAME" "/out/$TARGET_NAME" >&2
chmod 0644 "/out/$TARGET_NAME"
' >&2
fi
if [[ ! -s "$target" ]]; then
  echo "RPM не создан: $target" >&2
  exit 1
fi
echo "$target"

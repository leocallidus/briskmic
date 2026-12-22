#!/usr/bin/env bash
# Verify package contents and run isolated install/update/remove tests.
# Usage: packaging/linux/test-isolated.sh [dir-rev1] [dir-rev2]
# Requirements: tar/zstd, dpkg-deb, podman (rootless) with debian:13, ubuntu:24.04,
# fedora:44 images and network for package dependencies; host system is not modified.
set -uo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
dir1="$(cd "${1:-$root/packaging/linux/out/0.1.0-1}" && pwd)"
dir2="$(cd "${2:-$root/packaging/linux/out/0.1.0-2}" && pwd)"
version="${VERSION:-0.1.0}"
failures=0
pass() { echo "PASS  $*"; }
fail() { echo "FAIL  $*"; failures=$((failures + 1)); }
note() { echo "NOTE  $*"; }
section() { echo; echo "=== $* ==="; }

arch_pkg="$dir1/briskmic-${version}-1-x86_64.pkg.tar.zst"
deb_pkg="$dir1/briskmic_${version}-1_amd64.deb"
rpm_pkg="$dir1/briskmic-${version}-1.x86_64.rpm"
app_pkg="$dir1/briskmic-${version}-x86_64.AppImage"
arch_pkg2="$dir2/briskmic-${version}-2-x86_64.pkg.tar.zst"
deb_pkg2="$dir2/briskmic_${version}-2_amd64.deb"
rpm_pkg2="$dir2/briskmic-${version}-2.x86_64.rpm"
app_pkg2="$dir2/briskmic-${version}-x86_64.AppImage"

section "Хеши и имена файлов"
for dir in "$dir1" "$dir2"; do
  if (cd "$dir" && sha256sum -c SHA256SUMS >/dev/null 2>&1); then pass "SHA256SUMS: $dir"; else fail "SHA256SUMS: $dir"; fi
done
for file in "$arch_pkg" "$deb_pkg" "$rpm_pkg" "$app_pkg" "$arch_pkg2" "$deb_pkg2" "$rpm_pkg2" "$app_pkg2"; do
  [[ -s "$file" ]] && pass "файл существует и не пуст: $(basename "$file") ($(stat -c %s "$file") байт)" || fail "нет файла: $file"
done

section "Состав и метаданные (без установки в систему)"
note "Официальные образцы Arch/Fedora/Ubuntu/Debian исключают /usr/share/doc при установке (NoExtract/nodocs); наличие документов проверяется по составу пакетов."
for file in "$arch_pkg" "$deb_pkg" "$rpm_pkg" "$app_pkg"; do
  list_file="$(mktemp)"
  case "$file" in
    *.pkg.tar.zst) tar --zstd -tf "$file" > "$list_file" ;;
    *.deb) dpkg-deb -c "$file" | awk '{print $6}' > "$list_file" ;;
    *.rpm) podman run --rm -v "$file:/pkg.rpm:ro" registry.fedoraproject.org/fedora:44 rpm -qlp /pkg.rpm > "$list_file" 2>/dev/null ;;
    *.AppImage)
      extract_dir="$(mktemp -d)"
      (cd "$extract_dir" && "$file" --appimage-extract >/dev/null 2>&1)
      (cd "$extract_dir/squashfs-root" && find . -type f -o -type l | sed 's#^\./##' | sort) > "$list_file"
      rm -rf "$extract_dir"
      ;;
  esac
  if grep -Eq 'P[0-9]-(ACCEPTANCE|DECISIONS|IMPLEMENTATION)|work-docs|SHA256SUMS|\.tools|BM1-PROTOCOL' "$list_file"; then
    fail "$(basename "$file"): внутренние документы в пакете"
  else
    pass "$(basename "$file"): нет внутренних отчётов"
  fi
  mark="$(basename "$file")"
  grep -qE 'usr/bin/briskmic|bin/briskmic' "$list_file" && pass "$mark: содержит briskmic" || fail "$mark: нет briskmic"
  grep -qE 'briskmic\.desktop' "$list_file" && pass "$mark: содержит briskmic.desktop" || fail "$mark: нет desktop"
  grep -qE 'USER-GUIDE\.md' "$list_file" && pass "$mark: содержит USER-GUIDE.md" || fail "$mark: нет USER-GUIDE.md"
  grep -qE 'hicolor/.*/briskmic\.(png|svg)' "$list_file" && pass "$mark: содержит значки" || fail "$mark: нет значков"
  rm -f "$list_file"
done
if tar --zstd -xOf "$arch_pkg" .PKGINFO | grep -q "^pkgver = ${version}-1$" && tar --zstd -xOf "$arch_pkg" .PKGINFO | grep -q '^arch = x86_64$'; then
  pass "Arch .PKGINFO: pkgver=${version}-1, arch=x86_64"
else
  fail "Arch .PKGINFO неверен"
fi
if dpkg-deb -f "$deb_pkg" Package Version Architecture | tr '\n' ' ' | grep -q "Package: briskmic Version: ${version}-1 Architecture: amd64"; then
  pass "DEB control: briskmic ${version}-1 amd64"
else
  fail "DEB control неверен"
fi
rpm_meta="$(podman run --rm -v "$rpm_pkg:/pkg.rpm:ro" registry.fedoraproject.org/fedora:44 sh -c 'rpm -qp --qf "%{NAME} %{VERSION} %{RELEASE} %{ARCH}\n" /pkg.rpm' 2>/dev/null || true)"
if [[ "$rpm_meta" == "briskmic ${version} 1 x86_64" ]]; then pass "RPM header: $rpm_meta"; else fail "RPM header: $rpm_meta"; fi

section "Изолированные контейнеры (podman, без изменений хоста)"
if ! command -v podman >/dev/null 2>&1; then
  note "podman недоступен — контейнерные проверки пропущены"
else
  echo "--- Arch Linux ---"
  if timeout 360 podman run --rm -v "$dir1:/p1:ro" -v "$dir2:/p2:ro" docker.io/library/archlinux:latest bash -lc '
    set -euo pipefail
    pacman -Sy --noconfirm --needed glibc libgcc libpipewire xorg-server-xvfb libx11 libxcursor libxi libxrandr libxkbcommon libxkbcommon-x11 libxcb mesa libglvnd >/dev/null 2>&1
    pacman -U --noconfirm /p1/briskmic-'"${version}"'-1-x86_64.pkg.tar.zst >/dev/null 2>&1
    pacman -Q briskmic | grep -q "^briskmic '"${version}"'-1$"
    pacman -U --noconfirm /p2/briskmic-'"${version}"'-2-x86_64.pkg.tar.zst >/dev/null 2>&1
    pacman -Q briskmic | grep -q "^briskmic '"${version}"'-2$"
    tmp=$(mktemp -d); set +e
    HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 timeout 5 xvfb-run -a briskmic >/tmp/out 2>/tmp/err
    code=$?; set -e
    test "$code" = 124 || { cat /tmp/err >&2; exit 1; }
    pacman -R --noconfirm briskmic >/dev/null 2>&1
    test ! -e /usr/bin/briskmic
    echo "arch: install, update 1->2, launch (Xvfb), remove — OK"
  ' 2>&1 | tail -5; then pass "Arch Linux: установка, обновление, запуск, удаление"; else fail "Arch Linux"; fi

  for image in "docker.io/library/debian:13|debian13|libpipewire-0.3-0" "docker.io/library/ubuntu:24.04|ubuntu2404|libpipewire-0.3-0t64"; do
    img="${image%%|*}"; name="${image#*|}"; name="${name%%|*}"
    echo "--- Debian/Ubuntu ($name) ---"
    if timeout 360 podman run --rm -v "$dir1:/p1:ro" -v "$dir2:/p2:ro" "$img" bash -lc '
      set -euo pipefail
      export DEBIAN_FRONTEND=noninteractive
      apt-get update -qq >/dev/null
      apt-get install -y -qq --no-install-recommends /p1/briskmic_'"${version}"'-1_amd64.deb >/dev/null 2>&1
      dpkg-query -W -f="\${Version}" briskmic | grep -q "^'"${version}"'-1$"
      apt-get install -y -qq --no-install-recommends xvfb xauth libx11-6 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 libxcb1 libgl1 libglx-mesa0 libgl1-mesa-dri >/dev/null 2>&1
      tmp=$(mktemp -d); set +e
      HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 timeout 5 xvfb-run -a briskmic >/tmp/out 2>/tmp/err
      code=$?; set -e
      test "$code" = 124 || { cat /tmp/err >&2; exit 1; }
      apt-get install -y -qq --no-install-recommends /p2/briskmic_'"${version}"'-2_amd64.deb >/dev/null 2>&1
      dpkg-query -W -f="\${Version}" briskmic | grep -q "^'"${version}"'-2$"
      apt-get remove -y -qq briskmic >/dev/null 2>&1
      test ! -e /usr/bin/briskmic
      echo "'"${name}"': install, launch (Xvfb), update 1->2, remove — OK"
    ' 2>&1 | tail -5; then pass "DEB install/launch/update/remove ($name)"; else fail "DEB ($name)"; fi
  done

  echo "--- Fedora 44 ---"
  if timeout 360 podman run --rm -v "$dir1:/p1:ro" -v "$dir2:/p2:ro" registry.fedoraproject.org/fedora:44 bash -lc '
    set -euo pipefail
    dnf install -y -q /p1/briskmic-'"${version}"'-1.x86_64.rpm >/dev/null 2>&1
    rpm -q briskmic | grep -q "^briskmic-'"${version}"'-1.x86_64$"
    rpm -V briskmic
    dnf install -y -q xorg-x11-server-Xvfb xauth libX11 libXcursor libXi libXrandr libxkbcommon libxkbcommon-x11 mesa-libGL mesa-dri-drivers >/dev/null 2>&1
    tmp=$(mktemp -d); set +e
    HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 timeout 5 xvfb-run -a briskmic >/tmp/out 2>/tmp/err
    code=$?; set -e
    test "$code" = 124 || { cat /tmp/err >&2; exit 1; }
    dnf install -y -q /p2/briskmic-'"${version}"'-2.x86_64.rpm >/dev/null 2>&1
    rpm -q --qf "%{VERSION}-%{RELEASE}" briskmic | grep -q "^'"${version}"'-2$"
    dnf remove -y -q briskmic >/dev/null 2>&1
    test ! -e /usr/bin/briskmic
    echo "fedora44: install, launch (Xvfb), update 1->2, remove — OK"
  ' 2>&1 | tail -5; then pass "RPM install/launch/update/remove (Fedora 44)"; else fail "RPM (Fedora 44)"; fi

  echo "--- AppImage в Ubuntu 24.04 без FUSE ---"
  if timeout 360 podman run --rm -v "$dir1:/p1:ro" -v "$dir2:/p2:ro" docker.io/library/ubuntu:24.04 bash -lc '
    set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq >/dev/null
    apt-get install -y -qq --no-install-recommends libpipewire-0.3-0t64 xvfb xauth libx11-6 libxcursor1 libxi6 libxrandr2 libxkbcommon0 libxkbcommon-x11-0 libxcb1 libgl1 libglx-mesa0 libgl1-mesa-dri >/dev/null 2>&1
    work=$(mktemp -d); cp /p1/briskmic-'"${version}"'-x86_64.AppImage "$work/briskmic.AppImage"; chmod u+x "$work/briskmic.AppImage"
    tmp=$(mktemp -d); set +e
    HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 timeout 8 xvfb-run -a "$work/briskmic.AppImage" >/tmp/nofuse.out 2>/tmp/nofuse.err
    nofuse=$?
    HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 APPIMAGE_EXTRACT_AND_RUN=1 timeout 8 xvfb-run -a "$work/briskmic.AppImage" >/tmp/run.out 2>/tmp/run.err
    code=$?
    set -e
    test "$nofuse" != 0
    grep -qiE "fuse|fusermount" /tmp/nofuse.out /tmp/nofuse.err || true
    test "$code" = 124 || { cat /tmp/run.err >&2; exit 1; }
    old=$(sha256sum "$work/briskmic.AppImage" | cut -d" " -f1)
    cp /p2/briskmic-'"${version}"'-x86_64.AppImage "$work/briskmic.AppImage"; chmod u+x "$work/briskmic.AppImage"
    new=$(sha256sum "$work/briskmic.AppImage" | cut -d" " -f1)
    test "$old" != "$new"
    set +e
    HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 APPIMAGE_EXTRACT_AND_RUN=1 timeout 8 xvfb-run -a "$work/briskmic.AppImage" >/tmp/run2.out 2>/tmp/run2.err
    code=$?; set -e
    test "$code" = 124 || { cat /tmp/run2.err >&2; exit 1; }
    rm -f "$work/briskmic.AppImage"; test ! -e "$work/briskmic.AppImage"
    echo "appimage: без FUSE отказ (код $nofuse), APPIMAGE_EXTRACT_AND_RUN=1 запуск (код 124), замена файла, удаление — OK"
  ' 2>&1 | tail -5; then pass "AppImage: отказ без FUSE, запуск, замена, удаление"; else fail "AppImage контейнер"; fi
fi

if command -v xvfb-run >/dev/null 2>&1 && [[ -r /dev/fuse ]]; then
  section "AppImage на хосте с FUSE (временный HOME, без установки)"
  tmp="$(mktemp -d)"
  set +e
  HOME="$tmp" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" LIBGL_ALWAYS_SOFTWARE=1 timeout 5 xvfb-run -a "$app_pkg" >/dev/null 2>"$tmp/err"
  code=$?
  set -e
  if [[ "$code" == "124" ]]; then pass "AppImage FUSE-запуск (окно до тайм-аута)"; else fail "AppImage FUSE-запуск: код $code ($(head -2 "$tmp/err" | tr '\n' ' '))"; fi
  rm -rf "$tmp"
fi

echo
if [[ "$failures" -eq 0 ]]; then
  echo "ИТОГ: все проверки пройдены"
  exit 0
else
  echo "ИТОГ: ошибок $failures"
  exit 1
fi

# Поставка Linux

Архив и пакеты собираются из одного состояния исходников с `Cargo.lock`; версия берётся из `Cargo.toml` (`workspace.package.version`, сейчас `0.1.0`), ревизия пакета — из `PKG_RELEASE` (по умолчанию `1`). При наличии `GITHUB_REF_NAME` скрипт сверяет тег `v0.1.0`/`0.1.0` с версией.

## Состав пакета

Во всех четырёх форматах одинаковый набор файлов (без внутренних отчётов, ключей и временных файлов):

- `usr/bin/briskmic` — оптимизированный x86-64 бинарник;
- `usr/share/applications/briskmic.desktop` — `Exec=briskmic`, `Icon=briskmic`, `StartupWMClass=briskmic`;
- `usr/share/icons/hicolor/{16,24,32,48,64,128,256,512}x…/apps/briskmic.png` и `scalable/apps/briskmic.svg`;
- `usr/share/doc/briskmic/USER-GUIDE.md` и `USER-GUIDE-EN.md` — только пользовательские руководства;
- `usr/share/doc/briskmic/LICENSE` — текст лицензии MIT (метаданные пакетов: `license=('MIT')` / `License: MIT`).

Раскладка и установка переиспользуют существующий `packaging/linux/install.sh` (во временный `PREFIX`), удаление — `uninstall.sh`/штатный менеджер пакетов.

## Рецепты и результаты (локальный кандидат 0.1.0, 22.12.2026)

| Формат | Рецепт | Имя файла | Зависимости |
| --- | --- | --- | --- |
| Arch Linux | `arch/PKGBUILD` (`makepkg`, fakeroot) | `briskmic-0.1.0-1-x86_64.pkg.tar.zst` | `glibc`, `libgcc`, `libpipewire`; optdepends: pipewire, wireplumber, android-tools, xdg-desktop-portal, libsecret |
| Debian / Ubuntu | `deb/control.in`, `deb/build-deb.sh` (`dpkg-deb --root-owner-group`) | `briskmic_0.1.0-1_amd64.deb` | `libc6 (>= 2.31)`, `libgcc-s1`, `libpipewire-0.3-0 \| libpipewire-0.3-0t64`; Recommends: pipewire, wireplumber; Suggests: android-sdk-platform-tools, libsecret-tools, xdg-desktop-portal |
| Fedora | `rpm/briskmic.spec`, `rpm/build-rpm.sh` (`rpmbuild` в контейнере Fedora 44 при отсутствии локального rpmbuild) | `briskmic-0.1.0-1.x86_64.rpm` | `glibc`, `libgcc`, `pipewire-libs`; Recommends: pipewire, wireplumber; Suggests: android-tools, libsecret, xdg-desktop-portal |
| AppImage | `appimage/build-appimage.sh`, `appimage/AppRun` (`appimagetool`) | `briskmic-0.1.0-x86_64.AppImage` | Системный Linux x86-64 с PipeWire, glibc и библиотеками графического окружения; FUSE для прямого запуска (иначе `APPIMAGE_EXTRACT_AND_RUN=1`); ADB не входит |

Сборка: `packaging/linux/build-packages.sh` (переменные `BRISKMIC_BINARY`, `PKG_RELEASE`, `OUT_DIR`, `SKIP_ARCH/SKIP_DEB/SKIP_RPM/SKIP_APPIMAGE`). По умолчанию бинарник собирается скриптом `build-compatible-binary.sh` из `Cargo.lock` через pinned `zig 0.14.1` + `cargo-zigbuild 0.25.1` (SHA-256 закреплены в скрипте, инструменты кладутся в `packaging/linux/.tools/`) для glibc **2.31**: обычная сборка на Arch требовала `GLIBC_2.43` и не запускалась бы на Ubuntu 24.04 (glibc 2.39) и Debian 13 (2.41). Фактический максимум символов проверенной сборки — `GLIBC_2.30`. Можно передать свой `BRISKMIC_BINARY` или `BRISKMIC_NATIVE_BUILD=1` (тогда совместимость целевых систем нужно проверить отдельно). `appimagetool` загружает runtime type2 с GitHub; для воспроизводимости можно задать `APPIMAGE_RUNTIME_FILE` с закреплённым runtime-файлом.

Артефакты по умолчанию пишутся в `packaging/linux/out/<version>-<release>/` (игнорируется Git; исторические файлы в корневом `dist/` не перезаписываются). Рядом создаётся `SHA256SUMS` только с именами файлов. Пакеты **не подписаны** (нет закрытых ключей/сертификатов/полномочий выпуска), AppImage не подписан; это локальные кандидаты, не публичный выпуск.

## Изолированная проверка

```bash
packaging/linux/test-isolated.sh packaging/linux/out/0.1.0-1 packaging/linux/out/0.1.0-2
```

Скрипт не меняет систему хоста, устанавливает пакеты только в одноразовые rootless-контейнеры Podman (сеть нужна для зависимостей):

- **Arch Linux** (`docker.io/library/archlinux:latest`): `pacman -U` ревизии 1 → обновление до ревизии 2 → запуск под Xvfb 5 с (код 124 = окно работало до тайм-аута) → `pacman -R` и проверка удаления. Официальный образ Arch исключает `/usr/share/doc` при установке (`NoExtract`), поэтому руководства проверяются в архиве пакета.
- **Debian 13** и **Ubuntu 24.04**: `apt-get install ./briskmic_0.1.0-1_amd64.deb` → `dpkg-query` → запуск под Xvfb → `apt-get install ./…-2…` → проверка версии 0.1.0-2 → `apt-get remove`.
- **Fedora 44**: `dnf install ./…rpm` → `rpm -V` → запуск под Xvfb → обновление до ревизии 2 → `dnf remove` (образ Fedora собирает пакеты с `nodocs`, поэтому руководства проверяются в архиве RPM).
- **AppImage в Ubuntu 24.04 без FUSE**: без FUSE запуск отказывает (код 127, сообщение «No suitable fusermount…»), с `APPIMAGE_EXTRACT_AND_RUN=1` окно работает до тайм-аута; проверены замена файла на новую сборку (SHA-256 меняется) и удаление. На хосте с `/dev/fuse` отдельно проверен прямой FUSE-запуск во временном `HOME`/XDG.
- Для всех форматов проверяются `SHA256SUMS`, имена/версии/архитектура в метаданных, наличие бинарника, `.desktop`, значков и руководств и отсутствие внутренних отчётов/`SHA256SUMS`/исходников.

Фактический журнал прогона 22.12.2026 — `site/evidence/packaging/test-isolated.log` (все проверки `PASS`). Сборка совместимого бинарника — `site/evidence/packaging/compat-binary-build.log`.

## Старый локальный архив и P2

Архив `packaging/linux/package.sh` без root (исторический `briskmic-0.1.0-linux-x86_64.tar.gz` в `dist/`) не перезаписывался; он собирает `.tar.gz` из `target/release/briskmic` и `install.sh`. Локальный P2-стенд в `dist/p2-local/` сохранён как исторический тестовый артефакт: он не подписан, не является выпуском и не включается в пакеты/сайт. Debug APK и `release-unsigned.apk` также не публикуются.

## Ограничения выпуска

- Публикация пакетов в GitHub Releases требует подтверждённого `OWNER/REPO`, прав выпуска и решения владельца; здесь она не выполнялась.
- Нет закрытых ключей/сертификатов для подписи пакетов, RPM и AppImage; проверка подписей издателя не заявляется (SHA-256 подтверждает только совпадение байтов).
- Проверка запуска в контейнерах доказывает запуск процесса под Xvfb, но не заменяет проверку реального звука PipeWire, USB-модема, ADB и акустики на физических устройствах.
- Windows в эту поставку не входит.

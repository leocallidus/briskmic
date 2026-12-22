# briskmic

**Turn an Android phone into a microphone or wireless speakers for a Linux computer.**

[![Website](https://img.shields.io/badge/website-leocallidus.github.io%2Fbriskmic-3BFB9A?style=flat-square&logo=githubpages&logoColor=0B1220)](https://leocallidus.github.io/briskmic/)
[![User guide](https://img.shields.io/badge/docs-read%20the%20guide-74E6C1?style=flat-square&logo=mdbook&logoColor=0B1220)](https://leocallidus.github.io/briskmic/docs/)
[![Latest release](https://img.shields.io/github/v/release/leocallidus/briskmic?style=flat-square&label=release&logo=github)](https://github.com/leocallidus/briskmic/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/leocallidus/briskmic/total?style=flat-square&label=downloads)](https://github.com/leocallidus/briskmic/releases)
[![License](https://img.shields.io/badge/license-not%20specified-lightgrey?style=flat-square)](#license-and-status)

[![Pages deploy](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/pages.yml?branch=main&style=flat-square&label=pages%20deploy)](https://github.com/leocallidus/briskmic/actions/workflows/pages.yml)
[![Release build](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/release.yml?branch=main&style=flat-square&label=release%20build)](https://github.com/leocallidus/briskmic/actions/workflows/release.yml)
[![Site check](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/site-check.yml?branch=main&style=flat-square&label=site%20check)](https://github.com/leocallidus/briskmic/actions/workflows/site-check.yml)
[![Last commit](https://img.shields.io/github/last-commit/leocallidus/briskmic/main?style=flat-square)](https://github.com/leocallidus/briskmic/commits/main)
[![Stars](https://img.shields.io/github/stars/leocallidus/briskmic?style=flat-square&logo=github)](https://github.com/leocallidus/briskmic/stargazers)

[![Rust](https://img.shields.io/badge/Rust-1.100-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Astro](https://img.shields.io/badge/Astro-7.5.3-FF5D01?style=flat-square&logo=astro&logoColor=white)](https://astro.build/)
[![mdBook](https://img.shields.io/badge/mdBook-0.5.4-3BFB9A?style=flat-square&logo=rust&logoColor=0B1220)](https://rust-lang.github.io/mdBook/)
[![Linux](https://img.shields.io/badge/Linux-x86--64%20%7C%20PipeWire-FCC624?style=flat-square&logo=linux&logoColor=black)](#downloads)
[![Arch Linux](https://img.shields.io/badge/Arch-.pkg.tar.zst-1793D1?style=flat-square&logo=archlinux&logoColor=white)](#downloads)
[![Debian / Ubuntu](https://img.shields.io/badge/Debian%20%2F%20Ubuntu-.deb-A80030?style=flat-square&logo=debian&logoColor=white)](#downloads)
[![Fedora](https://img.shields.io/badge/Fedora-.rpm-51A2DA?style=flat-square&logo=fedora&logoColor=white)](#downloads)
[![AppImage](https://img.shields.io/badge/AppImage-portable-3BFB9A?style=flat-square)](#downloads)
[![Android](https://img.shields.io/badge/Android-10%2B%20arm64--v8a-3DDC84?style=flat-square&logo=android&logoColor=white)](#downloads)

![briskmic landing page](site/evidence/screenshots/home-hero-1366-light.png)

**briskmic** connects an Android phone to a Linux computer over the local network or a USB cable and exposes two independent audio endpoints on the computer:

- **`briskmic Microphone`** — mono, 48 kHz input. Audio from the phone microphone is available in OBS, browsers, and calling apps.
- **`briskmic Speakers`** — stereo L/R, 48 kHz output. Only audio routed to this output is played on the phone.

No account, cloud service, telemetry, or mandatory internet connection is needed for audio transfer. System default audio devices are not changed, and the physical speaker mix is never captured.

## Quick links

| What | Where |
| --- | --- |
| Landing page and Linux downloads | https://leocallidus.github.io/briskmic/ |
| User guide (Russian, with search) | https://leocallidus.github.io/briskmic/docs/ |
| Releases and checksums | https://github.com/leocallidus/briskmic/releases |
| Changelog | https://leocallidus.github.io/briskmic/changelog/ |
| Credits and third-party marks | https://leocallidus.github.io/briskmic/credits/ |

## Downloads

All downloads are served **directly from GitHub Releases**; the website fetches release metadata and notes from the same public repository during build time.

| Platform | Package | Direct link |
| --- | --- | --- |
| Arch Linux x86-64 | `.pkg.tar.zst` | [`briskmic-0.1.0-1-x86_64.pkg.tar.zst`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1-x86_64.pkg.tar.zst) |
| Debian / Ubuntu x86-64 | `.deb` (amd64) | [`briskmic_0.1.0-1_amd64.deb`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic_0.1.0-1_amd64.deb) |
| Fedora x86-64 | `.rpm` | [`briskmic-0.1.0-1.x86_64.rpm`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1.x86_64.rpm) |
| Compatible Linux x86-64 | `.AppImage` | [`briskmic-0.1.0-x86_64.AppImage`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-x86_64.AppImage) |
| Android 10+ (`arm64-v8a`) | signed `.apk` | [`briskmic-0.1.0.apk`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0.apk) |
| All assets | `SHA256SUMS` | [`SHA256SUMS`](https://github.com/leocallidus/briskmic/releases/latest/download/SHA256SUMS) |

The website shows per-file version, architecture, size, filename, full SHA-256, copy button, and a link to the matching installation chapter. Before installing, verify the SHA-256 of the file you downloaded:

```bash
sha256sum ./briskmic-0.1.0-1-x86_64.pkg.tar.zst
```

On Linux you need x86-64 with PipeWire (and a session manager such as WirePlumber). On the phone you need Android 10 or newer and `arm64-v8a`. See the [user guide](https://leocallidus.github.io/briskmic/docs/) for Wi-Fi, USB without debugging, USB with ADB, first sound, troubleshooting, and uninstall steps.

## Features

- **Two independent directions** — phone microphone to PC, or PC player to phone; one direction at a time in this build.
- **Three connection methods** — Wi-Fi / LAN (DNS-SD or manual address), USB with ADB, and USB without debugging via Android USB tethering.
- **Local-first and private** — no accounts, no telemetry, no cloud relay; diagnostics are generated and saved locally only on explicit action.
- **Saved pairs** — up to 16 protected profiles with per-pair audio settings, rename, re-pair, and forget.
- **Sound checks** — microphone test (up to 5 s kept only in PC memory, never sent to a call) and left/right speaker tone test.
- **History and A/B comparison** — anonymized numeric session summaries with honest “—” for incomparable data.
- **Static documentation site** — Astro landing page, safe-release Markdown changelog, lazy-loaded local book search, keyboard support, light/dark themes, reduced-motion handling, and no-JS fallback.

## Repository layout

```text
apps/
  android/            Kotlin + Jetpack Compose client, JNI bridge, Gradle build
  desktop/            Rust + egui desktop client (Linux PipeWire / Windows audio)
crates/               Shared Rust workspace: protocol, audio, transport, network,
                      profiles, metrics, history, platform adapters
protocol/             BM1 protocol vectors and documentation
packaging/
  linux/              Arch PKGBUILD, DEB builder, RPM spec/builder, AppImage recipe,
                      compatible binary build and isolated package tests
  windows/            Windows packaging scripts (not part of this release)
site/                 Astro 7 site, mdBook preparation, verification scripts,
                      Playwright tests, synthetic fixtures, evidence
docs/
  USER-GUIDE.md       Russian user guide source
  USER-GUIDE-EN.md    English user guide source
  book/               mdBook book.toml, 25 chapters, custom theme and local search
assets/brand/         Approved “Петля b” mark and generated icon sizes
.github/workflows/    release.yml, pages.yml, site-check.yml
```

### How it fits together

```text
Android app ──QUIC/TLS over Wi-Fi, ADB or USB tethering── Rust desktop app
      │                                                        │
      └──────────── BM1 protocol (SPAKE2 pairing, PCM 48 kHz) ─┘
                                                               │
                                                PipeWire / Windows audio endpoints
                                                               │
                                                 briskmic Microphone / Speakers

GitHub Releases ──gh api── build-time catalog ── Astro + mdBook ── site/dist ── GitHub Pages
        │
        └── binary assets (4 Linux packages + signed APK + SHA256SUMS)
```

## Building from source

### Desktop client (Linux)

Requirements: Rust 1.100.1 (edition 2024), `pkg-config`, PipeWire development headers.

```bash
cargo build --locked --release -p bm-desktop --bin briskmic
./target/release/briskmic
```

### Android client

Requirements: JDK 17+ (21 used in CI), Android SDK 37, build-tools 36.0.0, NDK `30.0.16248370`, Rust target `aarch64-linux-android`.

```bash
rustup target add aarch64-linux-android
cd apps/android
./gradlew :app:assembleRelease
# Output: app/build/outputs/apk/release/app-release-unsigned.apk
```

Signing is performed outside Gradle with `zipalign` and `apksigner`:

```bash
BT="$ANDROID_HOME/build-tools/36.0.0"
"$BT/zipalign" -p -f 4 app-release-unsigned.apk app-aligned.apk
"$BT/apksigner" sign --ks release.keystore --ks-key-alias briskmic \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEY_PASSWORD \
  --out briskmic-0.1.0.apk app-aligned.apk
"$BT/apksigner" verify --verbose --print-certs briskmic-0.1.0.apk
```

The release workflow uses the repository secrets `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, and `ANDROID_KEY_PASSWORD`; no key is stored in the repository.

### Linux packages

```bash
# Build a glibc-2.31-compatible binary and the four packages into packaging/linux/out/<version>-<release>/
packaging/linux/build-packages.sh

# Isolated install/update/launch/remove tests in disposable containers (Podman)
packaging/linux/test-isolated.sh packaging/linux/out/0.1.0-1 packaging/linux/out/0.1.0-2
```

The compatible binary is built with pinned `zig 0.14.1` and `cargo-zigbuild 0.25.1` so the same artifact runs on older glibc-based distributions as well as Arch Linux. Package details and results are in [`packaging/linux/README.md`](packaging/linux/README.md).

### Website and user guide

Requirements: Node.js ≥ 22.23.4 (CI uses 24), npm; mdBook 0.5.4 is installed by the project script with a pinned SHA-256.

```bash
export SITE_ORIGIN="http://127.0.0.1:4173"
export SITE_BASE="/briskmic/"
npm --prefix site ci
npm --prefix site run check
npm --prefix site test
npm --prefix site run build:fixture
npm --prefix site run verify
npm --prefix site run preview      # http://127.0.0.1:4173/briskmic/
```

For a production build from real GitHub Releases:

```bash
export SITE_ORIGIN="https://leocallidus.github.io"
export SITE_BASE="/briskmic/"
export RELEASE_REPO="leocallidus/briskmic"
GH_TOKEN="$(gh auth token)" npm --prefix site run build
npm --prefix site run verify
npm --prefix site run verify:production
```

Production build rules:

- all GitHub Releases pages are read server-side via `gh api --paginate --slurp`;
- stable semver tags only (`v1.2.3` / `1.2.3`); drafts, prereleases, nightly tags, wrong architectures, debug/unsigned assets are rejected;
- file sizes and SHA-256 digests are verified against actual downloaded bytes anonymously;
- one broken or missing file closes only that format; API/network failures stop deployment rather than publishing a false empty page;
- `downloadsPaused: true` produces an offline reference build without release links or install commands;
- fixtures are marked only by metadata/`noindex` and are always rejected by `verify:production`.

See [`site/README.md`](site/README.md) for the complete local, release, publish, and rollback instructions.

## Automation

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| [`release.yml`](.github/workflows/release.yml) | `workflow_dispatch` with version | Builds Rust/Android, signs APK with repository secrets, packages Arch/DEB/RPM/AppImage, verifies assets, publishes GitHub Release with `SHA256SUMS` |
| [`pages.yml`](.github/workflows/pages.yml) | push to main paths + `workflow_dispatch` | Builds site and mdBook from real GitHub Releases, runs unit/browser/production checks, uploads only `site/dist`, deploys to GitHub Pages, runs anonymous smoke checks |
| [`site-check.yml`](.github/workflows/site-check.yml) | pull requests | Read-only checks on synthetic fixtures for `/briskmic/` and `/`, Chromium/Firefox/WebKit E2E, removal/pause scenarios |

Run a release from the command line:

```bash
gh workflow run release.yml --repo leocallidus/briskmic --ref main \
  --raw-field version=0.1.0 --raw-field request_id="release-$(date -u +%Y%m%dT%H%M%SZ)"
gh run list --repo leocallidus/briskmic --workflow release.yml --limit 5
gh run watch <run-id> --repo leocallidus/briskmic --exit-status
```

Publish or redeploy the site:

```bash
gh workflow run pages.yml --repo leocallidus/briskmic --ref main \
  --raw-field request_id="site-$(date -u +%Y%m%dT%H%M%SZ)"
```

Actions are pinned to full commit SHAs, workflows use least-privilege permissions, and no GitHub token is exposed to the browser or to site content.

## Testing and evidence

| Suite | Command | Current coverage |
| --- | --- | --- |
| Static/type/content check | `npm --prefix site run check` | strict TypeScript, Astro check, configs, 25 book chapters, assets |
| Unit tests | `npm --prefix site test` | 24 tests: release normalization, version order, filenames, checksums, safe Markdown, config, pagination |
| Static tree verification | `npm --prefix site run verify` | internal links/anchors, canonical URLs, no leaked files/tokens, search index, sitemap |
| Browser E2E | `npm --prefix site run test:e2e` | 21 scenarios × Chromium, Firefox, WebKit on both `/briskmic/` and `/` |
| Release scenarios | `npm --prefix site run test:scenarios` | removed release/asset, changed notes, paused offline build, production fixture guard |
| Production guard | `npm --prefix site run verify:production` | no fixtures, no local origin, no test strings, HTTPS only |
| Package isolation | `packaging/linux/test-isolated.sh` | Arch, Debian 13, Ubuntu 24.04, Fedora 44, AppImage with/without FUSE |

Recent anonymized evidence lives in [`site/evidence/`](site/evidence/): screenshots (390 px/1366 px, light/dark, no-JS), lab Web Vitals (LCP median 776 ms, CLS 0), traffic budgets (JS 1.6 KiB gzip, CSS 7.6 KiB gzip, initial page 52 KiB) and container package logs.

## Privacy and security model

- Audio travels directly between the phone and computer over QUIC/TLS; no account or cloud relay is involved.
- Saved pair secrets live in platform-secure storage (Secret Service on Linux, DPAPI on Windows, Android Keystore + AES-GCM on Android).
- Diagnostics are exported only by explicit action and exclude audio, keys, pairing codes, addresses, device names, and paths.
- The website is fully static: no analytics, no third-party widgets, no GitHub API calls from the browser; search index is loaded only when search is opened.
- GitHub Actions secrets are available only to the release signing step; the keystore is removed from the temporary directory after signing.

## Known limitations

- **Single direction only** — duplex (microphone and speakers at the same time) is disabled because the verified wired route list is empty in this build.
- **Physical hardware validation** — container/Xvfb checks cover installation, launch, update, removal, and packaging; real USB tethering, ADB, OBS/player audio, and acoustic tests depend on your devices and environment.
- **USB without debugging** requires manually enabling Android USB tethering; other computer programs may consume mobile data while it is enabled.
- **Windows packaging** is not included in this release (signed system audio component and publisher certificate are not available).
- **No project license file** is included in the repository yet; do not assume redistribution rights beyond what GitHub’s terms and applicable law allow.

## License and status

No `LICENSE` file is currently provided in this repository. The source is publicly visible for review and issue reporting; add an explicit license before redistributing or contributing code if required by your organization.

---

## Русский

**briskmic** превращает телефон Android в микрофон или беспроводные колонки для компьютера Linux.

[Сайт](https://leocallidus.github.io/briskmic/) · [Руководство пользователя](https://leocallidus.github.io/briskmic/docs/) · [Релизы](https://github.com/leocallidus/briskmic/releases) · [Журнал изменений](https://leocallidus.github.io/briskmic/changelog/)

### Что это

На компьютере Linux x86-64 с PipeWire появляются два независимых устройства:

- **`briskmic Microphone`** — моно, 48 кГц: звук с микрофона телефона для OBS, браузера и программ звонка.
- **`briskmic Speakers`** — стерео L/R, 48 кГц: в него отправляется только выбранный поток плеера, и он звучит на телефоне.

Аккаунт, облако, телеметрия и обязательный интернет для передачи звука не нужны. Системные устройства по умолчанию не меняются. В этой версии работает одно направление за раз.

### Загрузки

Все файлы скачиваются напрямую из GitHub Releases. Рядом с каждым файлом на сайте указаны версия, архитектура, размер, полное имя, SHA-256 и ссылка на главу установки.

| Система | Файл |
| --- | --- |
| Arch Linux x86-64 | [`briskmic-0.1.0-1-x86_64.pkg.tar.zst`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1-x86_64.pkg.tar.zst) |
| Debian / Ubuntu x86-64 | [`briskmic_0.1.0-1_amd64.deb`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic_0.1.0-1_amd64.deb) |
| Fedora x86-64 | [`briskmic-0.1.0-1.x86_64.rpm`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1.x86_64.rpm) |
| Совместимые системы Linux | [`briskmic-0.1.0-x86_64.AppImage`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-x86_64.AppImage) |
| Android 10+ (`arm64-v8a`) | [`briskmic-0.1.0.apk`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0.apk) |
| Все суммы | [`SHA256SUMS`](https://github.com/leocallidus/briskmic/releases/latest/download/SHA256SUMS) |

Перед установкой проверьте контрольную сумму:

```bash
sha256sum ./briskmic_0.1.0-1_amd64.deb
```

### Возможности

- Три способа связи: Wi-Fi / локальная сеть, USB без отладки через системный USB-модем, USB с отладкой и ADB.
- До 16 сохранённых пар с защищёнными слотами и отдельными параметрами звука.
- Проверка микрофона (до 5 секунд только в памяти ПК, без отправки в звонок) и тест левого/правого канала колонок.
- История обезличенных числовых сводок и сравнение A/B с честным прочерком для несопоставимых данных.
- Локальная диагностика: без аккаунта, облака и скрытой отправки данных.
- Статический сайт Astro и книга mdBook с поиском на русском и латинице, светлой/тёмной темой, работой без JavaScript и поддержкой уменьшенного движения.

### Сборка и публикация

- **Клиент Linux:** `cargo build --locked --release -p bm-desktop --bin briskmic`.
- **Android:** `cd apps/android && ./gradlew :app:assembleRelease`, затем `zipalign` + `apksigner` (в CI ключ хранится в секретах репозитория).
- **Пакеты Linux:** `packaging/linux/build-packages.sh`; изолированные проверки — `packaging/linux/test-isolated.sh`.
- **Сайт и книга:** `npm --prefix site ci`, `npm --prefix site run check`, `test`, `build`, `verify`, `test:e2e`; production-сборка читает GitHub Releases через `gh api` и проверяет фактические байты и SHA-256.
- **Релиз:** workflow `release.yml` запускается через `gh workflow run release.yml ...`, собирает и подписывает APK, собирает четыре пакета Linux, создаёт GitHub Release и `SHA256SUMS`.
- **Публикация сайта:** workflow `pages.yml` собирает `site/dist/` из реальных Releases, проверяет и выкладывает на GitHub Pages; `site-check.yml` проверяет pull requests без деплоя.

### Ограничения

- Одновременно доступно только одно направление звука (дуплекс в этой сборке отключён).
- USB без отладки требует вручную включить USB-модем; другие программы могут расходовать мобильный трафик.
- Windows-пакет в выпуск не входит.
- Реальные USB-модем, ADB, OBS/плеер и акустика зависят от вашего оборудования и прошивки; проверяйте звук перед звонком.
- Файл лицензии в репозитории пока не добавлен.

Подробные доказательства проверок, скриншоты и матрица приёмки — в [`site/evidence/`](site/evidence/) и [`site/ACCEPTANCE.md`](site/ACCEPTANCE.md).

# briskmic

[English](README.md) · **Русский**

**Превращает телефон Android в микрофон или беспроводные колонки для компьютера с Linux.**

[![Сайт](https://img.shields.io/badge/website-leocallidus.github.io%2Fbriskmic-3BFB9A?style=flat-square&logo=githubpages&logoColor=0B1220)](https://leocallidus.github.io/briskmic/)
[![Руководство](https://img.shields.io/badge/docs-read%20the%20guide-74E6C1?style=flat-square&logo=mdbook&logoColor=0B1220)](https://leocallidus.github.io/briskmic/docs/)
[![Последний релиз](https://img.shields.io/github/v/release/leocallidus/briskmic?style=flat-square&label=release&logo=github)](https://github.com/leocallidus/briskmic/releases/latest)
[![Загрузки](https://img.shields.io/github/downloads/leocallidus/briskmic/total?style=flat-square&label=downloads)](https://github.com/leocallidus/briskmic/releases)
[![Лицензия: MIT](https://img.shields.io/badge/license-MIT-3BFB9A?style=flat-square)](LICENSE)

[![Pages deploy](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/pages.yml?branch=main&style=flat-square&label=pages%20deploy)](https://github.com/leocallidus/briskmic/actions/workflows/pages.yml)
[![Release build](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/release.yml?branch=main&style=flat-square&label=release%20build)](https://github.com/leocallidus/briskmic/actions/workflows/release.yml)
[![Site check](https://img.shields.io/github/actions/workflow/status/leocallidus/briskmic/site-check.yml?branch=main&style=flat-square&label=site%20check)](https://github.com/leocallidus/briskmic/actions/workflows/site-check.yml)
[![Last commit](https://img.shields.io/github/last-commit/leocallidus/briskmic/main?style=flat-square)](https://github.com/leocallidus/briskmic/commits/main)
[![Stars](https://img.shields.io/github/stars/leocallidus/briskmic?style=flat-square&logo=github)](https://github.com/leocallidus/briskmic/stargazers)

[![Rust](https://img.shields.io/badge/Rust-1.100-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Astro](https://img.shields.io/badge/Astro-7.5.3-FF5D01?style=flat-square&logo=astro&logoColor=white)](https://astro.build/)
[![mdBook](https://img.shields.io/badge/mdBook-0.5.4-3BFB9A?style=flat-square&logo=rust&logoColor=0B1220)](https://rust-lang.github.io/mdBook/)
[![Linux](https://img.shields.io/badge/Linux-x86--64%20%7C%20PipeWire-FCC624?style=flat-square&logo=linux&logoColor=black)](#загрузки)
[![Arch Linux](https://img.shields.io/badge/Arch-.pkg.tar.zst-1793D1?style=flat-square&logo=archlinux&logoColor=white)](#загрузки)
[![Debian / Ubuntu](https://img.shields.io/badge/Debian%20%2F%20Ubuntu-.deb-A80030?style=flat-square&logo=debian&logoColor=white)](#загрузки)
[![Fedora](https://img.shields.io/badge/Fedora-.rpm-51A2DA?style=flat-square&logo=fedora&logoColor=white)](#загрузки)
[![AppImage](https://img.shields.io/badge/AppImage-portable-3BFB9A?style=flat-square)](#загрузки)
[![Android](https://img.shields.io/badge/Android-10%2B%20arm64--v8a-3DDC84?style=flat-square&logo=android&logoColor=white)](#загрузки)

![Главная страница briskmic](site/evidence/screenshots/home-hero-1366-light.png)

**briskmic** подключает телефон Android к компьютеру с Linux по локальной сети или USB-кабелю и создаёт на компьютере два независимых аудиоустройства:

- **`briskmic Microphone`** — моно, 48 кГц: звук с микрофона телефона доступен в OBS, браузерах и программах звонков.
- **`briskmic Speakers`** — стерео L/R, 48 кГц: на телефон воспроизводится только звук, направленный в этот выход.

Для передачи звука не нужны аккаунт, облачный сервис, телеметрия или постоянное подключение к интернету. Системные аудиоустройства по умолчанию не меняются, а общий микс физических колонок не захватывается.

## Быстрые ссылки

| Что | Где |
| --- | --- |
| Сайт и загрузки для Linux | https://leocallidus.github.io/briskmic/ |
| Руководство пользователя (на русском, с поиском) | https://leocallidus.github.io/briskmic/docs/ |
| Релизы и контрольные суммы | https://github.com/leocallidus/briskmic/releases |
| Журнал изменений | https://leocallidus.github.io/briskmic/changelog/ |
| Источники и материалы | https://leocallidus.github.io/briskmic/credits/ |

## Загрузки

Все файлы скачиваются **напрямую из GitHub Releases**; сайт получает сведения о релизах и заметки из того же публичного репозитория во время сборки.

| Платформа | Пакет | Прямая ссылка |
| --- | --- | --- |
| Arch Linux x86-64 | `.pkg.tar.zst` | [`briskmic-0.1.0-1-x86_64.pkg.tar.zst`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1-x86_64.pkg.tar.zst) |
| Debian / Ubuntu x86-64 | `.deb` (amd64) | [`briskmic_0.1.0-1_amd64.deb`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic_0.1.0-1_amd64.deb) |
| Fedora x86-64 | `.rpm` | [`briskmic-0.1.0-1.x86_64.rpm`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-1.x86_64.rpm) |
| Совместимые системы Linux x86-64 | `.AppImage` | [`briskmic-0.1.0-x86_64.AppImage`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0-x86_64.AppImage) |
| Android 10+ (`arm64-v8a`) | подписанный `.apk` | [`briskmic-0.1.0.apk`](https://github.com/leocallidus/briskmic/releases/latest/download/briskmic-0.1.0.apk) |
| Все файлы | `SHA256SUMS` | [`SHA256SUMS`](https://github.com/leocallidus/briskmic/releases/latest/download/SHA256SUMS) |

На сайте у каждого файла указаны версия, архитектура, размер, имя, полный SHA-256, кнопка копирования и ссылка на соответствующую главу установки. Перед установкой проверьте SHA-256 скачанного файла:

```bash
sha256sum ./briskmic-0.1.0-1-x86_64.pkg.tar.zst
```

На Linux нужен x86-64 с PipeWire (и менеджером сеанса, например WirePlumber). На телефоне нужен Android 10 или новее и `arm64-v8a`. В [руководстве пользователя](https://leocallidus.github.io/briskmic/docs/) описаны Wi-Fi, USB без отладки, USB с ADB, первый звук, диагностика и удаление.

## Возможности

- **Два независимых направления** — микрофон телефона на ПК или звук плеера с ПК на телефон; в этой сборке одновременно работает только одно направление.
- **Три способа связи** — Wi-Fi / локальная сеть (DNS-SD или ручной адрес), USB с ADB и USB без отладки через системный USB-модем Android.
- **Локальность и приватность** — без аккаунтов, телеметрии и облачных посредников; диагностика формируется и сохраняется локально только по явному действию.
- **Сохранённые пары** — до 16 защищённых профилей с отдельными параметрами звука, переименованием, переподключением и удалением.
- **Проверки звука** — проверка микрофона (до 5 секунд хранятся только в памяти ПК и не отправляются в звонок) и тест левого/правого канала колонок.
- **История и сравнение A/B** — обезличенные числовые сводки сеансов с честным «—» для несопоставимых данных.
- **Статический сайт документации** — лендинг на Astro, безопасный Markdown-журнал выпусков, ленивый локальный поиск по книге, управление с клавиатуры, светлая/тёмная темы, уменьшенное движение и работа без JavaScript.

## Структура репозитория

```text
README.md            английский README
README.ru.md         русский README
LICENSE              лицензия MIT
apps/
  android/            клиент Kotlin + Jetpack Compose, JNI-мост, сборка Gradle
  desktop/            клиент Rust + egui (Linux PipeWire / аудио Windows)
crates/               общий Rust-воркспейс: протокол, аудио, транспорт, сеть,
                      профили, метрики, история, платформенные адаптеры
protocol/             векторы и документация протокола BM1
packaging/
  linux/              PKGBUILD для Arch, сборщик DEB, spec/сборщик RPM, рецепт AppImage,
                      сборка совместимого бинарника и изолированные тесты пакетов
  windows/            скрипты упаковки Windows (не входят в этот выпуск)
site/                 сайт Astro 7, подготовка mdBook, скрипты проверки,
                      тесты Playwright, синтетические фикстуры, доказательства
docs/
  USER-GUIDE.md       исходник руководства пользователя на русском
  USER-GUIDE-EN.md    исходник руководства пользователя на английском
  book/               mdBook book.toml, 25 глав, тема и локальный поиск
assets/brand/         утверждённый знак «Петля b» и готовые размеры значков
.github/workflows/    release.yml, pages.yml, site-check.yml
```

### Как это устроено

```text
Приложение Android ──QUIC/TLS по Wi-Fi, ADB или USB-модему── приложение Rust на ПК
         │                                                          │
         └──────────── протокол BM1 (SPAKE2, PCM 48 кГц) ────────────┘
                                                                    │
                                                      аудиоустройства PipeWire / Windows
                                                                    │
                                                           briskmic Microphone / Speakers

GitHub Releases ──gh api── каталог при сборке ── Astro + mdBook ── site/dist ── GitHub Pages
        │
        └── бинарные файлы (4 пакета Linux + подписанный APK + SHA256SUMS)
```

## Сборка из исходников

### Клиент для Linux

Требования: Rust 1.100.1 (edition 2024), `pkg-config`, заголовки разработки PipeWire.

```bash
cargo build --locked --release -p bm-desktop --bin briskmic
./target/release/briskmic
```

### Клиент для Android

Требования: JDK 17+ (в CI используется 21), Android SDK 37, build-tools 36.0.0, NDK `30.0.16248370`, Rust target `aarch64-linux-android`.

```bash
rustup target add aarch64-linux-android
cd apps/android
./gradlew :app:assembleRelease
# Результат: app/build/outputs/apk/release/app-release-unsigned.apk
```

Подпись выполняется вне Gradle с помощью `zipalign` и `apksigner`:

```bash
BT="$ANDROID_HOME/build-tools/36.0.0"
"$BT/zipalign" -p -f 4 app-release-unsigned.apk app-aligned.apk
"$BT/apksigner" sign --ks release.keystore --ks-key-alias briskmic \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEY_PASSWORD \
  --out briskmic-0.1.0.apk app-aligned.apk
"$BT/apksigner" verify --verbose --print-certs briskmic-0.1.0.apk
```

Workflow выпуска использует секреты репозитория `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS` и `ANDROID_KEY_PASSWORD`; ключ в репозитории не хранится.

### Пакеты Linux

```bash
# Собрать бинарник, совместимый с glibc 2.31, и четыре пакета в packaging/linux/out/<version>-<release>/
packaging/linux/build-packages.sh

# Изолированные проверки установки/обновления/запуска/удаления в одноразовых контейнерах (Podman)
packaging/linux/test-isolated.sh packaging/linux/out/0.1.0-1 packaging/linux/out/0.1.0-2
```

Совместимый бинарник собирается с закреплёнными `zig 0.14.1` и `cargo-zigbuild 0.25.1`, поэтому один и тот же артефакт работает как в Arch Linux, так и в более старых дистрибутивах на glibc. Подробности и результаты — в [`packaging/linux/README.md`](packaging/linux/README.md).

### Сайт и руководство пользователя

Требования: Node.js ≥ 22.23.4 (в CI используется 24), npm; mdBook 0.5.4 устанавливается скриптом проекта с закреплённой SHA-256.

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

Production-сборка из реальных GitHub Releases:

```bash
export SITE_ORIGIN="https://leocallidus.github.io"
export SITE_BASE="/briskmic/"
export RELEASE_REPO="leocallidus/briskmic"
GH_TOKEN="$(gh auth token)" npm --prefix site run build
npm --prefix site run verify
npm --prefix site run verify:production
```

Правила production-сборки:

- все страницы GitHub Releases читаются на стороне сборки через `gh api --paginate --slurp`;
- принимаются только стабильные semver-теги (`v1.2.3` / `1.2.3`); черновики, предварительные выпуски, nightly-теги, неверные архитектуры, debug/unsigned-файлы отклоняются;
- размеры и SHA-256 сверяются с фактически скачанными байтами анонимно;
- сломанный или отсутствующий файл закрывает только этот формат; ошибки API/сети останавливают деплой, чтобы не опубликовать ложную пустую страницу;
- `downloadsPaused: true` создаёт офлайн-справочную сборку без ссылок на релизы и команд установки;
- фикстуры помечаются только метаданными/`noindex` и всегда отклоняются `verify:production`.

Полные инструкции по локальной сборке, выпуску, публикации и откату — в [`site/README.ru.md`](site/README.ru.md).

## Автоматизация

| Workflow | Запуск | Назначение |
| --- | --- | --- |
| [`release.yml`](.github/workflows/release.yml) | `workflow_dispatch` с версией | Собирает Rust/Android, подписывает APK секретами репозитория, упаковывает Arch/DEB/RPM/AppImage, проверяет файлы и публикует GitHub Release с `SHA256SUMS` |
| [`pages.yml`](.github/workflows/pages.yml) | push в `main` по путям + `workflow_dispatch` | Собирает сайт и mdBook из реальных GitHub Releases, запускает модульные/браузерные/production-проверки, загружает только `site/dist`, публикует на GitHub Pages и выполняет анонимные smoke-проверки |
| [`site-check.yml`](.github/workflows/site-check.yml) | pull requests | Проверки только на чтение с синтетическими фикстурами для `/briskmic/` и `/`, E2E в Chromium/Firefox/WebKit, сценарии удаления/паузы |

Запуск выпуска из командной строки:

```bash
gh workflow run release.yml --repo leocallidus/briskmic --ref main \
  --raw-field version=0.1.0 --raw-field request_id="release-$(date -u +%Y%m%dT%H%M%SZ)"
gh run list --repo leocallidus/briskmic --workflow release.yml --limit 5
gh run watch <run-id> --repo leocallidus/briskmic --exit-status
```

Публикация или пересборка сайта:

```bash
gh workflow run pages.yml --repo leocallidus/briskmic --ref main \
  --raw-field request_id="site-$(date -u +%Y%m%dT%H%M%SZ)"
```

Actions закреплены по полным SHA коммитов, workflow используют минимальные права, а GitHub-токен не попадает в браузер и содержимое сайта.

## Тестирование и доказательства

| Набор | Команда | Текущее покрытие |
| --- | --- | --- |
| Статическая/типовая/контентная проверка | `npm --prefix site run check` | строгий TypeScript, Astro check, конфигурации, 25 глав книги, ресурсы |
| Модульные тесты | `npm --prefix site test` | 24 теста: нормализация релизов, порядок версий, имена файлов, контрольные суммы, безопасный Markdown, конфигурация, пагинация |
| Проверка статического дерева | `npm --prefix site run verify` | внутренние ссылки/якоря, canonical-URL, отсутствие утечек файлов/токенов, индекс поиска, sitemap |
| Браузерные E2E | `npm --prefix site run test:e2e` | 21 сценарий × Chromium, Firefox, WebKit на `/briskmic/` и `/` |
| Сценарии релизов | `npm --prefix site run test:scenarios` | удалённый релиз/файл, изменённые заметки, офлайн-сборка с паузой, production-guard для фикстур |
| Production-guard | `npm --prefix site run verify:production` | без фикстур, локального origin, тестовых строк; только HTTPS |
| Изоляция пакетов | `packaging/linux/test-isolated.sh` | Arch, Debian 13, Ubuntu 24.04, Fedora 44, AppImage с FUSE и без |

Обезличенные доказательства находятся в [`site/evidence/`](site/evidence/): скриншоты (390 px/1366 px, светлая/тёмная темы, без JS), лабораторные Web Vitals (медиана LCP 744 мс, CLS 0), бюджеты трафика (JS 1,6 КиБ gzip, CSS 7,6 КиБ gzip, первичная загрузка 52 КиБ) и журналы контейнерных проверок пакетов.

## Приватность и безопасность

- Звук передаётся напрямую между телефоном и компьютером по QUIC/TLS; аккаунт и облачный посредник не используются.
- Секреты сохранённых пар хранятся в защищённом хранилище платформы (Secret Service в Linux, DPAPI в Windows, Android Keystore + AES-GCM в Android).
- Диагностика экспортируется только по явному действию и не содержит звука, ключей, кодов сопряжения, адресов, имён устройств и путей.
- Сайт полностью статический: нет аналитики, сторонних виджетов и обращений к GitHub API из браузера; индекс поиска загружается только при открытии поиска.
- Секреты GitHub Actions доступны только шагу подписи релиза; keystore удаляется из временного каталога после подписания.

## Ограничения

- Одновременно доступно только одно направление звука (дуплекс в этой сборке отключён).
- USB без отладки требует вручную включить USB-модем; другие программы могут расходовать мобильный трафик.
- Windows-пакет в выпуск не входит.

## Лицензия

briskmic распространяется по лицензии MIT. Copyright (c) 2026 leocallidus. Полный текст лицензии — в файле [`LICENSE`](LICENSE).

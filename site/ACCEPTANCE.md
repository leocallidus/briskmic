# Приёмка сайта briskmic

Дата проверки: **22 декабря 2026**. Документ фиксирует фактические результаты после публикации. Связанные документы: [README.md](README.md), [README.ru.md](README.ru.md), [DESIGN.md](DESIGN.md), [ASSETS.md](ASSETS.md), [CONTENT-MAP.md](CONTENT-MAP.md), `packaging/linux/README.md`, корневой [README.md](../README.md).

## 1. Итог

| Направление | Статус | Подтверждение |
| --- | --- | --- |
| Репозиторий и исходники | **пройдено** | https://github.com/leocallidus/briskmic (публичный, `main`, 360 файлов) |
| Лендинг Astro | **пройдено** | https://leocallidus.github.io/briskmic/ — HTTPS 200, без демонстрационной плашки |
| Книга mdBook | **пройдено** | https://leocallidus.github.io/briskmic/docs/ — 25 глав, поиск, 200; 404 в глубине |
| GitHub Release `v0.1.0` | **пройдено** | 4 пакета Linux + подписанный APK + `SHA256SUMS`; создан workflow `release.yml`, run `51081035158` |
| Публичные Linux-пакеты | **пройдено** | анонимное скачивание и сверка SHA-256; установка/запуск/удаление публичных байтов в Arch, Ubuntu 24.04, Fedora 44; AppImage FUSE-запуск |
| Android-клиент | **пройдено (получение и подпись)** | `briskmic-0.1.0.apk`, `apksigner` v3, `CN=briskmic`; физическая установка на телефон и первый звук не выполнялись |
| GitHub Pages | **пройдено** | `build_type=workflow`, HTTPS, успешный `pages.yml` (включая `build`, `deploy`, `smoke`) |
| Публичная проверка без авторизации | **пройдено** | все маршруты 200, неизвестная глава 404, 5 файлов скачаны и сверены по SHA-256 |
| Физические испытания звука/USB/ADB | **не проверено** | нет выделенного стенда/акустики; отражено в ограничениях |

## 2. Фактическое состояние публикации

- **GitHub:** `leocallidus/briskmic`, публичный, основная ветка `main`; исходники отправлены через Git/`gh`.
- **GitHub Pages:** включён через `gh api --method POST repos/leocallidus/briskmic/pages -f build_type=workflow`; `html_url = https://leocallidus.github.io/briskmic/`, `https_enforced = true`, `cname = null`.
- **GitHub Actions:** `release.yml` (run `51081035158`, вывод `success`: linux, android, publish); `pages.yml` (успешный запуск `51086488547`: build, deploy, smoke успешно; более ранние запуски выявили и исправили переполнение шапки на 320/390 px и имя пакета Android SDK).
- **Release:** https://github.com/leocallidus/briskmic/releases/tag/v0.1.0. Активы:
  - `briskmic-0.1.0-1-x86_64.pkg.tar.zst` 8 867 084 Б, SHA-256 `445fe94db884a240022e1a7f68db368ffc0d079a4159e7f53955cd410fd27c13`;
  - `briskmic_0.1.0-1_amd64.deb` 7 041 094 Б, SHA-256 `7db994130243f6f95da73161c0f8f6a96902e0cb5dc63f85bbd902716b16aff0`;
  - `briskmic-0.1.0-1.x86_64.rpm` 7 056 098 Б, SHA-256 `d59810e0d15022ceaab6ede743022f908f4a22dc30af9b9cdc181c583348df8e`;
  - `briskmic-0.1.0-x86_64.AppImage` 9 525 752 Б, SHA-256 `51b2f17148b01eef788821d81fad335c3e7f3ffefde179b374e5ac33e9e092fd`;
  - `briskmic-0.1.0.apk` 6 843 859 Б, SHA-256 `b61be80689da78e924820ebbe9b7acfca5644668b2a9a4689e659d2ab61ac28e`;
  - `SHA256SUMS` 471 Б.
- **Android-подпись:** ключ выпущен и хранится вне репозитория (`~/.config/briskmic/release.keystore`), параметры — в секретах репозитория `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`, `ANDROID_KEY_ALIAS`, `ANDROID_KEY_PASSWORD`; в Git секретов нет. Сертификат: `CN=briskmic, OU=briskmic, O=briskmic, C=RU`, SHA-256 `31a2ff5b57bf167c42ba05127056d84a5dd031fd045b71953602a8fc5def7b16`, подпись APK Signature Scheme v3; локальный и публичный `apksigner verify` — `Verifies`.
- **Веб-ресурсы:** `SITE_ORIGIN=https://leocallidus.github.io`, `SITE_BASE=/briskmic/`; сайт читает Releases через `gh api` при сборке; браузер не обращается к API. Android-ссылка в `config/distribution.json` указывает на подписанный APK из `v0.1.0`; при `downloadsPaused` ссылки на APK и Linux-файлы скрываются.
- **Исходные артефакты:** исторический `dist/` не перезаписывался; в нём дополнительно появился локально подписанный `dist/briskmic-0.1.0.apk` и `.sha256` (в Git не входят). Плашка «Демонстрационные данные» удалена из вёрстки сайта и книги; fixture-сборка остаётся изолированной через `origin: fixture` и `noindex`.
- **Лицензия:** MIT; файл `LICENSE` добавлен в корень репозитория, метаданные пакетов обновлены на MIT.

## 3. Окружение проверок

| Инструмент | Версия |
| --- | --- |
| Хост | Arch Linux, Linux `7.3.9-arch1-1` x86-64 |
| Node.js / npm | `v26.15.1` / `12.2.3` (CI Node 24) |
| Astro / TypeScript | `7.5.3` / `6.0.3` |
| mdBook | `0.5.4` (SHA-256 архива сверяется в `site/tools.lock.json`) |
| Playwright | `1.66.1` (Chromium 161, Firefox 162.0.1, WebKit 27.2) |
| `gh` | `2.108.0` |
| Rust / Android | Rust `1.100.1`, JDK 21, Android SDK platform `android-37.0`, build-tools `36.0.0`, NDK `30.0.16248370` |
| Упаковка Linux | `makepkg 7.1.0`, `dpkg-deb`, `appimagetool 1.9.1` (AppImage), type2-runtime `20251108`, `zig 0.14.1`, `cargo-zigbuild 0.25.1`; в CI сборка RPM/Arch выполняется в контейнерах Fedora 44/Arch |

## 4. Выполненные проверки

| Проверка | Результат | Доказательство |
| --- | --- | --- |
| `release.yml` через `gh workflow run` | успешно; Linux + Android + publish | https://github.com/leocallidus/briskmic/actions/runs/51081035158 |
| `pages.yml` через `gh`/push | успешно; build (63 e2e: 21 × 3 движка на production-статике), deploy, smoke | https://github.com/leocallidus/briskmic/actions/runs/51086488547 |
| Анонимный `smoke-public.py` по публичному URL | все маршруты 200, 404 на неизвестной главе, 4 Linux-файла скачаны и совпали по размеру и SHA-256 | `site/evidence/logs/public-smoke.log` |
| Публичный APK | скачан, SHA-256 совпал с `SHA256SUMS`, `apksigner verify` — `Verifies`, v3, `CN=briskmic` | `site/evidence/logs/public-apk-verify.log` |
| Публичные пакеты в изолированных окружениях | Arch: установка/запуск Xvfb/удаление; Ubuntu 24.04: то же для `.deb`; Fedora 44: `rpm -V`/запуск/удаление; AppImage: FUSE-запуск на хосте после `chmod +x` | `site/evidence/packaging/public-release-container-tests.log` |
| Локальные проверки | `check` — 0 ошибок; `test` — 24/24; `build` из реального Releases — 78 файлов, 34 HTML, 25 глав, 29 URL sitemap; `verify`, `verify:production` — OK | `site/evidence/logs/production-build.log`, `production-verify.log`, `production-verify-production.log` |
| Скриншоты production-сборки | 16 PNG: 390/1366, light/dark, загрузки, версия 0.1.0, глава, поиск, без JS; демонстрационной плашки нет | `site/evidence/screenshots/` |
| Бюджет/лабораторные Web Vitals | JS 1,6 КиБ gzip, CSS 7,6 КиБ gzip, первичная загрузка ~52 КиБ; LCP медиана 744 мс, CLS 0 | `site/evidence/vitals-lab.json`, лог pages workflow |
| Локальные сценарии F13/F14/F15/E09 | удаление версии/файла, F14-отказ, offline-пауза — OK | `site/evidence/logs/scenarios.log` |
| Чистая копия | сборка без `docs/work-docs`, `dist/`, `target/`, `.tools/`, `node_modules` — OK | `site/evidence/logs/clean-copy-build.log` |

## 5. Матрица A01–A24

| ID | Статус | Результат и подтверждение |
| --- | --- | --- |
| A01 | **пройдено** | Заголовок, требования, оба действия, переключатель направления и начало загрузок видны на 1366×768; на 390×844 основная кнопка до прокрутки. Скриншоты `home-hero-1366-light/dark.png`, `home-hero-390-light/dark.png`; e2e «Адаптивность» в 3 движках на production. |
| A02 | **пройдено** | Утверждённый знак briskmic и локальные знаки Arch/Debian/Ubuntu/Fedora/AppImage отображаются в обеих темах, запросы только к своему origin; реестр `ASSETS.md`, уведомления `/credits/`. |
| A03 | **пройдено** | «Микрофон»: телефон → ПК (маршрут 180–900 мс, приём 900–1150 мс); «Колонки»: ПК → телефон; конечный статичный кадр; 10 быстрых переключений дают один маршрут и подпись, фокус сохраняется, нет звука/загрузок/обращений к медиа. `motion.spec.ts` в 3 движках. |
| A04 | **пройдено** | `prefers-reduced-motion` сразу даёт конечный кадр, смена настройки в открытой вкладке останавливает движение; без JS работают контент, переключатель, загрузки, архив, книга; клавиатура/320–1920 px проверены. |
| A05 | **пройдено** | На публичном сайте 4 формата: `.pkg.tar.zst`/`x86_64`, `.deb`/`amd64`, `.rpm`/`x86_64`, `.AppImage`/`x86_64`; версия 0.1.0, размеры, имена, полные SHA-256 и главы совпадают со снимком Release `v0.1.0`; `production.spec.ts` прошёл в 3 движках. |
| A06 | **пройдено** | Публичный `briskmic-0.1.0-1-x86_64.pkg.tar.zst` получен из Release `v0.1.0`, SHA-256 совпал; установлен, запущен под Xvfb и удалён в контейнере Arch Linux; `ARCH_PUBLIC_OK`. |
| A07 | **пройдено** | Публичный `briskmic_0.1.0-1_amd64.deb` проверен по SHA-256; установлен, запущен под Xvfb и удалён в Ubuntu 24.04 (`UBUNTU_PUBLIC_OK`); локальный кандидат также проверен в Debian 13. |
| A08 | **пройдено** | Публичный `briskmic-0.1.0-1.x86_64.rpm` проверен по SHA-256; `dnf install`, `rpm -V`, запуск под Xvfb, `dnf remove` в Fedora 44 (`FEDORA_PUBLIC_OK`). |
| A09 | **пройдено** | Публичный `briskmic-0.1.0-x86_64.AppImage` проверен по SHA-256; после `chmod +x` запущен с FUSE на хосте (Xvfb, временный HOME, код 124 тайм-аута); ранее проверены отказ без FUSE и `APPIMAGE_EXTRACT_AND_RUN=1` в Ubuntu 24.04, а также замена/удаление. |
| A10 | **пройдено** | Статус Android достоверный: в Release `v0.1.0` опубликован подписанный `briskmic-0.1.0.apk`, сайт и книга показывают ссылку из `config/distribution.json`; `verify:production` подтверждает HTTPS-URL и отсутствие debug/unsigned/test; тестовые APK не публикуются. |
| A11 | **пройдено (получение и подпись)** | Рабочий путь получения: кнопка на сайте → прямой APK из GitHub Release → SHA-256 → подпись `CN=briskmic`; инструкция в книге. Физическая установка на телефон и первый звук не выполнялись (см. §7). |
| A12 | **пройдено** | F01–F10: пустые/черновые/предварительные релизы, 4 файла, числовой порядок, контрольный пример §7.6, посторонние файлы/архитектуры, неоднозначные ревизии, `SHA256SUMS`/`.sha256`, невалидные URL/размеры/статусы, пагинация, коллизия версий; 24 модульных теста проходят. |
| A13 | **пройдено** | Единый снимок Release `v0.1.0` используется главной, архивом, страницей версии (`changelog/v0.1.0/`), книгой и sitemap; даты UTC, безопасный Markdown, обновление заметок без смены тега и удаление старых страниц проверены. |
| A14 | **пройдено** | 25 русских глав собраны; редакторская таблица — `CONTENT-MAP.md`; предупреждение о мобильном трафике до шагов USB-модема, состояние «Подключено · звук выключен», русские подписи кнопок. Физическая сверка на устройстве не выполнялась. |
| A15 | **пройдено** | Поиск: «микрофон», «модем», «диагностика», «PipeWire», «AppImage», «ADB», регистр, `ё`, дефис, префикс; локальный индекс загружается только при открытии поиска, ошибка предлагает оглавление, Escape возвращает фокус; тесты в 3 движках. |
| A16 | **пройдено** | В книге и на сайте доступны Wi-Fi, USB без отладки, USB с отладкой/ADB и 9 диагностических симптомов; E03 проходит в 3 движках на production. |
| A17 | **пройдено** | Оба префикса (`/briskmic/` и `/`) проверены локально (63 теста × 2 базы), production на `/briskmic/` прошёл в GitHub Actions; прямой вход, обновление, «Назад», якоря и 404 работают. |
| A18 | **пройдено** | E10: на главной и в книге нет внешних запросов и вызовов GitHub API из браузера; при заблокированной внешней сети контент, книга, знаки и версии доступны; `verify` проверяет ссылки, SVG, отсутствие утечек; индекс поиска не грузится на главной. |
| A19 | **пройдено** | JS 1,6 КиБ gzip, CSS 7,6 КиБ gzip, первичная загрузка ~52 КиБ (лимиты 35/45/500 КиБ), LCP медиана 744 мс, CLS 0; контраст, клавиатура, фокус, 320–1920 px, уменьшенное движение проверены. Полевые Core Web Vitals не собирались. |
| A20 | **пройдено** | Чистая копия без `docs/work-docs`, `dist/`, `target/`, `.tools/`, `site/node_modules` прошла `npm ci → check → test → build:fixture → verify`; публикация в Actions собирается из checkout без игнорируемых данных. |
| A21 | **пройдено** | `site-check.yml` — без секретов и деплоя, `contents: read`; `pages.yml` — `build` только read, `deploy` — `pages: write`/`id-token: write`, `smoke` — read; F12/F14 подтверждены тестами, production-guard отклоняет фикстуры. |
| A22 | **пройдено** | Release `v0.1.0` и сайт выпущены через GitHub Actions/`gh` из `main`: run `51081035158` (success), pages run `51086488547` (success), SHA `4a7ee46`; Pages настроен через `gh api POST ... build_type=workflow`. |
| A23 | **пройдено** | Анонимная проверка https://leocallidus.github.io/briskmic/: 200 на главной, журнале, книге, 4 главах установки, Android-главе, credits, поисковом индексе; 404 на неизвестной главе; 5 файлов Release скачаны и сверены по SHA-256; APK подпись/`Verifies`. |
| A24 | **пройдено** | F13/F15/E09 воспроизведены локально (удаление страниц/ссылок, пауза выдачи без API и файлов), инструкция отката — в `site/README.md` / `site/README.ru.md`; повторный деплой после исправлений выполнялся (успешные запуски pages).

## 6. Контрольные случаи F01–F16 и E01–E10

- **F01–F16:** `site/tests/catalog.test.ts`, `markdown.test.ts`, `releases.test.ts`, `scripts/check.ts`, `scripts/test-scenarios.ts` — 24/24 модульных теста и сценарии F13/F14/F15; F16 проверен валидатором конфигурации и реальной публикацией подписанного APK.
- **E01–E10:** `site/tests/e2e/*.spec.ts` — в GitHub Actions на production-статике прошли 63 теста (21 × Chromium, Firefox, WebKit), 4 fixture-специфичных теста пропущены по плану; E01-E05/E08 проверены также на `/` локально. В WebKit headless WPE не доставляет событие `download`, поэтому E01 проверяет запрос/ответ/подпись и сумму, а реальная загрузка подтверждена в Chromium/Firefox и анонимным `smoke-public.py` (curl/urllib) на публичном URL.

## 7. Что остаётся непроверенным / ограничения

- **Физические устройства:** установка APK на реальный телефон, первый голосовой сеанс, USB-модем, ADB, OBS/плеер и акустика требуют физического стенда; проверены подпись, запуск приложения под Xvfb, упаковка и веб-путь.
- **Ручная доступность:** тест с реальным диктором (Orca) и человеком-тестировщиком не проводился; автоматические проверки клавиатуры, фокуса, контраста, aria-имён, 320–1920 px и reduced-motion пройдены.
- **Core Web Vitals:** полевые данные не собираются (треккинга нет); лабораторные LCP/CLS и бюджеты подтверждены.
- **Windows:** пакет не входит в выпуск; системный аудиокомпонент и подпись издателя отсутствуют.
- **Дуплекс:** одновременное использование микрофона и колонок отключено в этой сборке.
- **Откат:** инструкция и локальные сценарии проверены; реальный откат опубликованного сайта на GitHub Pages не выполнялся.

## 8. Артефакты доказательств

- `site/evidence/logs/public-smoke.log` — анонимные HTTP-проверки и SHA-256 всех Linux-файлов публичного Release.
- `site/evidence/logs/public-apk-verify.log` — подпись публичного APK.
- `site/evidence/packaging/public-release-container-tests.log` — установка/запуск/удаление публичных файлов в контейнерах Arch/Ubuntu/Fedora и AppImage.
- `site/evidence/logs/production-build.log`, `production-verify.log`, `production-verify-production.log` — production-сборка и проверки.
- `site/evidence/screenshots/` — 16 скриншотов production-сборки (без плашки, версия 0.1.0).
- `site/evidence/vitals-lab.json` — лабораторные Web Vitals.
- `site/evidence/README.md` — полный индекс доказательств.

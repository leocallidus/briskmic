# Доказательства проверок

Каталог лежит **вне** `site/dist/` и не публикуется на GitHub Pages. Логи и скриншоты обезличены: пути пользователя заменены на `<project>`/`<user>`, токены, коды сопряжения, имена устройств и персональные данные отсутствуют.

| Файл / каталог | Что подтверждает |
| --- | --- |
| `logs/check.log` | `tsc --noEmit`, `astro check`, конфигурация, книга и знаки (0 ошибок) |
| `logs/test.log` | 24 модульных теста (F01–F16, Markdown, конфигурация, пагинация) |
| `logs/build-fixture.log` | Сборка fixture-сайта и книги: 25 глав, 160 разделов поиска, sitemap |
| `logs/verify.log` | Проверка `site/dist/`: 79 файлов, 35 HTML, ссылки, canonical, поиск, sitemap |
| `logs/e2e-all-browsers.log` | 63 e2e-теста на `SITE_BASE=/briskmic/` в Chromium, Firefox, WebKit; бюджет главной |
| `logs/root-base.log` | Сборка, `verify` и 63 e2e-теста на `SITE_BASE=/` во всех трёх движках |
| `logs/scenarios.log` | F13/E09 (удаление версии/файла, обновление заметки), F14 (отказ production-проверки для фикстур), F15/E09 (пауза/offline) |
| `logs/production-paused.log` | Production-сборка с `SITE_DOWNLOADS_PAUSED=1`, `verify:production` и e2e Chromium на production-статике |
| `logs/clean-copy-build.log` | Сборка из чистой копии без `docs/work-docs`, `dist/`, `target/`, `.tools/`, `node_modules` |
| `logs/production-empty-gh-mock.log` | Production-сборка с origin=github и пустым массивом релизов (mock `gh`): `verify:production` OK, e2e Chromium 17 passed (4 fixture-only skipped) |
| `logs/smoke-local.log` | Проверка синтаксиса и маршрутов `smoke-public.py` на локальном fixture-preview (`SMOKE_TEST_LOCAL=1`, скачивания пропущены) |
| `logs/capture-evidence.log` | Список снятых скриншотов production-сборки (реальный Release `v0.1.0`) |
| `logs/production-build.log`, `logs/production-verify.log`, `logs/production-verify-production.log` | Production-сборка из GitHub Releases (`v0.1.0`): 78 файлов, 34 HTML, 25 глав, 160 разделов поиска, 29 URL sitemap; `verify` и `verify:production` — OK |
| `logs/public-smoke.log` | Анонимная проверка опубликованного сайта https://leocallidus.github.io/briskmic/: маршруты 200, неизвестная глава 404, 4 Linux-файла скачаны и сверены по размеру и SHA-256 |
| `logs/public-apk-verify.log` | Публичный `briskmic-0.1.0.apk` скачан, SHA-256 совпал с `SHA256SUMS`, `apksigner verify` — `Verifies`, APK Signature Scheme v3 |
| `vitals-lab.json` | Лабораторные LCP/CLS (3 прогона, Chromium, мобильный профиль с throttling) |
| `screenshots/` | 16 PNG production-сборки: 390/1366, светлая/тёмная темы, загрузки с раскрытой суммой, версия 0.1.0, глава, поиск, без JS; демонстрационной плашки нет |
| `packaging/test-isolated.log` | Проверка четырёх форматов Linux: метаданные, состав, контейнеры Arch/Debian 13/Ubuntu 24.04/Fedora 44, AppImage с FUSE и без |
| `packaging/package-hashes.txt` | SHA-256, размеры и сведения о бинарнике локальных кандидатов 0.1.0 (ревизии 1 и 2) |
| `packaging/compat-binary-build.log` | Сборка бинарника glibc ≤ 2.31 через pinned `zig`/`cargo-zigbuild` |
| `packaging/public-release-container-tests.log` | Проверка файлов публичного Release `v0.1.0`: SHA-256, установка/запуск под Xvfb/удаление в Arch, Ubuntu 24.04 и Fedora 44, запуск AppImage с FUSE, подпись APK |

Скриншоты и production-логи сняты с production-сборки, использующей GitHub Release `v0.1.0`; демонстрационной плашки и фиктивных ссылок в ней нет. Остальные логи (`build-fixture.log`, `verify.log`, `e2e-all-browsers.log`, `root-base.log`, `test-isolated.log`, `smoke-local.log`, а также `production-paused.log` и `production-empty-gh-mock.log`) относятся к более ранним локальным прогонам (fixture, offline, mock или пустой каталог) и сохранены как история проверок.

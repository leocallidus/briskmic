# Сайт и руководство briskmic

[English](README.md) · **Русский**

Статический сайт на Astro 7 и книга mdBook 0.5.4, которые собираются в один каталог `site/dist/` для GitHub Pages. Источник версий, заметок и файлов — публичные GitHub Releases (через `gh api` на этапе сборки); браузер посетителя никогда не обращается к GitHub API.

> **Текущее состояние публикации.** Репозиторий: `leocallidus/briskmic` (публичный, ветка `main`). GitHub Release `v0.1.0` опубликован workflow `release.yml` и содержит четыре пакета Linux, подписанный `briskmic-0.1.0.apk` и `SHA256SUMS`. Сайт и книга опубликованы workflow `pages.yml` на GitHub Pages: **https://leocallidus.github.io/briskmic/** и **https://leocallidus.github.io/briskmic/docs/**. Публичная проверка без авторизации и контейнерные проверки опубликованных пакетов пройдены; подробности — в [ACCEPTANCE.md](ACCEPTANCE.md).

## Структура

```text
site/
  README.md                    руководство по сборке, публикации и откату (английский)
  README.ru.md                 руководство по сборке, публикации и откату (русский)
  config/distribution.json     источник выпусков, пауза выдачи, Android-клиент
  config/compatibility.json    редакция руководства, проверенная версия, стенды
  public/brand/                утверждённый знак briskmic (из assets/brand)
  public/logos/                локальные знаки Arch, Debian, Ubuntu, Fedora, AppImage-пиктограмма
  src/                         Astro-компоненты, страницы, стили, lib-модули
  scripts/                     сборка, подготовка книги, поиск, проверки, preview, smoke
  tests/                       модульные тесты, синтетические фикстуры, Playwright-сценарии
  .generated/                  временные данные сборки (не публикуются)
  dist/                        единственный каталог для Pages
  evidence/                    обезличенные доказательства проверок (вне dist)
  ASSETS.md                    реестр происхождения графики и знаков
  CONTENT-MAP.md               соответствие глав книге и исходным руководствам
  ACCEPTANCE.md                матрица A01–A24 с фактическими статусами
docs/book/                     книга mdBook: book.toml, src/SUMMARY.md, главы, тема
packaging/linux/               рецепты четырёх форматов Linux и изолированные проверки
.github/workflows/             release.yml (выпуск), site-check.yml (PR), pages.yml (публикация)
```

## Требования и версии инструментов

- Node.js `>=22.23.4` (в CI закреплён Node 24); npm и `package-lock.json` в `site/`.
- mdBook `v0.5.4` — загружается скриптом `site/scripts/install-mdbook.sh` по pinned URL с проверкой SHA-256 из `site/tools.lock.json`. Вручную ставить mdBook не нужно; бинарник кладётся в `site/.tools/bin/` (игнорируется Git).
- `gh` (GitHub CLI) с поддержкой `gh api --paginate --slurp`, `curl`, `python3` (только для `smoke-public.py`), `jq` — для production-сборки, публикации и smoke.
- Для браузерных тестов: Playwright 1.66.1 и браузеры Chromium/Firefox/WebKit (`playwright install ...`).
- Для упаковки Linux (отдельно от сборки сайта): `makepkg`, `fakeroot`, `dpkg-deb`, `appimagetool`, `podman` (или `rpmbuild`) — см. `packaging/linux/README.md`.

Зафиксированные версии npm-зависимостей: Astro `7.5.3`, TypeScript `6.0.3`, `@astrojs/check 0.9.12`, `@playwright/test 1.66.1`, `cheerio 1.2.0`, `tsx 4.23.16`. Контрольные суммы инструментов — в `site/tools.lock.json` и `site/package-lock.json`.

## Локальный запуск на синтетических данных

Из корня проекта (fixture-режим не требует сети для GitHub; видимой плашки нет, но сборка использует `origin: fixture`, `noindex` и синтетические ссылки `example/briskmic-fixture`, а `verify:production` всегда её отклоняет):

```bash
export SITE_ORIGIN="http://127.0.0.1:4173"
export SITE_BASE="/briskmic/"
npm --prefix site ci
npm --prefix site run check
npm --prefix site test
npm --prefix site run build:fixture
npm --prefix site run verify
npm --prefix site run test:e2e
```

- `npm --prefix site run check` — строгий TypeScript (`tsc --noEmit`), `astro check`, проверка конфигурации, фикстур, состава и ключей книги, отсутствия внутренних материалов.
- `npm --prefix site test` — 24 модульных теста на фикстурах, без сети (F01–F16, безопасный Markdown, конфигурация, пагинация).
- `npm --prefix site run build:fixture` — единая сборка: Astro → `site/dist/`, затем mdBook в `site/dist/docs/`, затем поисковый индекс, canonical/OG-метаданные книги и `sitemap.xml`.
- `npm --prefix site run verify` — проверка целого дерева `site/dist/`: обязательные файлы, ссылки и якоря, canonical, отсутствие утечек/бинарников/токенов, синхронизация книги с каталогом, `search-index.json`, `sitemap.xml`.
- `npm --prefix site run test:e2e` — Playwright-сценарии E01–E10 и дополнительные проверки; по умолчанию все три проекта (`chromium`, `firefox`, `webkit`). Для одного движка: `npm --prefix site run test:e2e -- --project=chromium`.
- `npm --prefix site run test:scenarios` — сценарии F13/F14/F15/E09: удаление версии и файла, обновление заметки без смены тега, отклонение фикстуры в `verify:production`, production-сборка с приостановленной выдачей. В конце восстанавливает fixture-сборку.
- `npm --prefix site run dev` — собрать fixture-сайт (если ещё не собран), проверить и запустить локальный preview.
- `npm --prefix site run preview` — статический сервер для уже собранного `site/dist/` на `SITE_ORIGIN`/`SITE_BASE` (или на значениях из `.generated/build-meta.json`), с корректным 404 и без SPA-заглушек.

Для проверки корневого пути повторите сборку и тесты с `SITE_BASE=/` (и тем же `SITE_ORIGIN`). Оба префикса проверены в Chromium, Firefox и WebKit.

### Демо-режим и изоляция тестовых данных

- Fixture-каталог лежит в `site/tests/fixtures/`; ссылки ведут на `github.com/example/briskmic-fixture`, размеры и SHA-256 вычислены для детерминированных синтетических байтов (`fixturePayload`). Скачивание в E2E перехватывается Playwright.
- `build-meta.json` фиксирует `mode: "fixture"` и `fixture: true`; в `<head>` добавляется `noindex, nofollow` (включая книгу); видимой плашки о демонстрации нет.
- `npm --prefix site run verify:production` **всегда отклоняет** fixture-сборку, локальный `SITE_ORIGIN`, `example/briskmic-fixture`, тестовые строки и файлы вне разрешённого набора. Никогда не публикуйте fixture-сборку.

## Production-сборка из GitHub Releases

```bash
export SITE_ORIGIN="https://leocallidus.github.io"
export SITE_BASE="/briskmic/"            # или "/" для сайта в корне
export RELEASE_REPO="leocallidus/briskmic"  # уже задан в config/distribution.json
export GH_TOKEN="$(gh auth token)"       # только для шага чтения GitHub Releases
npm --prefix site run build
npm --prefix site run verify
npm --prefix site run verify:production
```

`SITE_ORIGIN`/`SITE_BASE` обязательны и валидируются: только HTTPS, origin без пути/логина/параметров, base нормализуется к виду `/briskmic/` или `/` (без `//`, `..`, `?`, `#`). `RELEASE_REPO` обязателен, если не задан `repository` в `config/distribution.json`; при расхождении env и конфигурации сборка останавливается.

Порядок production-сборки:

1. `gh api --method GET --paginate --slurp repos/<repo>/releases?per_page=100` — собираются все страницы, проверяется структура, уникальность `id` и `draft`/`prerelease`/`published_at`.
2. Выбирается максимальный стабильный тег вида `vMAJOR.MINOR.PATCH` или `MAJOR.MINOR.PATCH` (числовое сравнение; `-rc`, `-beta`, `nightly`, черновики исключаются). Коллизия двух тегов с одной нормализованной версией останавливает сборку. `pinnedVersion` в конфигурации позволяет явно закрепить версию.
3. Для выбранного выпуска запрашиваются все страницы `/releases/<id>/assets?per_page=100`. Имена сверяются с шаблонами `.pkg.tar.zst` / `.deb` / `.rpm` / `.AppImage`; чужие расширения, `debug`, `src.rpm`, другие архитектуры и префиксы не проходят. Несколько подходящих ревизий дают `ambiguous`.
4. `digest` (`sha256:...`) или однозначная запись в `SHA256SUMS`/`<имя>.sha256` (скачивается без авторизации) дают сумму; противоречия и повреждённые строки закрывают формат.
5. Каждый готовый файл скачивается **без авторизации** с ограничением перенаправлений (5), времени и объёма; считаются фактические байты и SHA-256. 404/несовпадение закрывают только этот формат (причина в журнале сборки); временные 5xx/429/тайм-ауты повторяются ограниченно, после исчерпания — сборка останавливается, чтобы не публиковать устаревшее/неполное.
6. Формируется единый снимок `.generated/catalog.json`; из него строятся главная, журнал, страницы версий, книга (команды и имена файлов) и sitemap. Браузер не получает токенов и не вызывает API.

### Приостановка выдачи (`offline`)

- Включение: `"downloadsPaused": true` в `config/distribution.json` (или `SITE_DOWNLOADS_PAUSED=1` для разового запуска).
- Сборка не обращается к API и не читает релизы, пишет `origin: "offline"`, все четыре формата в состоянии `paused`, пустой журнал. На главной выводится «Загрузки приостановлены», в журнале — «История выпусков временно недоступна», в книге нет прямых команд и ссылок на файлы.
- `verify:production` пропускает `offline` только при `paused: true` и отсутствии `ready`-пакетов.
- После снятия паузы выполните свежую production-сборку с доступом к API; кеш не используется.

### Ошибки API и неполные данные

- Корректный пустой массив релизов — нормальная страница «Публичных выпусков пока нет» с четырьмя пояснениями, книгой и историей.
- 5xx/тайм-аут/429 — ограниченный повтор с задержкой, затем ошибка сборки (последняя успешная статика на Pages сохраняется, потому что загрузка артефакта не происходит).
- 401/403/404/повреждённый JSON/неверная схема — явная ошибка с кодом, без подмены пустым списком.
- Один отозванный/непрошедший проверку файл закрывает только свой формат; остальные форматы публикуются после проверки.

## Публикация через GitHub CLI (`gh`)

Публикация затрагивает внешний репозиторий и выполняется только владельцем с подтверждёнными правами. Не создавайте репозиторий и не угадывайте `OWNER/REPO`.

### Однократная настройка Pages (если разрешена)

```bash
export REPOSITORY="<подтверждённый OWNER/REPO>"
gh auth status --hostname github.com
gh repo view "$REPOSITORY" --json nameWithOwner,defaultBranchRef,visibility,url
BRANCH="$(gh repo view "$REPOSITORY" --json defaultBranchRef --jq '.defaultBranchRef.name')"
gh api --method GET "repos/$REPOSITORY/pages" --jq '{html_url,build_type,status,cname,public,source}'
```

- Если сайта нет и создание разрешено: `gh api --method POST "repos/$REPOSITORY/pages" -f build_type=workflow`.
- Если у существующего сайта `legacy` и владелец согласовал переход на Actions: `gh api --method PUT "repos/$REPOSITORY/pages" -f build_type=workflow`.
- Если `build_type=workflow` уже настроен — оставить как есть. Не менять `cname`, HTTPS и видимость; не заменять существующий сайт другого проекта.
- В настройках окружения `github-pages` ограничьте deployments основной веткой (branch protection / environment rule).

### Запуск и контроль

```bash
REQUEST_ID="site-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
gh workflow run pages.yml --repo "$REPOSITORY" --ref "$BRANCH" --raw-field "request_id=$REQUEST_ID"
gh run list --repo "$REPOSITORY" --workflow pages.yml --event workflow_dispatch --branch "$BRANCH" --limit 50 \
  --json databaseId,displayTitle
# найти запуск с displayTitle = "Pages · $REQUEST_ID", затем:
gh run view "$RUN_ID" --repo "$REPOSITORY" --json url,displayTitle,headBranch,headSha,status
gh run watch "$RUN_ID" --repo "$REPOSITORY" --exit-status
gh run view "$RUN_ID" --repo "$REPOSITORY" --json url,conclusion,headSha,jobs
```

Workflow `pages.yml`:

- `on.workflow_dispatch` с `request_id`, а также `push` по путям сайта/книги/руководств/бренда/упаковки только для основной ветки (`github.ref == refs/heads/<default_branch>`).
- `permissions` верхнего уровня — `contents: read`; задача `build` — `contents: read`, `pages: read`; задача `deploy` (environment `github-pages`) — только `pages: write`, `id-token: write`; `smoke` — `contents: read`.
- Действия закреплены по полным SHA версий: checkout v7.0.1, setup-node v7.2.0, configure-pages v6.0.0, upload-pages-artifact v5.0.1, deploy-pages v5.0.1.
- `build` проверяет наличие `gh` и `--slurp`, берёт `origin`/`base_path` из `configure-pages`, нормализует base и сверяет с `base_url`, устанавливает mdBook, выполняет `ci → check → test → build → verify → test:e2e (на собранной production-статике) → verify:production`, затем выгружает **только** `site/dist/`. `GH_TOKEN` передаётся только шагу `build`, браузерные тесты идут без него.
- `deploy` публикует артефакт из того же запуска; `smoke` анонимно проверяет HTTPS-маршруты, 404, содержимое книги, поисковый индекс и (если файлы опубликованы) скачивает каждый доступный файл, сверяя имя, размер и SHA-256 с HTML.
- `site-check.yml` запускается на `pull_request` и `workflow_dispatch` с `contents: read`, без секретов и деплоя; проверяет обе базы `/briskmic/` и `/`, все три движка и сценарии удаления/паузы/защиты от фикстур.

### Выпуск следующей версии

1. Соберите пакеты из одного исходного состояния с `Cargo.lock`: `packaging/linux/build-packages.sh` (см. `packaging/linux/README.md`). Не перезаписывайте исторические файлы в `dist/`.
2. Опубликуйте **стабильный** GitHub Release с тегом `vX.Y.Z` (или `X.Y.Z`) и приложите файлы с именами:
   - `briskmic-X.Y.Z-1-x86_64.pkg.tar.zst`
   - `briskmic-X.Y.Z-1_amd64.deb`
   - `briskmic-X.Y.Z-1.x86_64.rpm`
   - `briskmic-X.Y.Z-x86_64.AppImage`
   Заметки — по шаблону из `WEBSITE-IMPLEMENTATION.md` §9.2 (сначала «Перед обновлением», затем «Добавлено/Изменено/Исправлено/Известные ограничения»). Продублируйте текст заметок на русском и английском языках в разделах `**Русский**` и `**English**`. Не добавляйте `debug`, `unsigned`, `src.rpm`, архивы и посторонние файлы. Digest (`sha256:...`) задаёт GitHub; при его отсутствии приложите `SHA256SUMS`.
3. Запустите `pages.yml` через `gh` (см. выше). Проверьте, что задачи `build`, `deploy`, `smoke` не пропущены, и откройте публичный URL без авторизации.
4. Для изменения только заметок/исправления опечатки или отзыва файла повторите запуск `pages.yml` после правки релиза; плановый ежедневный запуск можно добавить в `pages.yml` при необходимости.
5. Android-клиент: в `config/distribution.json → android` указан подтверждённый подписанный APK из `v0.1.0` (`status: available`, `verified: true`, HTTPS `url`, `source`). Валидатор отклоняет `debug`/`unsigned`/`test` в URL или источнике; при `downloadsPaused` ссылка на APK автоматически скрывается. Для новой версии обновляйте URL только после публикации подписанного APK в GitHub Release.

### Откат и восстановление

1. Найдите последний успешный запуск `pages.yml` и его `headSha`.
2. Если проблема в файле выпуска — сначала закройте/исправьте ресурс у источника (GitHub Release) или включите `downloadsPaused: true` и пересоберите справочную версию; не ждите истечения кеша.
3. Если проблема в коде сайта/книги — внесите обычное обратное изменение в основную ветку (не переписывайте историю), соберите с актуальным состоянием релизов, запустите `pages.yml` через `gh`, проверьте через `smoke`.
4. Зафиксируйте причину, затронутые версии, время восстановления и повторную проверку. Откат сайта не откатывает установленные приложения и не является инструкцией по понижению версии.

## Книга mdBook

- Исходники: `docs/book/book.toml`, `docs/book/src/SUMMARY.md` и 25 глав, `docs/book/theme/` (`index.hbs`, `briskmic.css`, `search.js`). При сборке книга копируется в `site/.generated/book/`, исходники не изменяются.
- Штатный поиск Elasticlunr отключён (`[output.html.search] enable = false`), потому что проверенная версия пропускает кириллицу. Локальный индекс `docs/search-index.json` генерируется из собранных страниц и загружается только при открытии поиска; алгоритм и порог описаны в `WEBSITE-IMPLEMENTATION.md` §10.7, проверяется тестами `search.spec.ts` (включая «микрофон», «модем», «диагностика», «PipeWire», «AppImage», «ADB», регистр, `ё`, дефис, префикс, ошибку загрузки, Escape и возврат фокуса).
- В каждой главе автоматически добавляется нижняя навигация «К загрузкам» (для глав форматов — на свой якорь `#arch/#deb/#rpm/#appimage`), «На сайт briskmic», «Оглавление»; в шапке также есть «К загрузкам» и «На сайт briskmic». Номер редакции и строка «Проверено для briskmic …» видны под содержимым каждой главы.
- Плейсхолдеры вида `{{pkg.deb.install_block}}`, `{{pkg.deb.sha256}}`, `{{release_status}}`, `{{android_status_block}}`, `{{compat_checks_table}}` подставляет `site/scripts/lib/book.ts` из единого снимка и `config/compatibility.json`. При недоступном формате вместо команд выводится объяснение; при `downloadsPaused` — сообщение о приостановке. Неизвестный токен останавливает сборку. Полный список токенов — в `buildBookTokens` (`site/scripts/lib/book.ts`).
- Внутренние ссылки между главами пишутся относительно исходной главы с расширением `.md`; ссылки на сайт (загрузки, журнал, главная) — через `{{base}}`.
- Тема использует палитру briskmic, системные шрифты, русские подписи кнопок, светлую/тёмную тему (`light`/`coal`), без-JS доступ к оглавлению через `toc.html` и штатный `print.html` с `noindex`.
- Чтобы обновить редакцию руководства: измените текст, затем `guideEdition`/`guideDate` (и при необходимости `verifiedAppVersion`) в `site/config/compatibility.json`; проверьте `npm --prefix site run check` и маршруты книги тестами.

## Локализация

Ключи интерфейса лежат в `site/src/lib/i18n.ts` (`MESSAGES.ru`, `MESSAGES.en`, `ACTIVE_LOCALES = ['ru']`, `SHOW_LANGUAGE_SWITCH = false`). Английская книга может быть добавлена отдельной сборкой после перевода; до этого переключатель языка скрыт. В книге язык задан `language = "ru"`.

## Ресурсы, доказательства и приёмка

- [DESIGN.md](DESIGN.md) — детализация WEB-1–WEB-5, текстовые макеты 390/1366, клавиатура, темы, уменьшенное движение, краевые случаи, движение звука, маршруты для `/` и `/briskmic/`, структура `Catalog` и правила версий.
- [ASSETS.md](ASSETS.md) — реестр знаков, логотипов, шрифтов, лицензий/условий, дат получения, преобразований и размеров.
- [CONTENT-MAP.md](CONTENT-MAP.md) — редакторская таблица «раздел руководства → глава → источник → проверенная версия».
- [ACCEPTANCE.md](ACCEPTANCE.md) — матрица A01–A24, окружение, команды, ссылки на доказательства и точные внешние условия для незакрытых строк.
- `site/evidence/` — обезличенные скриншоты и логи (вне `site/dist/`).

## Текущее состояние и что остаётся внешним

1. Репозиторий `leocallidus/briskmic` публичный, ветка `main`, Pages настроен через `build_type=workflow`; сайт и книга развёрнуты и проверены анонимно.
2. Release `v0.1.0` создан workflow `release.yml`: 4 пакета Linux, подписанный APK (`CN=briskmic`, сертификат SHA-256 `31a2ff5b…`) и `SHA256SUMS`.
3. Для следующей версии: поднять версию в `Cargo.toml`, добавить `.github/release-notes/v<версия>.md` с русским и английским текстом, запустить `release.yml`, обновить URL Android в `config/distribution.json` и выполнить `pages.yml` (или дождаться push-запуска).
4. Программа лично проверена владельцем и полностью функционирует; автоматические проверки и контейнерные тесты подтверждают сборку, установку и запуск.
5. Ключ подписи Android хранится вне репозитория (`~/.config/briskmic/release.keystore`) и в секретах GitHub Actions; пароль и keystore в Git не попадают.

Локальный preview на `http://127.0.0.1:4173/briskmic/` — только локальная копия; публичная версия находится на `https://leocallidus.github.io/briskmic/`.

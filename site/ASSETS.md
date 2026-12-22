# Реестр ресурсов сайта briskmic

Дата сверки: **22 декабря 2026**. Все перечисленные файлы лежат локально в `site/public/` или `docs/book/theme/`; сайт и книга не загружают изображения, шрифты, стили или скрипты со сторонних доменов при открытии страниц.

## Знак briskmic

| Файл | Источник | Условия | Размер | Преобразования |
| --- | --- | --- | ---: | --- |
| `assets/brand/briskmic.svg` → `site/public/brand/briskmic.svg` | Утверждённый знак № 02 «Петля b» из `assets/brand/` проекта (решение зафиксировано в `docs/work-docs/logos/README.md`; в публичный каталог сам документ не входит) | Собственный знак проекта; цвета `#020526` и `#3BFB9A` сохранены | 707 Б | Без изменений, скопирован в `public/brand/` |
| `assets/brand/briskmic-{16,24,32,48,64,128,256,512}.png` → выборочно `public/brand/briskmic-{16,32,64,128,256}.png` | Тот же утверждённый знак проекта | Собственный знак проекта | 565–19 381 Б | Без изменений; используются для favicon, apple-touch-icon и OG-изображения. Пропорции сохранены |

В интерфейсе название пишется строчными: **briskmic**. В шапке и подвале знак сопровождается текстовой подписью; декоративные копии имеют `alt=""`, чтобы диктор не дублировал название. В книге используется тот же знак через локальные ресурсы mdBook/браузера (`favicon.svg` из темы mdBook заменяется проектом только при необходимости; внешние ссылки отсутствуют).

## Логотипы дистрибутивов и форматов

| Файл в `site/public/logos/` | Проект и оригинал | Условия использования (проверено 22.12.2026) | Размер | Преобразования |
| --- | --- | --- | ---: | --- |
| `arch.svg` | Arch Linux. Страница: https://archlinux.org/art/ ; оригинал: https://archlinux.org/static/logos/archlinux-logo-dark-scalable.svg | Официальная страница Artwork/Trademark; знак используется только для указания формата пакета `.pkg.tar.zst` для Arch Linux, без заявления об одобрении | 3 223 Б | Inkscape: экспортирована только группа `path2518` (знак без словесного логотипа), цвета `#1793d1` сохранены; SVG проверен на отсутствие скриптов и внешних ссылок |
| `debian.svg` | Debian. Страница: https://www.debian.org/logos/ ; оригинал: https://www.debian.org/logos/openlogo.svg | Официальная страница логотипов Debian (Open Use Logo / trademark); используется для указания формата `.deb`, без заявления об одобрении | 9 919 Б | Без изменений; на нейтральной светлой подложке `#f5f7f9` |
| `ubuntu.svg` | Ubuntu. Страница: https://design.ubuntu.com/brand ; оригинал: https://assets.ubuntu.com/v1/ff6a9a38-ubuntu-logo-2022.svg | Официальные brand guidelines Canonical. Ubuntu и Canonical — товарные знаки Canonical Ltd.; знак используется для указания формата `.deb` для Ubuntu, без заявления об одобрении | 5 510 Б | Изменён только `viewBox` на `0 118 233.93118 246`, чтобы оставить оранжевый квадрат со знаком Circle of Friends без словесной части; цвета и пропорции знака сохранены |
| `fedora.png` | Fedora. Страницы: https://docs.fedoraproject.org/en-US/project/brand/ и https://fedoraproject.org/wiki/Logo ; оригинал: https://docs.fedoraproject.org/en-US/project/_images/logo/fedora_default-horizontal.png | Официальные Fedora Brand Guidelines / Logo Usage Guidelines; используется для указания формата `.rpm` для Fedora, без заявления об одобрении | 9 365 Б | Обрезаны прозрачные поля; выделена квадратная часть со знаком (245×245 px из горизонтального оригинала); уменьшено до 128×128 PNG (LANCZOS), цвета сохранены |
| `appimage.svg` | Собственная пиктограмма переносимого файла, созданная для briskmic 22.12.2026 | Подготовлена для проекта; **не является** официальным логотипом AppImage. Формат `.AppImage` описан на https://appimage.org/ | 593 Б | Самостоятельный SVG: тёмная карточка, мятная стрелка «файл/загрузка»; скриптов и внешних ссылок нет |

Все растровые и векторные знаки показываются через `<img>` внутри нейтральной подложки `.logo-plate` (`#f5f7f9`, рамка `#dce3e8`), что обеспечивает читаемый контраст в светлой и тёмной темах. Текстовая подпись формата и дистрибутива всегда выводится рядом обычным HTML — знак не заменяет подпись и не является единственным носителем информации. Логотипы не создают впечатления, что дистрибутив выпускает briskmic или рекомендует его.

Проверка SVG: в `arch.svg`, `debian.svg`, `ubuntu.svg`, `appimage.svg` нет `<script>`, inline-обработчиков, внешних `href`, `@import` и `url(http...)`; это проверяется в `site/scripts/lib/verify.ts` и `site/scripts/check.ts`.

## Графика интерфейса

| Ресурс | Происхождение | Примечание |
| --- | --- | --- |
| Схема направлений звука (`RouteScene.astro`, inline SVG) | Нарисована для briskmic как векторная схема «телефон Android ↔ компьютер Linux» | Не является скриншотом реального устройства; подписи `briskmic Microphone` / `briskmic Speakers` выведены обычным HTML, декоративные части скрыты от диктора (`aria-hidden`) |
| Иконки интерфейса (стрелки, тема, поиск, предупреждения) | Встроенные inline SVG проекта | Без сторонних библиотек и шрифтовых иконок |
| Скриншоты в `site/evidence/screenshots/` | Сняты Playwright 1.66.1 с локальной fixture-сборки 22.12.2026 | Содержат только синтетические данные и пометку «Демонстрационные данные»; вне `site/dist/` |

## Шрифты

- Сайт: системный стек без загрузки веб-шрифтов — `-apple-system, BlinkMacSystemFont, "Segoe UI", "Noto Sans", "DejaVu Sans", "Liberation Sans", Roboto, Ubuntu, Cantarell, "Helvetica Neue", Arial, sans-serif`; моноширинный стек — `ui-monospace, "JetBrains Mono", "Cascadia Mono", "DejaVu Sans Mono", "Liberation Mono", Menlo, Consolas, monospace` с `font-variant-numeric: tabular-nums` и `font-feature-settings: "zero" 1` для сумм и имён файлов.
- Книга: те же системные стеки подключены в `docs/book/theme/briskmic.css` поверх штатных стилей mdBook 0.5.4; веб-шрифты не запрашиваются. mdBook поставляется со своими локальными файлами темы (лицензия и происхождение — в самом дистрибутиве mdBook v0.5.4, архив сверен по SHA-256 `3f28de05…` в `site/tools.lock.json`), внешние CDN не используются.

## Сторонние инструменты и зависимости

Происхождение npm-пакетов фиксируется `site/package-lock.json` (реестр npm); mdBook и Playwright — `site/tools.lock.json` и установленные браузеры Playwright. Для локальной проверки упаковки Linux использовались `makepkg`/`fakeroot`, `dpkg-deb`, `rpmbuild` в контейнере Fedora 44, `appimagetool`, `zig 0.14.1` и `cargo-zigbuild 0.25.1` (SHA-256 закреплены в `packaging/linux/build-compatible-binary.sh`). Эти инструменты не входят в `site/dist/`.

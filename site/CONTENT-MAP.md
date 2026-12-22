# Редакторская таблица соответствия книги

Версия сверки: **22 декабря 2026**. Источники поведения: `docs/USER-GUIDE.md` (RU), `docs/USER-GUIDE-EN.md` (EN), `apps/desktop/src/i18n.rs`, `apps/android/app/src/main/res/values/strings.xml`, `apps/android/app/build.gradle.kts`, `Cargo.toml`, `packaging/linux/`. Проверенная версия приложений: **0.1.0** (`Cargo.toml`, Android `versionName 0.1.0`); редакция руководства: **1.0** (`site/config/compatibility.json`).

Пометка «сверено» означает, что текст главы сверен с перечисленными исходниками/руководствами. Физические испытания на телефоне и акустике не проводились (см. `ACCEPTANCE.md`), поэтому главы не утверждают, что сценарий проверен на устройстве.

| Раздел руководства / источник | Глава книги | Источник поведения и формулировок | Статус на 0.1.0 |
| --- | --- | --- | --- |
| USER-GUIDE «Что делает briskmic» | `overview.md` | USER-GUIDE §«Что делает briskmic»; имена устройств и параметры 48 кГц / моно / стерео | сверено |
| USER-GUIDE «Платформы и текущий статус выпуска», PRD §совместимость | `requirements.md` | USER-GUIDE; `compatibility.json`; `Cargo.toml`; Android `minSdk 29`, `abiFilters arm64-v8a`; `ldd` пакета (glibc, libgcc, libpipewire) | сверено; физические стенды не проверялись |
| USER-GUIDE «Три способа связи», «Подключение и доверие» | `quick-start.md` | USER-GUIDE; `pair`/`mic` строки `i18n.rs`; `strings.xml` | сверено |
| Раздел загрузок сайта, §6–§7 задания | `install/choose.md` | `site/src/lib/catalog.ts` (правила имён/сумм); `packaging/linux/`; USER-GUIDE «Установка и пакеты» | сверено; команды проверены в контейнерах для локального кандидата 0.1.0 |
| USER-GUIDE «Установка и пакеты», §8 задания | `install/arch.md` | `packaging/linux/arch/PKGBUILD`, `install.sh`, `.PKGINFO`; локальная проверка Arch-контейнера | сверено; установка/обновление/запуск/удаление проверены в контейнере |
| USER-GUIDE «Установка и пакеты», §8 задания | `install/deb.md` | `packaging/linux/deb/control.in`, `build-deb.sh`; контейнеры Debian 13 и Ubuntu 24.04 | сверено; проверено в обоих контейнерах |
| USER-GUIDE «Установка и пакеты», §8 задания | `install/rpm.md` | `packaging/linux/rpm/briskmic.spec`, `build-rpm.sh`; контейнер Fedora 44 | сверено; проверено в Fedora 44 |
| USER-GUIDE «Установка и пакеты», §8 задания | `install/appimage.md` | `packaging/linux/appimage/build-appimage.sh`, `AppRun`; контейнер Ubuntu без FUSE + хост с FUSE | сверено; FUSE-отказ и `APPIMAGE_EXTRACT_AND_RUN=1` проверены |
| USER-GUIDE «Платформы и текущий статус выпуска»; Android-ограничения | `install/android.md` | USER-GUIDE; `strings.xml`; `apps/android/app/build.gradle.kts`; `config/distribution.json` (статус `available`), Release `v0.1.0` | сверено; опубликован подписанный APK `briskmic-0.1.0.apk`, физическая установка на телефон не проверялась |
| USER-GUIDE «Подключение и доверие» | `connect/pair.md` | USER-GUIDE; `i18n.rs` (`conn.*`, `notice.pair.*`, `status.*`); `strings.xml` (`code_label`, `trusted_pair_note`, `st_forget` и др.) | сверено |
| USER-GUIDE «Три способа связи» (Wi-Fi), Android 17 | `connect/wifi.md` | USER-GUIDE; `i18n.rs` (`conn.hint_wifi`, `conn.manual_hint`, `conn.searching`, `conn.not_found`); `strings.xml` (`find_computer`, `wifi_address_label`) | сверено |
| USER-GUIDE «USB без отладки: порядок действий» | `connect/usb-network.md` | USER-GUIDE; `i18n.rs` (`conn.*`, `notice`-строки); предупреждение о мобильном трафике сохранено дословно по смыслу | сверено; физический USB-модем не проверялся |
| USER-GUIDE «Три способа связи» (ADB), «Найти adb» | `connect/adb.md` | USER-GUIDE; `i18n.rs` (`set.adb_find`, `set.adb_found`, `set.adb_not_found`, `conn.state_*`) | сверено |
| USER-GUIDE «Обрыв связи и восстановление» | `connect/reconnect.md` | USER-GUIDE (30 с, интервалы 1/2/4/8 с, «Повторить сейчас»); `i18n.rs` (`notice.link.*`) | сверено |
| USER-GUIDE «Выбор устройств и управление звуком», «Проверки звука» | `use/microphone.md` | USER-GUIDE; `i18n.rs` (`mic.*`, `controls.gain`, `controls.peak_limit`, `notice.audio.*`) | сверено |
| USER-GUIDE «Выбор устройств и управление звуком» (OBS/браузер/звонок) | `use/calls.md` | USER-GUIDE; `i18n.rs` (`route.*`, `controls.test_mic`); документация OBS не копировалась | сверено |
| USER-GUIDE «Выбор устройств и управление звуком» (колонки) | `use/speakers.md` | USER-GUIDE; `i18n.rs` (`spk.*`, `status.connected_spk_*`, `notice.audio_held`) | сверено |
| USER-GUIDE «Проверки звука» | `use/checks.md` | USER-GUIDE (5 с, 480 000 байт, 30 с, 440/660 Гц, −24 dBFS); `i18n.rs` (`probe.*`, `controls.*`, `notice.test_*`) | сверено |
| USER-GUIDE «Сохранённые пары (профили)», «Переход с P0/P1» | `use/profiles.md` | USER-GUIDE (16 записей, 48 символов, слоты, миграция); `i18n.rs` (`notice.pair.*`, `notice.storage_*`, `set.*`) | сверено; миграция на реальных устройствах не проверялась |
| USER-GUIDE «Интерфейс, справка и настройки», «Глобальные сочетания», «Язык, виды и доступность» | `use/settings.md` | USER-GUIDE; `i18n.rs` (`set.*`, `shortcut.*`, `theme.*`, `lang.*`, `layout.*`, `dlg.close_title` и др.) | сверено |
| USER-GUIDE «Сохранение сводок, история и сравнение A/B» | `use/history.md` | USER-GUIDE (100 записей, 32 КиБ, 4 МиБ, A/B, «—»); `i18n.rs` (`stats.*`, `history.*`) | сверено |
| USER-GUIDE «Диагностика и приватность» | `support/privacy.md` | USER-GUIDE; `i18n.rs` (`dlg.save_report`, `dlg.export_*`, `set.about_note`) | сверено |
| USER-GUIDE «Если что-то не работает», §10.5 задания | `support/troubleshooting.md` | USER-GUIDE; `i18n.rs` (`notice.*`); якоря `#package`, `#pc-not-found`, `#usb-network`, `#adb`, `#silence`, `#player-output`, `#tray-audio`, `#after-reconnect`, `#history-dash` | сверено |
| USER-GUIDE «Удаление», §9.2 задания | `support/update.md` | USER-GUIDE; `packaging/linux/uninstall.sh`, `README.md`; `i18n.rs` (`dlg.stop_and_exit`, `set.close_to_tray`) | сверено |
| USER-GUIDE «Известные ограничения», глоссарий | `support/faq.md` | USER-GUIDE; `i18n.rs`; словарь составлен редакторски | сверено |

## Что сознательно не переносилось в книгу

Внутренние отчёты P0/P1/P2, пути рабочей станции, имена тестовых прогонов, локальные артефакты `dist/`, debug/unsigned-сборки Android, неподтверждённые системы и плановые метрики задержки. При обновлении `docs/USER-GUIDE.md` или строк интерфейса проверяйте затронутые строки таблицы и запускайте `npm --prefix site run check` и e2e-тесты.

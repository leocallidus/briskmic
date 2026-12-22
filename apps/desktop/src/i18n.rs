//! Typed stable-key catalog for the desktop UI, tray, notices and accessible
//! labels. System device names and protocol identifiers are intentionally not
//! translated and live outside this catalog.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ru,
    En,
}
impl Lang {
    #[allow(dead_code)]
    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }
}

macro_rules! catalog {
    ($( $key:literal => { $ru:literal, $en:literal $(,)? } ),* $(,)?) => {
        pub fn tr(lang: Lang, key: &str) -> Option<&'static str> {
            match key {
                $( $key => Some(match lang { Lang::Ru => $ru, Lang::En => $en }), )*
                _ => None,
            }
        }
        #[cfg(test)]
        pub fn all_pairs() -> &'static [(&'static str, &'static str, &'static str)] {
            &[ $( ($key, $ru, $en) ),* ]
        }
    };
}

catalog! {
    "app.version" => { "briskmic 0.1.0 · BM1", "briskmic 0.1.0 · BM1" },
    "nav.settings" => { "Настройки", "Settings" },
    "nav.to_tray" => { "В трей", "Minimize to tray" },
    "nav.to_tray_hint" => { "Свернуть окно в системный трей", "Minimize the window to the system tray" },
    "nav.disconnect" => { "Отключиться", "Disconnect" },
    "nav.cancel" => { "Отмена", "Cancel" },
    "nav.close" => { "Закрыть", "Close" },
    "nav.ok" => { "Готово", "Done" },
    "nav.apply" => { "Применить", "Apply" },
    "nav.reset" => { "Сброс", "Reset" },
    "nav.refresh" => { "Обновить", "Refresh" },
    "nav.details" => { "Подробнее", "Details" },
    "nav.open_settings" => { "Открыть настройки", "Open settings" },
    "status.connecting" => { "Подключение", "Connecting" },
    "status.pairing" => { "Подготовка пары", "Preparing pairing" },
    "status.pairing_confirm" => { "Подтвердите пару на ПК", "Confirm the pair on the PC" },
    "status.recovering" => { "Восстанавливаем связь", "Restoring connection" },
    "status.held" => { "Сеанс завершён", "Session ended" },
    "status.failed" => { "Ошибка подключения", "Connection error" },
    "status.waiting" => { "Ожидание", "Waiting" },
    "link.ready" => { "Подключено · звук выключен", "Connected · audio off" },
    "status.testing_mic" => { "Проверка микрофона", "Microphone check" },
    "status.testing_spk" => { "Тест каналов L / R", "L / R channel test" },
    "status.waiting_source" => { "Ждём звук из плеера", "Waiting for player audio" },
    "status.preparing" => { "Подготавливаем звук", "Preparing audio" },
    "status.live_mic" => { "Идёт передача голоса", "Voice is being sent" },
    "status.live_spk" => { "Звук на телефоне", "Playing on phone" },
    "status.muted" => { "Микрофон выключен", "Microphone muted" },
    "status.paused" => { "Воспроизведение на паузе", "Playback paused" },
    "status.stopping" => { "Звук выключен", "Audio stopped" },
    "status.review" => { "Проба готова", "Check ready" },
    "status.offline" => { "Нет соединения", "Not connected" },
    "status.listening" => { "Ожидаем телефон", "Waiting for phone" },
    "status.connected_mic_on" => { "Микрофон передаёт", "Microphone sending" },
    "status.connected_mic_muted" => { "Микрофон выключен", "Microphone muted" },
    "status.connected_spk_on" => { "Колонки играют", "Speakers playing" },
    "status.connected_spk_paused" => { "Колонки на паузе", "Speakers paused" },
    "mode.mic" => { "Микрофон", "Microphone" },
    "mode.speakers" => { "Колонки", "Speakers" },
    "route.input" => { "Вход в приложении", "Input in app" },
    "route.output" => { "Выход в плеере", "Output in player" },
    "route.copy_hint" => { "Скопировать название", "Copy name" },
    "mic.request" => { "Запросить включение на телефоне", "Ask to turn on the phone microphone" },
    "mic.mute" => { "Выключить микрофон", "Mute microphone" },
    "mic.pending" => { "На ПК тишина · ждём телефон", "Silent on PC · waiting for phone" },
    "mic.muted" => { "Микрофон выключен", "Microphone muted" },
    "mic.enable" => { "Включить микрофон", "Turn on microphone" },
    "mic.start_check" => { "Начать проверку", "Start check" },
    "mic.phone_input" => { "Вход телефона", "Phone input" },
    "mic.on_pc" => { "На ПК", "On PC" },
    "mic.ask_phone" => { "Запросить включение на телефоне", "Ask to turn on the phone microphone" },
    "spk.wait" => { "Выберите briskmic Speakers в плеере", "Select briskmic Speakers in your player" },
    "spk.paused" => { "Воспроизведение приостановлено", "Playback paused" },
    "spk.continue" => { "Продолжить", "Resume playback" },
    "spk.pause" => { "Пауза", "Pause" },
    "spk.play_on_phone" => { "Вывести на телефон", "Play on phone" },
    "spk.ask_pc" => { "Запросить звук с ПК", "Ask the PC for audio" },
    "duplex.add_mic" => { "Добавить микрофон", "Add microphone" },
    "duplex.add_speakers" => { "Добавить колонки", "Add speakers" },
    "duplex.wired_only" => { "Для двух направлений подключите проверенные проводные наушники", "Connect supported wired headphones to use both directions" },
    "duplex.route_changed" => { "Выход изменился. Звук остановлен. Проверьте маршрут", "Output changed. Audio stopped. Check the audio route" },
    "duplex.keep_single" => { "Оставить как есть", "Keep as is" },
    "shortcut.busy" => { "Сочетание занято. Выберите другое", "Shortcut in use. Choose another" },
    "device.repair" => { "Восстановить аудиоустройства", "Repair audio devices" },
    "delay.app" => { "Между приложениями", "Between apps" },
    "diagnostics.unavailable" => { "Нет оценки", "Estimate unavailable" },
    "controls.gain" => { "Усиление", "Gain" },
    "controls.volume" => { "Громкость", "Volume" },
    "controls.test" => { "Проверить", "Check" },
    "controls.test_mic" => { "Проверить микрофон", "Check microphone" },
    "controls.test_spk" => { "Проверить колонки", "Check speakers" },
    "controls.finish_test" => { "Завершить пробу", "Finish check" },
    "controls.cancel_test" => { "Отменить", "Cancel" },
    "controls.delete" => { "Удалить", "Delete" },
    "controls.replay" => { "Прослушать один раз", "Play once" },
    "controls.stopping" => { "Останавливаем…", "Stopping…" },
    "controls.cancel_request" => { "Отменить запрос", "Cancel request" },
    "controls.peak_limit" => { "Ограничение пиков", "Peak limiting" },
    "controls.test_time" => { "{} / 5 с", "{} / 5 s" },
    "controls.choose_output" => { "Выберите выход в плеере", "Select an output in your player" },
    "controls.stop_all" => { "Остановить весь звук", "Stop all audio" },
    "stats.mic" => { "Показатели микрофона", "Microphone metrics" },
    "stats.speakers" => { "Показатели колонок", "Speaker metrics" },
    "stats.current" => { "Сейчас", "Now" },
    "stats.current_short" => { "Текущая", "Current" },
    "stats.average" => { "Средняя", "Average" },
    "stats.loss" => { "Потери", "Loss" },
    "stats.buffer" => { "Буфер", "Buffer" },
    "stats.rtt" => { "RTT", "RTT" },
    "stats.jitter" => { "Джиттер", "Jitter" },
    "stats.graph_collapse" => { "Свернуть график", "Collapse graph" },
    "stats.graph_expand" => { "Развернуть график", "Expand graph" },
    "stats.graph_hint" => { "Между приложениями · 60 с", "Between apps · 60 s" },
    "stats.graph_empty" => { "График появится после синхронизации", "The graph appears after synchronization" },
    "stats.warn" => { "Звук прерывается. Попробуйте профиль «Устойчиво».", "Audio is stuttering. Try the Stable profile." },
    "stats.window" => { "Среднее за {} с · Потеряно {} из {} · Джиттер {} мс", "Mean over {} s · Lost {} of {} · Jitter {} ms" },
    "stats.underruns" => { "Опустошения {}", "Underruns {}" },
    "stats.overruns" => { "Переполнения {}", "Overruns {}" },
    "stats.buffer_note" => { "Буфер показан как фактический / целевой", "Buffer shows actual / target" },
    "stats.diagnostics_extra" => { "Цель буфера: {} мс · Окно: {} с", "Buffer target: {} ms · Window: {} s" },
    "profile.auto" => { "Авто", "Auto" },
    "profile.fast" => { "Быстро", "Low latency" },
    "profile.stable" => { "Устойчиво", "Stable" },
    "probe.title_mic" => { "Проверить микрофон?", "Check the microphone?" },
    "probe.desc_mic" => { "На ПК будет записано до 5 секунд в память. Во время проверки в звонок идёт тишина. Запись хранится только в памяти и удаляется через 30 секунд или после прослушивания. Прослушивание однократное, на физическом выходе ПК.", "Up to 5 seconds will be recorded into PC memory. The virtual input stays silent during the check. The clip is kept only in memory and is erased after 30 seconds or after listening. Playback happens once on a physical PC output." },
    "probe.desc_mic_duplex" => { "Проверка остановит оба текущих направления и оставит оба устройства в тишине. Микрофон и колонки не возобновятся автоматически.", "The check stops both current directions and keeps both devices silent. Microphone and speakers will not resume automatically." },
    "probe.desc_spk" => { "Будут по очереди отправлены короткие тоны в левый и правый канал. Плеер на время теста отбрасывается. Убедитесь, что звук направлен на briskmic Speakers.", "Short tones are sent to the left and right channel in turn. Player audio is discarded during the test. Make sure audio is routed to briskmic Speakers." },
    "probe.start" => { "Начать проверку", "Start check" },
    "probe.recorded" => { "Записано {} с · пик {} dBFS · {} · выход: {}", "Recorded {} s · peak {} dBFS · {} · output: {}" },
    "probe.no_output" => { "Физический выход не выбран — доступен только результат уровня.", "No physical output selected — only the level result is available." },
    "probe.overload" => { "перегрузка", "overload" },
    "probe.ok" => { "без перегрузки", "no overload" },
    "conn.title_idle" => { "Подключить телефон", "Connect phone" },
    "conn.title_listening_trusted" => { "Ожидаем телефон", "Waiting for phone" },
    "conn.title_enter_code" => { "Введите код на телефоне", "Enter the code on the phone" },
    "conn.title_pairing" => { "Проверяем соединение", "Checking connection" },
    "conn.title_confirm" => { "Разрешить подключение?", "Allow connection?" },
    "conn.title_connecting" => { "Готовим подключение", "Preparing connection" },
    "conn.title_recovering" => { "Восстанавливаем связь", "Restoring connection" },
    "conn.title_held" => { "Сеанс завершён", "Session ended" },
    "conn.hint_idle" => { "Откройте briskmic на Android и выберите тот же способ подключения.", "Open briskmic on Android and choose the same connection method." },
    "conn.hint_confirm" => { "Код совпал. Продолжайте, только если запрос отправили вы.", "The code matches. Continue only if you started this request." },
    "conn.hint_sound_off" => { "Звук включается отдельно после подключения.", "Audio is started separately after connecting." },
    "conn.network" => { "Локальная сеть", "Local network" },
    "conn.wifi_proto" => { "Wi-Fi · QUIC", "Wi-Fi · QUIC" },
    "conn.usb_proto" => { "USB · ADB", "USB · ADB" },
    "conn.trusted" => { "Доверенная пара", "Trusted pair" },
    "conn.code_confirmed" => { "Код подтверждён", "Code confirmed" },
    "conn.in_network" => { "В пределах одной сети", "On the same network" },
    "conn.phone_found" => { "Телефон найден", "Phone found" },
    "conn.waiting_device" => { "Ожидание устройства", "Waiting for device" },
    "conn.hint_wifi" => { "ПК может быть подключён к роутеру кабелем. Для поиска разрешите локальную сеть на Android.", "The PC may use Ethernet to the router. Allow local network access on Android for discovery." },
    "conn.hint_usb" => { "Включайте отладку по USB только для знакомых компьютеров. Wi-Fi работает без отладки.", "Enable USB debugging only for computers you trust. Wi-Fi works without debugging." },
    "conn.peer_device" => { "Устройство: {}", "Device: {}" },
    "conn.interface" => { "Интерфейс сети", "Network interface" },
    "conn.device" => { "Устройство Android", "Android device" },
    "conn.no_network" => { "Нет локальной сети", "No local network" },
    "conn.manual_hint" => { "Для ручного подключения введите на телефоне адрес ПК и порт 47619.", "To connect manually, enter the PC address and port 47619 on the phone." },
    "conn.searching" => { "Поиск…", "Searching…" },
    "conn.not_found" => { "Телефон не найден", "Phone not found" },
    "conn.select_phone" => { "Выберите телефон", "Select phone" },
    "conn.state_device" => { "Отладка по USB разрешена. Выберите USB в приложении на телефоне.", "USB debugging is allowed. Choose USB in the phone app." },
    "conn.state_unauthorized" => { "Разблокируйте телефон и подтвердите доступ этого ПК.", "Unlock the phone and approve this PC." },
    "conn.state_other" => { "Проверьте кабель и отладку по USB, затем обновите список.", "Check the cable and USB debugging, then refresh." },
    "conn.state_none" => { "Подключите телефон кабелем для передачи данных и обновите список.", "Connect a data cable and refresh the list." },
    "conn.connect" => { "Подключиться", "Connect" },
    "conn.get_code" => { "Получить код", "Get code" },
    "conn.confirm_request" => { "Запрос от приложения Android", "Request from the Android app" },
    "conn.confirm_no_mic" => { "Микрофон останется выключенным.", "The microphone will stay off." },
    "conn.allow" => { "Разрешить", "Allow" },
    "conn.decline" => { "Отклонить", "Decline" },
    "conn.code_valid" => { "Код действует ещё {} мин {} с", "Code valid for {} min {} s" },
    "conn.enter_code_hint" => { "Введите все восемь цифр в briskmic на Android.", "Enter all eight digits in briskmic on Android." },
    "conn.press_connect_phone" => { "Нажмите «Подключиться» на Android", "Tap “Connect” on Android" },
    "conn.waiting_answer" => { "Ожидание ответа…", "Waiting for response…" },
    "conn.retry_now" => { "Повторить сейчас", "Retry now" },
    "conn.held_hint" => { "Остановите плеер или подтвердите удаление выхода.", "Stop the player or confirm removing the output." },
    "conn.remove_output" => { "Удалить выход", "Remove output" },
    "conn.cancel" => { "Отменить", "Cancel" },
    "dlg.prefs" => { "Настройки", "Settings" },
    "dlg.export" => { "Диагностика", "Diagnostics" },
    "dlg.close_title" => { "Закрыть briskmic?", "Close briskmic?" },
    "dlg.close_details" => { "Идёт сеанс или звук ещё используется. Можно свернуть, остановить и выйти или отменить.", "A session is active or audio is still in use. You can minimize, stop and exit, or cancel." },
    "dlg.disconnect_title" => { "Отключить телефон?", "Disconnect the phone?" },
    "dlg.disconnect_details" => { "Звук остановится. Для нового запуска потребуется снова выбрать действие на устройстве.", "Audio stops. Starting again requires an action on the device." },
    "dlg.change_title" => { "Сменить направление?", "Change direction?" },
    "dlg.change_details" => { "Текущая передача будет остановлена. Отмена сохранит прежний поток.", "The current stream will stop. Cancel keeps the existing stream." },
    "dlg.forget_title" => { "Забыть телефон?", "Forget the phone?" },
    "dlg.forget_details" => { "Доверие и настройки звука пары будут удалены. Для подключения потребуется новое сопряжение.", "Pair trust and audio settings will be removed. A new pairing will be required." },
    "dlg.minimize_tray" => { "Свернуть в трей", "Minimize to tray" },
    "dlg.exit_plain" => { "Закрыть окно", "Close window" },
    "dlg.player_warning" => { "Плеер ещё использует briskmic Speakers. После удаления выхода звук может переключиться на системные колонки.", "A player still uses briskmic Speakers. Removing the output may make it switch to system speakers." },
    "dlg.save_report" => { "Сохранить диагностику", "Save diagnostics" },
    "dlg.export_preview_hint" => { "Будет сохранён ровно этот текст. Файл не отправляется в сеть.", "Exactly this text will be saved. Nothing is sent over the network." },
    "dlg.export_path" => { "Путь к файлу", "File path" },
    "dlg.export_failed" => { "Не удалось сохранить файл. Проверьте путь и права.", "Could not save the file. Check the path and permissions." },
    "dlg.export_ok" => { "Диагностика сохранена", "Diagnostics saved" },
    "dlg.forget_button" => { "Забыть", "Forget" },
    "dlg.disconnect_button" => { "Отключить", "Disconnect" },
    "dlg.stop_and_exit" => { "Остановить и выйти", "Stop and exit" },
    "dlg.exit" => { "Выйти", "Exit" },
    "dlg.cancel_request" => { "Отменить", "Cancel" },
    "dlg.test_title_mic" => { "Проверить микрофон?", "Check microphone?" },
    "dlg.test_title_spk" => { "Проверить колонки?", "Check speakers?" },
    "dlg.test_confirm" => { "Начать проверку", "Start check" },
    "set.title" => { "Настройки", "Settings" },
    "set.tab.connection" => { "Подключение", "Connection" },
    "set.tab.sound" => { "Звук", "Sound" },
    "set.tab.appearance" => { "Внешний вид", "Appearance" },
    "set.tab.trust" => { "Доверенные устройства", "Trusted devices" },
    "set.tab.about" => { "О приложении", "About" },
    "set.tab.help" => { "Справка", "Help" },
    "set.tab.controls" => { "Управление", "Controls" },
    "set.sound_note" => { "Эти параметры применяются к активной паре и сохраняются для неё.", "These parameters apply to the current pair and are saved for it." },
    "notice.settings.save_failed" => { "Не удалось сохранить настройки. Проверьте права на каталог.", "Could not save settings. Check directory permissions." },
    "set.theme" => { "Тема", "Theme" },
    "theme.system" => { "Системная", "System" },
    "theme.light" => { "Светлая", "Light" },
    "theme.dark" => { "Тёмная", "Dark" },
    "set.reduced_motion" => { "Уменьшить движение", "Reduce motion" },
    "set.adb_label" => { "Путь к adb или команда в PATH", "Path to adb or command in PATH" },
    "set.adb_hint" => { "Для USB Platform Tools должны быть установлены; на Linux путь обычно /usr/bin/adb, на Windows — adb.exe.", "USB requires Platform Tools; on Linux the path is usually /usr/bin/adb, on Windows adb.exe." },
    "set.language" => { "Язык интерфейса", "Interface language" },
    "lang.system" => { "Как в системе", "System default" },
    "lang.ru" => { "Русский", "Русский" },
    "lang.en" => { "English", "English" },
    "set.layout" => { "Вид", "Layout" },
    "layout.standard" => { "Основной", "Standard" },
    "layout.compact" => { "Компактный", "Compact" },
    "layout.diagnostics" => { "Диагностика", "Diagnostics" },
    "set.forget" => { "Забыть телефон", "Forget phone" },
    "set.trust_ok" => { "Телефон этой пары сохранён в защищённом хранилище.", "This pair's phone is saved in secure storage." },
    "set.trust_none" => { "Доверенная пара не сохранена. Сопряжение потребуется заново.", "No trusted pair is saved. Pairing will be required." },
    "set.about_note" => { "Локальная диагностика не отправляется в сеть. Для USB нужны Platform Tools.", "Local diagnostics are never sent over the network. USB requires Platform Tools." },
    "set.save_report" => { "Сохранить диагностику", "Save diagnostics" },
    "set.version" => { "briskmic 0.1.0 · BM1 · {}", "briskmic 0.1.0 · BM1 · {}" },
    "set.shortcuts" => { "Глобальные сочетания", "Global shortcuts" },
    "set.shortcuts_hint" => { "Срабатывает и в других приложениях. Ничего не назначается автоматически; Ctrl+M работает только в окне и только выключает микрофон.", "Works in other apps too. Nothing is assigned automatically; Ctrl+M works only inside the window and only mutes the microphone." },
    "set.shortcuts_enabled" => { "Включить глобальные сочетания", "Enable global shortcuts" },
    "set.shortcuts_reset" => { "Сбросить все", "Reset all" },
    "set.shortcuts_assign" => { "Назначить", "Assign" },
    "set.shortcuts_clear" => { "Очистить", "Clear" },
    "set.shortcuts_capture" => { "Нажмите сочетание… (Escape — отмена)", "Press a shortcut… (Escape to cancel)" },
    "set.shortcuts_none" => { "Не назначено", "Not assigned" },
    "set.shortcuts_disabled_note" => { "Глобальные сочетания выключены", "Global shortcuts are disabled" },
    "set.close_to_tray" => { "Сворачивать в трей при закрытии окна", "Minimize to tray when closing the window" },
    "set.close_to_tray_hint" => { "Включено по умолчанию: закрытие окна оставляет briskmic в трее, звук продолжает работать. Отключите, чтобы закрытие завершало приложение.", "On by default: closing the window keeps briskmic in the tray and audio keeps running. Turn off so closing exits the app." },
    "set.close_to_tray_off" => { "Системный трей недоступен: закрытие окна завершит приложение.", "System tray is unavailable: closing the window will exit the app." },
    "set.adb_find" => { "Найти adb", "Find adb" },
    "set.adb_found" => { "adb найден: {}", "adb found: {}" },
    "set.adb_not_found" => { "adb не найден. Установите Android SDK Platform Tools или укажите путь вручную.", "adb not found. Install Android SDK Platform Tools or enter the path manually." },
    "set.about_desc" => { "briskmic связывает телефон Android и компьютер для передачи звука в обе стороны по Wi-Fi или USB. Звук идёт напрямую между устройствами, без облака и обязательного интернета; голос не записывается.", "briskmic connects an Android phone and a computer for two-way audio over Wi-Fi or USB. Audio goes directly between the devices, with no cloud or mandatory internet; voice is not recorded." },
    "set.about_components_title" => { "Компоненты", "Components" },
    "set.about_components" => { "Desktop: Rust, egui, QUIC/TLS, PipeWire (Linux) / Windows audio\nAndroid: Kotlin, Jetpack Compose\nПротокол BM1: SPAKE2, QUIC/TLS, PCM 48 кГц\nТрей: системный трей рабочего стола", "Desktop: Rust, egui, QUIC/TLS, PipeWire (Linux) / Windows audio\nAndroid: Kotlin, Jetpack Compose\nBM1 protocol: SPAKE2, QUIC/TLS, PCM 48 kHz\nTray: desktop system tray" },
    "set.about_author_title" => { "Автор", "Author" },
    "set.about_created" => { "Год создания: 2026", "Created: 2026" },
    "set.about_service" => { "Обслуживание", "Maintenance" },
    "help.usage_title" => { "Базовое использование", "Basic usage" },
    "help.usage" => { "1. Подключите телефон к той же сети Wi-Fi или кабелем и откройте briskmic на обоих устройствах.\n2. Выберите одинаковый способ связи: Wi-Fi, USB с отладкой или USB без отладки.\n3. Нажмите «Получить код» на ПК, введите код на телефоне и подтвердите пару.\n4. Включите нужное направление. В плеере выберите briskmic Speakers, а в программе звонка — briskmic Microphone.", "1. Connect the phone to the same Wi-Fi network or with a cable and open briskmic on both devices.\n2. Choose the same connection method: Wi-Fi, USB with debugging or USB without debugging.\n3. Press “Get code” on the PC, enter the code on the phone and confirm the pair.\n4. Start the direction you need. Select briskmic Speakers in your player and briskmic Microphone in your calling app." },
    "help.problems_title" => { "Типичные проблемы", "Common problems" },
    "help.problem_connect_title" => { "Не удаётся подключиться", "Cannot connect" },
    "help.problem_connect" => { "Проверьте, что оба устройства в одной сети или кабель данных подключён. На Android 17 разрешите доступ к локальной сети. Для режима с отладкой установите Platform Tools, включите отладку по USB и подтвердите RSA. Код действует две минуты — при истечении получите новый.", "Check that both devices are on the same network or that a data cable is connected. On Android 17 allow local network access. For debugging mode install Platform Tools, enable USB debugging and approve RSA. The code is valid for two minutes; generate a new one after it expires." },
    "help.problem_vpn_title" => { "VPN или лишние сети", "VPN or extra networks" },
    "help.problem_vpn" => { "Отключите VPN или лишний кабель: briskmic использует только локальную сеть или проверенный USB-адаптер и не обходит другие маршруты.", "Turn off the VPN or disconnect the extra cable: briskmic uses only the local network or a verified USB adapter and never bypasses other routes." },
    "help.problem_audio_title" => { "Нет звука или он прерывается", "No audio or stuttering" },
    "help.problem_audio" => { "Проверьте выбранное направление и что в системе выбраны briskmic Microphone или briskmic Speakers. При прерываниях выберите профиль «Устойчиво». Для USB без отладки включите USB-модем вручную и разрешите локальную сеть на Android 17.", "Check the selected direction and that the system uses briskmic Microphone or briskmic Speakers. If audio stutters, choose the Stable profile. For USB without debugging enable USB tethering manually and allow local network access on Android 17." },
    "help.problem_tether_title" => { "USB без отладки не находит ПК", "USB without debugging cannot find the PC" },
    "help.problem_tether" => { "Включите USB-модем в настройках Android, проверьте кабель данных, разрешение локальной сети и что ПК запущен в режиме «USB без отладки». Приложение не меняет USB-режим автоматически.", "Enable USB tethering in Android settings, check the data cable, local network permission and that the PC runs “USB without debugging”. The app never changes the USB mode automatically." },
    "help.offline_note" => { "Справка работает без интернета. Интернет приложению не нужен.", "This help works offline. The app needs no internet." },
    "shortcut.mic.mute" => { "Выключить микрофон", "Mute microphone" },
    "shortcut.speakers.pause" => { "Приостановить колонки", "Pause speakers" },
    "shortcut.audio.stop_all" => { "Остановить весь звук", "Stop all audio" },
    "shortcut.window.show" => { "Показать окно", "Show window" },
    "shortcut.status.disabled" => { "Выключено", "Disabled" },
    "shortcut.status.requested" => { "Запрошено", "Requested" },
    "shortcut.status.active" => { "Активно", "Active" },
    "shortcut.status.busy" => { "Занято", "Busy" },
    "shortcut.status.rejected" => { "Отклонено", "Rejected" },
    "shortcut.status.unavailable" => { "Недоступно", "Unavailable" },
    "shortcut.err.empty" => { "Введите сочетание", "Enter a shortcut" },
    "shortcut.err.no_main_key" => { "Нужна основная клавиша", "A main key is required" },
    "shortcut.err.single_key" => { "Одиночные печатные клавиши запрещены", "Single typing keys are not allowed" },
    "shortcut.err.needs_modifier" => { "Нужен Ctrl или Alt", "Ctrl or Alt is required" },
    "shortcut.err.reserved_local" => { "Ctrl+M зарезервирована для окна", "Ctrl+M is reserved for the window" },
    "shortcut.err.reserved_os" => { "Сочетание зарезервировано системой", "Shortcut is reserved by the system" },
    "shortcut.err.unknown" => { "Не удалось прочитать сочетание", "Could not parse the shortcut" },
    "shortcut.err.duplicate" => { "Сочетание занято. Выберите другое", "Shortcut in use. Choose another" },
    "shortcut.err.invalid_action" => { "Неизвестное действие", "Unknown action" },
    "shortcut.err.unavailable" => { "Глобальные сочетания недоступны на этой системе", "Global shortcuts are unavailable on this system" },
    "notice.unknown" => { "Произошла ошибка. Попробуйте повторить действие.", "Something went wrong. Try again." },
    "notice.pair.too_many" => { "Слишком много попыток. Пауза 30 с.", "Too many attempts. Paused for 30 s." },
    "notice.pair.code_invalid" => { "Проверка кода не прошла. Повторите ввод.", "Code verification failed. Try again." },
    "notice.pair.code_expired" => { "Срок кода истёк. Создайте новый код.", "The code expired. Generate a new code." },
    "notice.pair.code_format" => { "Введите восемь цифр с экрана ПК.", "Enter the eight digits shown on the PC." },
    "notice.pair.confirm" => { "Код совпал. Разрешить подключение телефона?", "Code matched. Allow the phone to connect?" },
    "notice.pair.key_changed" => { "Ключ устройства изменился. Требуется новое сопряжение.", "The device key changed. Pair again." },
    "notice.pair.failed" => { "Не удалось проверить пару. Проверьте код или удалите доверие на обоих устройствах.", "Could not verify the pair. Check the code or forget trust on both devices." },
    "notice.pair.confirm_timeout" => { "Подтверждение не получено.", "Confirmation was not received." },
    "notice.pair.second_channel_key_mismatch" => { "Ключ второго канала не совпал.", "The second channel key did not match." },
    "notice.link.recovering" => { "Связь прервалась. Звук остановлен.", "Connection lost. Audio stopped." },
    "notice.link.recovery_expired" => { "Связь потеряна. Повторите подключение.", "Connection lost. Reconnect manually." },
    "notice.link.timeout" => { "Истекло время подключения.", "Connection timed out." },
    "notice.link.error" => { "Ошибка соединения. Проверьте подключение.", "Connection error. Check the link." },
    "notice.link.closed" => { "Канал закрыт.", "Channel closed." },
    "notice.link.listener_missing" => { "Слушатель соединения недоступен.", "Connection listener unavailable." },
    "notice.audio.held" => { "Плеер ещё использует briskmic Speakers. Выход остаётся в тишине.", "A player still uses briskmic Speakers. The output stays silent." },
    "notice.audio.stopping.confirm" => { "Звук выключен. Ждём подтверждения.", "Audio is off. Waiting for confirmation." },
    "notice.audio.stopping.release" => { "Звук выключен. Ждём освобождения ресурса.", "Audio is off. Waiting for the resource to be released." },
    "notice.audio.waiting_phone" => { "Подтвердите запуск на телефоне.", "Confirm the start on the phone." },
    "notice.audio.waiting_pc" => { "Ждём подтверждения ПК.", "Waiting for PC confirmation." },
    "notice.audio.confirm_launch" => { "Подтвердите запуск.", "Confirm the start." },
    "notice.audio.phone_requests" => { "Телефон запрашивает звук с ПК.", "The phone is requesting audio from the PC." },
    "notice.audio.fault" => { "Звук остановлен из-за ошибки.", "Audio stopped due to an error." },
    "notice.audio.prepare_timeout" => { "Подготовка звука не завершилась вовремя.", "Audio preparation timed out." },
    "notice.audio.request_timeout" => { "Запрос запуска истёк. Повторите действие.", "The start request expired. Try again." },
    "notice.audio.cancelled" => { "Запуск отменён.", "Start cancelled." },
    "notice.test.confirm_phone" => { "Подтвердите проверку микрофона на телефоне.", "Confirm the microphone check on the phone." },
    "notice.test.stop_all_first" => { "Сначала остановите звук: проба не создаёт третий поток.", "Stop audio first: a check never creates a third stream." },
    "notice.speakers.phone_requests" => { "Телефон запрашивает звук с ПК.", "The phone is requesting audio from the PC." },
    "notice.speakers.confirm_phone" => { "Подтвердите колонки на телефоне.", "Confirm speakers on the phone." },
    "notice.duplex.wait_phone" => { "Подтвердите добавление направления на телефоне.", "Confirm adding the direction on the phone." },
    "notice.duplex.wait_pc" => { "Ждём подтверждения ПК.", "Waiting for PC confirmation." },
    "notice.duplex.incompatible" => { "Второе направление недоступно: обновите приложение на другом устройстве.", "A second direction is unavailable: update the app on the other device." },
    "notice.duplex.not_eligible" => { "Маршрут не прошёл проверку. Подключите проверенные проводные наушники или оставьте одно направление.", "The route is not verified. Connect supported wired headphones or keep one direction." },
    "notice.duplex.busy" => { "Дождитесь завершения текущей операции.", "Wait for the current operation to finish." },
    "notice.duplex.no_primary" => { "Второе направление добавляется к уже работающему.", "A second direction is added to an already running one." },
    "notice.duplex.target_busy" => { "Это направление сейчас занято.", "This direction is busy." },
    "notice.duplex.route_changed" => { "Выход изменился. Звук остановлен. Проверьте маршрут.", "Output changed. Audio stopped. Check the audio route." },
    "notice.duplex.cancelled" => { "Добавление направления отменено.", "Adding the direction was cancelled." },
    "notice.duplex.request_timeout" => { "Запрос направления истёк.", "The direction request expired." },
    "notice.duplex.use_add" => { "Используйте «Добавить направление» для второго потока.", "Use “Add direction” for a second stream." },
    "notice.duplex.use_consent" => { "Подтвердите запуск в приложении на телефоне.", "Confirm the start in the phone app." },
    "notice.route.missing" => { "Аудиоустройства briskmic не найдены. Восстановите установку аудиокомпонента.", "briskmic audio devices were not found. Repair the audio component installation." },
    "notice.route.access_denied" => { "Нет доступа к аудиоустройству.", "Access to the audio device was denied." },
    "notice.route.version" => { "Версия аудиокомпонента несовместима. Обновите аудиоустройства.", "The audio component version is incompatible. Update audio devices." },
    "notice.route.busy" => { "Аудиоустройство занято.", "The audio device is busy." },
    "notice.route.service_stopped" => { "Не удалось подключиться к звуковой службе.", "Could not connect to the audio service." },
    "notice.route.device_lost" => { "Аудиоустройство потеряно.", "The audio device was lost." },
    "notice.route.failed" => { "Не удалось открыть аудиоустройство.", "Could not open the audio device." },
    "notice.probe.no_output" => { "Физический выход не выбран. Доступен только результат уровня.", "No physical output selected. Only the level result is available." },
    "notice.probe.denied" => { "Нет доступа к физическому выходу.", "Access to the physical output was denied." },
    "notice.probe.failed" => { "Не удалось воспроизвести пробу.", "Could not play the check clip." },
    "notice.settings.corrupt" => { "Файл настроек повреждён. Используются временные настройки; исходный файл не изменён.", "The settings file is corrupt. Temporary settings are in use; the original file was not modified." },
    "notice.settings.future_schema" => { "Файл настроек создан более новой версией. Используются временные настройки.", "The settings file was created by a newer version. Temporary settings are in use." },
    "notice.settings.invalid" => { "Настройки не прошли проверку. Используются временные значения.", "Settings failed validation. Temporary values are in use." },
    "notice.storage.unavailable" => { "Защищённое хранилище недоступно. Пара не будет сохранена.", "Secure storage is unavailable. The pair will not be saved." },
    "notice.storage.corrupt" => { "Сохранённое доверие повреждено. Требуется новое сопряжение.", "Stored trust is corrupt. Pair again." },
    "notice.usb.channel_missing" => { "Не найден канал USB. Запустите USB на ПК.", "USB channel not found. Start USB on the PC." },
    "notice.usb.adb_missing" => { "Для USB нужны Android SDK Platform Tools.", "USB requires Android SDK Platform Tools." },
    "notice.usb.timeout" => { "ADB не ответил вовремя. Повторите поиск.", "ADB did not answer in time. Search again." },
    "notice.usb.no_device" => { "Проверьте кабель и отладку по USB.", "Check the cable and USB debugging." },
    "notice.usb.unauthorized" => { "Разблокируйте телефон и подтвердите отладку.", "Unlock the phone and approve debugging." },
    "notice.usb.busy" => { "Не удалось открыть канал USB. Проверьте занятые порты.", "Could not open the USB channel. Check busy ports." },
    "notice.usb.offline" => { "Телефон пока не отвечает.", "The phone is not responding yet." },
    "notice.export.failed" => { "Не удалось сохранить файл. Проверьте путь и права.", "Could not save the file. Check the path and permissions." },
    "notice.resource.close_rejected" => { "Телефон не подтвердил освобождение ресурса. Связь закрыта.", "The phone did not confirm resource release. Connection closed." },
    "notice.control.timeout" => { "Управляющий канал не отвечает. Связь закрыта.", "The control channel stopped responding. Connection closed." },
    "notice.control.invalid" => { "Получено некорректное управляющее сообщение.", "An invalid control message was received." },
    "tray.show" => { "Показать окно", "Show window" },
    "tray.hide" => { "Свернуть в трей", "Minimize to tray" },
    "tray.stop_mic" => { "Выключить микрофон", "Mute microphone" },
    "tray.pause_spk" => { "Пауза", "Pause" },
    "tray.stop_all" => { "Остановить весь звук", "Stop all audio" },
    "tray.disconnect" => { "Отключить телефон…", "Disconnect phone…" },
    "tray.quit" => { "Выйти", "Quit" },
    "tray.separator" => { "·", "·" },
    "tray.no_icon" => { "Системный трей недоступен; окно остаётся доступным.", "System tray is unavailable; the window stays available." },
    "report.title" => { "Диагностика", "Diagnostics" },
    "report.events" => { "События", "Events" },
    "report.no_events" => { "Событий нет", "No events" },
    "transport.wifi_lan" => { "Wi-Fi", "Wi-Fi" },
    "transport.usb_adb" => { "USB с отладкой (ADB)", "USB with debugging (ADB)" },
    "transport.usb_network" => { "USB без отладки", "USB without debugging" },
    "usb_net.waiting" => { "Включите USB-модем на телефоне", "Turn on USB tethering on your phone" },
    "usb_net.multiple" => { "Выберите USB-адаптер телефона", "Select the phone’s USB adapter" },
    "usb_net.unverified" => { "Не удалось проверить путь по кабелю", "Couldn’t verify the USB connection" },
    "usb_net.permission" => { "Разрешите доступ к локальной сети", "Allow local network access" },
    "usb_net.lost" => { "USB-сеть отключена. Звук остановлен", "USB network disconnected. Audio stopped" },
    "usb_net.ready" => { "USB-сеть готова", "USB network ready" },
    "usb_net.waiting_detail" => { "Подключите кабель данных и включите системный USB-модем на телефоне. Приложение не меняет режим USB автоматически.", "Connect a data cable and turn on system USB tethering on the phone. The app never changes the USB mode itself." },
    "usb_net.instructions" => { "ПК слушает только адрес выбранного USB-адаптера. Другие программы могут расходовать мобильный трафик — для briskmic интернет не нужен.", "The PC listens only on the selected USB adapter address. Other programs may use mobile data — briskmic itself needs no internet." },
    "usb_net.manual_hint" => { "Введите этот адрес на телефоне в режиме «USB без отладки».", "Enter this address on the phone in “USB without debugging”." },
    "usb_net.phone_enter" => { "Введите этот адрес и порт на телефоне в briskmic.", "Enter this address and port in briskmic on the phone." },
    "usb_net.port_busy" => { "Не удалось открыть порт на выбранном USB-адаптере.", "Could not open a port on the selected USB adapter." },
    "usb.warn_traffic" => { "USB-модем может дать компьютеру доступ к мобильному интернету. Другие программы могут расходовать трафик. Для briskmic интернет не нужен. Если хотите исключить расход, отключите мобильные данные.", "USB tethering can give the computer access to mobile internet. Other programs may consume data. briskmic needs no internet. To avoid usage, turn off mobile data." },
    "conn.usb_adb_proto" => { "USB · ADB (отладка включена)", "USB · ADB (debugging enabled)" },
    "conn.usb_adb_warn" => { "Отладка по USB даёт компьютеру широкий доступ к телефону. Включайте её только для своего ПК и выключайте после использования.", "USB debugging gives the computer broad access to the phone. Enable it only for your own PC and turn it off afterwards." },
    "conn.find_phone" => { "Найти телефон", "Find phone" },
    "conn.select_adapter" => { "Выберите адаптер", "Select adapter" },
    "conn.usb_adapter" => { "USB-адаптер", "USB adapter" },
    "conn.usb_network_hint" => { "Для USB без отладки включите системный USB-модем на телефоне и введите показанный адрес в briskmic. Wi-Fi и ADB не используются.", "For USB without debugging turn on system USB tethering on the phone and enter the shown address in briskmic. Wi-Fi and ADB are not used." },
    "conn.state_none_explicit" => { "Нажмите «Найти телефон». Поиск ADB запускается только по этой кнопке.", "Press “Find phone”. ADB discovery runs only from this button." },
    "profiles.title" => { "Сохранённые пары", "Saved pairs" },
    "profiles.new" => { "Новая пара", "New pair" },
    "profiles.add" => { "Добавить", "Add" },
    "profiles.rename" => { "Переименовать", "Rename" },
    "profiles.forget" => { "Забыть", "Forget" },
    "profiles.alias_hint" => { "Локальная подпись до 48 символов. Она не передаётся телефону.", "Local label up to 48 characters. It is never sent to the phone." },
    "profiles.selected" => { "Выбранная пара", "Selected pair" },
    "profiles.loading" => { "Загружаем защищённые ключи выбранной пары…", "Loading secure keys for the selected pair…" },
    "profiles.forget_history_note" => { "Обезличенные сохранённые сеансы остаются в истории; удалить их можно отдельно.", "Anonymous saved sessions stay in history and can be deleted separately." },
    "profiles.switch_title" => { "Переключиться на другую пару?", "Switch to another pair?" },
    "profiles.switch_details" => { "Текущая передача, проба и ожидающие запросы будут остановлены и очищены. Отмена оставит текущую пару и её настройки без изменений.", "Current audio, check and pending requests will be stopped and cleared. Cancel keeps the current pair and its settings." },
    "profiles.switch_confirm" => { "Остановить и переключить", "Stop and switch" },
    "pair.mismatch" => { "Устройство не совпадает с выбранной парой", "This device doesn’t match the selected pair" },
    "pair.temporary" => { "Только до отключения", "Until disconnected" },
    "pair.limit" => { "Список пар заполнен", "Saved pair limit reached" },
    "pair.remove_pending" => { "Не удалось завершить удаление пары", "Couldn’t finish removing the pair" },
    "pair.saved" => { "Пара сохранена на этом устройстве", "Pair saved on this device" },
    "pair.removed" => { "Пара удалена с этого устройства", "Pair removed from this device" },
    "pair.secret_missing" => { "Защищённый ключ выбранной пары не найден. Подтвердите пару заново или удалите запись.", "The selected pair’s secure key is missing. Confirm the pair again or delete the record." },
    "pair.confirm_again" => { "Подтвердите пару заново", "Confirm the pair again" },
    "pair.replace_details" => { "Будет создана новая защищённая запись. Старый ключ перестанет действовать; подключение к изменившемуся устройству потребует нового кода.", "A new secure record will be created. The old key will stop working; connecting to the changed device requires a new code." },
    "pair.enter_code_new" => { "Введите новый код на телефоне и подтвердите пару.", "Enter the new code on the phone and confirm the pair." },
    "pair.cleanup_pending" => { "Новая запись пары сохранена, но старый ключ ещё не удалён. Повтор завершит очистку.", "The new pair record is saved, but the old key has not been deleted yet. Retry will finish cleanup." },
    "pair.remember" => { "Запомнить на этом устройстве", "Remember on this device" },
    "pair.alias_invalid" => { "Имя должно быть непустым, без управляющих символов и не длиннее 48 символов.", "The name must be non-empty, without control characters, and at most 48 characters." },
    "pair.alias_duplicate" => { "Такое имя уже есть. Выберите другое.", "That name already exists. Choose another." },
    "pair.revision_conflict" => { "Запись уже изменилась. Откройте её заново.", "The record changed. Open it again." },
    "pair.unknown" => { "Сохранённая пара не найдена.", "The saved pair was not found." },
    "pair.future_schema" => { "Файл пар создан более новой версией и не изменён.", "The pair file was created by a newer version and was not modified." },
    "pair.corrupt" => { "Файл пар повреждён и не изменён. Доступен временный сеанс.", "The pair file is corrupt and was not modified. A temporary session is available." },
    "history.title" => { "Сохранённые сеансы", "Saved sessions" },
    "history.open" => { "Сохранённые сеансы", "Saved sessions" },
    "history.save" => { "Сохранить сеанс", "Save session" },
    "history.empty" => { "Пока нет сохранённых сеансов", "No saved sessions yet" },
    "history.incomplete" => { "Данные за часть сеанса", "Partial session data" },
    "history.peer_unsupported" => { "Второе устройство не передаёт итог", "The other device doesn’t send session totals" },
    "history.full" => { "Освободите место в истории", "Free up space in session history" },
    "history.preview" => { "Предпросмотр сохранения", "Save preview" },
    "history.preview_note" => { "Будет сохранён ровно этот неизменяемый срез. Аудио и личные данные не сохраняются.", "Exactly this immutable slice will be saved. No audio or personal data is stored." },
    "history.privacy_note" => { "В истории нет аудио, имён, адресов, ключей, ID пары и связи с профилем.", "History contains no audio, names, addresses, keys, pair IDs or profile links." },
    "history.conditions" => { "Условия", "Conditions" },
    "history.active" => { "Активное время", "Active time" },
    "history.seconds" => { "с", "s" },
    "history.quota" => { "Занято", "Used" },
    "history.save_confirm" => { "Сохранить на этом устройстве", "Save on this device" },
    "history.update" => { "Обновить срез", "Update slice" },
    "history.pending_slice" => { "Есть несохранённый предпросмотр", "Unsaved preview is open" },
    "history.open_preview" => { "Открыть сохранение", "Open save preview" },
    "history.filter_transport" => { "Способ", "Transport" },
    "history.filter_direction" => { "Направление", "Direction" },
    "history.all" => { "Все", "All" },
    "history.unknown" => { "Нет данных", "No data" },
    "history.saved_count" => { "Показано", "Shown" },
    "history.total_count" => { "Всего", "Total" },
    "history.compare" => { "Сравнить A и B", "Compare A and B" },
    "history.select" => { "Выбрать", "Select" },
    "history.unselect" => { "Снять", "Unselect" },
    "history.select_two" => { "Выберите две разные записи A и B", "Select two different records A and B" },
    "history.replace_prompt" => { "Уже выбраны A и B. Заменить одну из них?", "A and B are already selected. Replace one of them?" },
    "history.replace_a" => { "Заменить A", "Replace A" },
    "history.replace_b" => { "Заменить B", "Replace B" },
    "history.details_privacy" => { "Только числовые агрегаты и ограниченные коды.", "Numeric aggregates and bounded codes only." },
    "history.unavailable" => { "Запись недоступна или повреждена", "The record is unavailable or corrupt" },
    "history.system_boundary" => { "Полный тракт", "Full path" },
    "history.direction" => { "Направление", "Direction" },
    "history.boundary" => { "Граница", "Boundary" },
    "history.measurement_boundary" => { "Граница измерения", "Measurement boundary" },
    "history.metric" => { "Показатель", "Metric" },
    "history.final" => { "финальная сводка", "final summary" },
    "history.summary_missing" => { "Нет сводки этого направления", "No summary for this direction" },
    "history.delete_title" => { "Удалить историю?", "Delete history?" },
    "history.delete_one_details" => { "Выбранная запись будет удалена с этого устройства.", "The selected record will be deleted from this device." },
    "history.delete_all_details" => { "Будут удалены все {} записей истории на этом устройстве.", "All {} session records on this device will be deleted." },
    "history.delete_all_filter_note" => { "Учитывается вся история, даже при установленном фильтре.", "The whole history is counted even when a filter is active." },
    "history.delete_keep_trust" => { "Доверие, профили и текущий звук не изменятся. Экспортированные вами файлы останутся.", "Trust, profiles and current audio are not changed. Files you exported remain." },
    "history.delete_confirm" => { "Удалить", "Delete" },
    "history.delete_partial" => { "Удаление завершено не полностью. Повторите попытку.", "Deletion was partial. Try again." },
    "history.deleted" => { "Записи удалены", "Records deleted" },
    "history.saved" => { "Сеанс сохранён", "Session saved" },
    "history.too_large" => { "Запись слишком велика для истории", "The record is too large for history" },
    "history.no_data" => { "Нет достоверно учтённых рабочих кадров для сохранения", "No valid working positions to save yet" },
    "history.corrupt" => { "Запись истории повреждена", "The history record is corrupt" },
    "history.future_schema" => { "История создана более новой версией и не изменена", "History was created by a newer version and was not modified" },
    "history.not_found" => { "Запись истории не найдена", "The history record was not found" },
    "history.conflict" => { "История занята другим изменением", "History is busy with another change" },
    "compare.swap" => { "Поменять A и B местами", "Swap A and B" },
    "compare.boundary" => { "Разные границы измерения", "Different measurement boundaries" },
    "compare.direction" => { "Нет общего направления", "No matching audio direction" },
    "compare.winner_note" => { "Разница описывает наблюдения при указанных условиях и не объявляет победителя по одному показателю.", "The difference describes observations under the listed conditions and does not declare a winner from one metric." },
    "compare.no_samples" => { "Нет пригодных проб", "No valid samples" },
    "compare.no_denominator" => { "Нет знаменателя", "No denominator" },
    "compare.method" => { "Метод расчёта отличается", "Calculation method differs" },
    "compare.missing" => { "Нет данных", "No data" },
    "compare.unknown" => { "Неизвестный показатель", "Unknown metric" },
    "notice.pair.saved" => { "Пара сохранена на этом устройстве.", "Pair saved on this device." },
    "notice.pair.removed" => { "Пара удалена с этого устройства.", "Pair removed from this device." },
    "notice.pair.temporary" => { "Пара действует только до отключения и не сохранена.", "This pair lasts only until disconnect and was not saved." },
    "notice.pair.secret_missing" => { "Защищённый ключ выбранной пары не найден. Подтвердите пару заново или удалите запись.", "The selected pair’s secure key is missing. Confirm the pair again or delete the record." },
    "notice.pair.remove_pending" => { "Не удалось завершить удаление пары. Очистка будет повторена при запуске.", "Couldn’t finish removing the pair. Cleanup will be retried at startup." },
    "notice.pair.confirm_again" => { "Нужно подтвердить пару заново: старый секрет не содержит закреплённого ключа.", "Confirm the pair again: the old secret has no pinned key." },
    "notice.pair.cleanup_pending" => { "Новая запись пары сохранена, но старый ключ ещё не удалён.", "The new pair record is saved, but the old key has not been deleted yet." },
    "notice.pair.enter_code_new" => { "Введите новый код на телефоне.", "Enter the new code on the phone." },
    "notice.history.no_data" => { "Нет достоверно учтённых рабочих кадров для сохранения.", "No valid working positions to save yet." },
    "notice.history.peer_unsupported" => { "Второе устройство не передаёт итог; сохранить удалённое направление нельзя.", "The other device doesn’t send session totals; the remote direction cannot be saved." },
    "notice.history.saved" => { "Сеанс сохранён.", "Session saved." },
    "notice.history.deleted" => { "Записи истории удалены.", "History records deleted." },
    "notice.history.delete_partial" => { "Удаление истории завершено не полностью. Повторите попытку.", "History deletion was partial. Try again." },
    "notice.history.too_large" => { "Запись слишком велика для истории.", "The record is too large for history." },
    "notice.history.full" => { "Свободное место в истории закончилось. Удалите записи.", "History space is full. Delete records." },
    "notice.history.corrupt" => { "Запись истории повреждена.", "The history record is corrupt." },
    "notice.history.not_found" => { "Запись истории не найдена.", "The history record was not found." },
    "notice.history.conflict" => { "История занята другим изменением.", "History is busy with another change." },
    "notice.history.future_schema" => { "История создана более новой версией и не изменена.", "History was created by a newer version and was not modified." },
    "notice.usb_net.waiting" => { "USB-сеть не появилась. Проверьте кабель и USB-модем.", "No usable USB network appeared. Check the cable and USB tethering." },
    "notice.usb_net.multiple" => { "Выберите USB-адаптер телефона.", "Select the phone’s USB adapter." },
    "notice.usb_net.permission" => { "Разрешите доступ к локальной сети.", "Allow local network access." },
    "notice.usb_net.lost" => { "USB-сеть отключена. Звук остановлен.", "USB network disconnected. Audio stopped." },
    "notice.conn.manual_address" => { "Укажите локальный адрес компьютера.", "Enter the computer’s local address." },
    "notice.pair.mismatch" => { "Устройство не совпадает с выбранной парой.", "This device doesn’t match the selected pair." },
    "notice.pair.limit" => { "Список пар заполнен.", "Saved pair limit reached." },
    "notice.history.save_failed" => { "Не удалось сохранить сеанс.", "Could not save the session." },
    "notice.storage.invalid" => { "Защищённая запись имеет недопустимый размер.", "The secure record has an invalid size." },
    "notice.bridge.invalid" => { "Некорректные данные моста.", "Invalid bridge data." },
    "notice.conn.transport" => { "Неизвестный способ подключения.", "Unknown connection method." },
    "notice.usb_net.port_busy" => { "Не удалось открыть порт на выбранном USB-адаптере.", "Could not open a port on the selected USB adapter." },
    "notice.usb_net.unverified" => { "Не удалось проверить путь по кабелю.", "Couldn’t verify the USB connection." },
    "notice.net.loopback" => { "Адрес loopback не подходит для USB-сети.", "A loopback address is not valid for USB networking." },
    "notice.net.multicast" => { "Групповой адрес не подходит.", "A multicast address is not valid." },
    "notice.net.broadcast" => { "Широковещательный адрес не подходит.", "A broadcast address is not valid." },
    "notice.net.unspecified" => { "Нулевой адрес не подходит.", "The unspecified address is not valid." },
    "notice.net.not_local" => { "Нужен прямой частный или link-local IPv4-адрес.", "A direct private or link-local IPv4 address is required." },
    "notice.net.own_address" => { "Это адрес самого устройства. Укажите адрес другого конца кабеля.", "That is this device’s own address. Enter the other end of the cable." },
    "notice.net.outside_subnet" => { "Адрес вне проверенной USB-подсети.", "The address is outside the verified USB subnet." },
    "notice.net.ambiguous_subnet" => { "Подсеть неоднозначна. Отключите лишний кабель или VPN.", "The subnet is ambiguous. Disconnect the extra cable or VPN." },
    "notice.net.gateway_route" => { "Маршрут идёт через шлюз, а не прямо по кабелю.", "The route goes through a gateway, not directly over the cable." },
    "notice.net.vpn_route" => { "VPN перехватывает выбранный путь.", "A VPN intercepts the selected path." },
    "notice.net.permission" => { "Разрешите доступ к локальной сети.", "Allow local network access." },
}

pub fn tr_fmt(lang: Lang, key: &str, args: &[String]) -> String {
    let template = tr(lang, key).unwrap_or_else(|| tr(lang, "notice.unknown").unwrap());
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    for arg in args {
        if let Some(pos) = rest.find("{}") {
            out.push_str(&rest[..pos]);
            out.push_str(arg);
            rest = &rest[pos + 2..];
        } else {
            break;
        }
    }
    out.push_str(rest);
    out
}

/// Resolve preference value against OS language list. `system` uses the first
/// supported language of the OS list; no match falls back to Russian.
pub fn resolve_language(pref: &str, system_locale: &str) -> Lang {
    match pref {
        "ru" => Lang::Ru,
        "en" => Lang::En,
        _ => {
            for part in system_locale.split([':', ';', ',']) {
                let p = part.trim().to_ascii_lowercase();
                if p.starts_with("ru") {
                    return Lang::Ru;
                }
                if p.starts_with("en") {
                    return Lang::En;
                }
            }
            Lang::Ru
        }
    }
}

pub fn fmt_num(lang: Lang, value: f32, decimals: usize) -> String {
    let s = format!("{value:.decimals$}");
    if lang == Lang::Ru {
        s.replace('.', ",")
    } else {
        s
    }
}
pub fn minus(lang: Lang) -> &'static str {
    let _ = lang;
    "−"
}
pub fn fmt_pct(lang: Lang, value: f32) -> String {
    let n = fmt_num(lang, value, 2);
    match lang {
        Lang::Ru => format!("{n} %"),
        Lang::En => format!("{n}%"),
    }
}
pub fn fmt_db(lang: Lang, value: f32) -> String {
    let rounded = value.round() as i32;
    let signed = if rounded > 0 {
        format!("+{rounded}")
    } else if rounded < 0 {
        format!("−{}", -rounded)
    } else {
        "0".into()
    };
    match lang {
        Lang::Ru => format!("{signed} дБ"),
        Lang::En => format!("{signed} dB"),
    }
}
pub fn fmt_db_fixed(lang: Lang, value: f32) -> String {
    let sign = if value < -0.05 { "−" } else { "" };
    let s = fmt_num(lang, value.abs(), 1);
    let _ = lang;
    format!("{sign}{s} dBFS")
}
pub fn fmt_ms(lang: Lang, value: Option<f32>) -> String {
    match value.filter(|v| v.is_finite()) {
        Some(v) => {
            let s = fmt_num(lang, v, 1);
            match lang {
                Lang::Ru => format!("{s} мс"),
                Lang::En => format!("{s} ms"),
            }
        }
        None => "—".into(),
    }
}
#[allow(dead_code)]
pub fn fmt_ms_short(lang: Lang, value: f32) -> String {
    let s = fmt_num(lang, value, 0);
    match lang {
        Lang::Ru => format!("{s} мс"),
        Lang::En => format!("{s} ms"),
    }
}
pub fn fmt_buffer(lang: Lang, fill: u32, target: u32) -> String {
    match lang {
        Lang::Ru => format!("{fill} / {target} мс"),
        Lang::En => format!("{fill} / {target} ms"),
    }
}
#[allow(dead_code)]
pub fn plural_seconds(lang: Lang, n: u32) -> String {
    match lang {
        Lang::Ru => {
            let form = if (11..=14).contains(&(n % 100)) {
                "секунд"
            } else {
                match n % 10 {
                    1 => "секунда",
                    2..=4 => "секунды",
                    _ => "секунд",
                }
            };
            format!("{n} {form}")
        }
        Lang::En => {
            if n == 1 {
                "1 second".into()
            } else {
                format!("{n} seconds")
            }
        }
    }
}
/// Translate a stable notice code, falling back to a neutral localized message.
pub fn notice(lang: Lang, code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }
    if let Some(s) = tr(lang, &format!("notice.{code}")) {
        return s.to_string();
    }
    tr(lang, "notice.unknown").unwrap().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_are_complete_and_placeholders_match() {
        let pairs = all_pairs();
        assert!(pairs.len() > 120);
        for (key, ru, en) in pairs {
            assert!(!ru.trim().is_empty(), "empty RU for {key}");
            assert!(!en.trim().is_empty(), "empty EN for {key}");
            assert_eq!(
                ru.matches("{}").count(),
                en.matches("{}").count(),
                "placeholder mismatch for {key}"
            );
            assert_eq!(tr(Lang::Ru, key), Some(*ru));
            assert_eq!(tr(Lang::En, key), Some(*en));
        }
        // Every stable notice code used by session/desktop has a catalog entry.
        for code in [
            "notice.route.missing",
            "notice.route.version",
            "duplex.route_changed",
            "duplex.wired_only",
            "mic.pending",
            "mic.muted",
            "spk.wait",
            "spk.paused",
            "spk.continue",
            "device.repair",
            "shortcut.busy",
            "delay.app",
            "diagnostics.unavailable",
            "link.ready",
            "mic.request",
            "mic.mute",
            "duplex.add_mic",
        ] {
            assert!(tr(Lang::Ru, code).is_some(), "missing RU {code}");
            assert!(tr(Lang::En, code).is_some(), "missing EN {code}");
        }
        assert_eq!(
            tr(Lang::Ru, "link.ready"),
            Some("Подключено · звук выключен")
        );
        assert_eq!(tr(Lang::En, "link.ready"), Some("Connected · audio off"));
    }

    #[test]
    fn language_resolution_and_system_fallback() {
        assert_eq!(resolve_language("system", "en-US"), Lang::En);
        assert_eq!(resolve_language("system", "ru_RU.UTF-8"), Lang::Ru);
        assert_eq!(resolve_language("system", "de-DE;en-GB"), Lang::En);
        assert_eq!(resolve_language("system", "de-DE"), Lang::Ru);
        assert_eq!(resolve_language("en", "ru-RU"), Lang::En);
        assert_eq!(resolve_language("ru", "en-US"), Lang::Ru);
    }

    #[test]
    fn number_formats_keep_precision_and_sign() {
        assert_eq!(fmt_pct(Lang::Ru, 0.1), "0,10 %");
        assert_eq!(fmt_pct(Lang::En, 0.1), "0.10%");
        assert_eq!(fmt_db(Lang::Ru, -12.0), "−12 дБ");
        assert_eq!(fmt_db(Lang::En, -12.0), "−12 dB");
        assert_eq!(fmt_db(Lang::Ru, 6.0), "+6 дБ");
        assert_eq!(fmt_buffer(Lang::Ru, 12, 15), "12 / 15 мс");
        assert_eq!(fmt_buffer(Lang::En, 12, 15), "12 / 15 ms");
        assert_eq!(fmt_ms(Lang::Ru, Some(34.0)), "34,0 мс");
        assert_eq!(fmt_ms(Lang::En, Some(34.0)), "34.0 ms");
        assert_eq!(fmt_ms(Lang::En, None), "—");
    }

    #[test]
    fn russian_and_english_plurals_for_countdowns() {
        let ru: Vec<_> = [1, 2, 5, 11, 21, 22]
            .into_iter()
            .map(|n| plural_seconds(Lang::Ru, n))
            .collect();
        assert_eq!(
            ru,
            [
                "1 секунда",
                "2 секунды",
                "5 секунд",
                "11 секунд",
                "21 секунда",
                "22 секунды"
            ]
        );
        assert_eq!(plural_seconds(Lang::En, 1), "1 second");
        assert_eq!(plural_seconds(Lang::En, 2), "2 seconds");
        assert_eq!(plural_seconds(Lang::En, 11), "11 seconds");
    }

    #[test]
    fn unknown_notice_never_echoes_raw_text() {
        let s = notice(Lang::En, "SECRET raw exception /home/user");
        assert!(!s.contains("SECRET"));
        assert_eq!(s, tr(Lang::En, "notice.unknown").unwrap());
        let f = tr_fmt(
            Lang::Ru,
            "stats.window",
            &["30".into(), "4".into(), "6000".into(), "0,9".into()],
        );
        assert_eq!(f, "Среднее за 30 с · Потеряно 4 из 6000 · Джиттер 0,9 мс");
    }
}

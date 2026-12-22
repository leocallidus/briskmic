mod config;
mod connection;
mod controls;
mod history_ui;
mod i18n;
#[cfg(target_os = "linux")]
mod linux_hotkeys;
mod platform;
#[cfg(target_os = "linux")]
mod tray;
mod visual;
#[cfg(target_os = "linux")]
mod wayland;
mod window;

use bm_desktop_common::adb::Phone;
use bm_desktop_common::migration::{self, LegacyBundle, MigrationOutcome};
use bm_desktop_common::prefs::Preferences;
use bm_desktop_common::shortcuts::{self, BindingStatus, Shortcut, ShortcutError};
use bm_history::HistoryStore;
use bm_network::InterfaceSnapshot;
use bm_profiles::{PartnerRole, ProfileRecord, SlotContainer};
use bm_session::{Action, Engine, Mode, Phase, Snapshot, Target, TransportKind};
use config::Store;
use eframe::egui::*;
use i18n::{Lang, tr_fmt};
use platform::{CreateOutcome, Platform, PlatformEvent};
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::Arc,
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use visual::{HistorySet, Palette};
use window::Destination;
use zeroize::Zeroizing;

const APP_ID: &str = "briskmic";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewLayout {
    Standard,
    Compact,
    Diagnostics,
}
impl ViewLayout {
    fn from_pref(s: &str) -> Self {
        match s {
            "compact" => Self::Compact,
            "diagnostics" => Self::Diagnostics,
            _ => Self::Standard,
        }
    }
    fn as_pref(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Compact => "compact",
            Self::Diagnostics => "diagnostics",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Dialog {
    Prefs,
    Forget,
    Test,
    Close,
    Disconnect,
    Export,
    History,
    SavePreview,
    RenameProfile(String, u64),
    ForgetProfile(String),
    SwitchProfile(String),
    ReplaceTrust(String, u64),
    DeleteConfirm,
}

type Scan = JoinHandle<anyhow::Result<Vec<Phone>>>;
type TrustLoad = JoinHandle<Option<String>>;
type VaultSave = JoinHandle<Result<(), String>>;

#[derive(Clone)]
struct HotkeyRuntime {
    active: [Option<Shortcut>; 4],
    status: [BindingStatus; 4],
    capture: Option<usize>,
    last_error: Option<ShortcutError>,
}
impl Default for HotkeyRuntime {
    fn default() -> Self {
        Self {
            active: [None; 4],
            status: [BindingStatus::Disabled; 4],
            capture: None,
            last_error: None,
        }
    }
}

pub struct Desktop {
    store: Store,
    prefs: Preferences,
    saved: Preferences,
    temporary: bool,
    platform: Platform,
    engine: Arc<Engine>,
    data_dir: PathBuf,
    tray_available: bool,
    transport: TransportKind,
    networks: Vec<(String, Ipv4Addr)>,
    net: usize,
    usb_candidates: Vec<InterfaceSnapshot>,
    usb_adapter: String,
    phones: Vec<Phone>,
    selected: usize,
    scan: Option<Scan>,
    scan_error: String,
    profiles: Vec<ProfileRecord>,
    profile_list_error: String,
    profile_missing: bool,
    reconfirming: bool,
    profile_dialog_error: String,
    profile_rename_text: String,
    remember_pair: bool,
    pending_switch: Option<String>,
    profile_dirty_since: Option<Instant>,
    profile_saved_audio: (i32, i32, i32),
    trust_saved: bool,
    history_store: Option<HistoryStore>,
    history_error: String,
    history_ui: history_ui::HistoryUi,
    deadline: Option<Instant>,
    histories: HistorySet,
    expanded: bool,
    dlg: Option<Dialog>,
    next: Option<Destination>,
    message_code: String,
    message_arg: String,
    report: String,
    path: String,
    retest: bool,
    retest_wait: bool,
    test_mode: Mode,
    loading: Option<TrustLoad>,
    vault: Option<VaultSave>,
    trusted: bool,
    lang: Lang,
    layout: ViewLayout,
    metrics_mode: Mode,
    settings_tab: usize,
    settings_reset_scroll: bool,
    adb_note: String,
    system_locale: String,
    hotkeys: HotkeyRuntime,
}

fn main() -> anyhow::Result<()> {
    let locale = platform::system_locale();
    let initial_lang = i18n::resolve_language("system", &locale);
    let outcome = Platform::create(initial_lang).map_err(anyhow::Error::msg)?;
    let (adapter, platform) = match outcome {
        CreateOutcome::AlreadyRunning => return Ok(()),
        CreateOutcome::Started { adapter, platform } => (adapter, *platform),
    };
    let store = match Store::open_default() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("briskmic: {}", e);
            return Err(e);
        }
    };
    let data_dir = bm_desktop_common::paths::data_dir();
    let loaded = store.load();
    let prefs = loaded.prefs;
    let mut temporary = false;
    let mut message_code = String::new();
    let message_arg = String::new();
    if let Some(problem) = loaded.problem {
        temporary = true;
        message_code = config::problem_code(problem).into();
    } else if loaded.migrated && store.save(&prefs).is_err() {
        message_code = "settings.invalid".into();
    }
    if message_code.is_empty() {
        let slots = platform::secret_slots();
        let validate = |bytes: &[u8]| -> LegacyBundle {
            if bm_session::TrustBundle::decode(bytes).is_ok() {
                LegacyBundle::Valid(Zeroizing::new(bytes.to_vec()))
            } else if bytes.len() == 16 {
                LegacyBundle::NeedsConfirm
            } else {
                LegacyBundle::Corrupt
            }
        };
        match migration::migrate_legacy_pair(
            &data_dir,
            slots.as_ref(),
            PartnerRole::Phone,
            loaded.legacy_audio,
            &validate,
        ) {
            Ok(MigrationOutcome::Noop)
            | Ok(MigrationOutcome::Existing)
            | Ok(MigrationOutcome::Migrated { .. }) => {}
            Ok(MigrationOutcome::LegacyNeedsConfirm) => {
                message_code = "pair.confirm_again".into();
            }
            Ok(MigrationOutcome::LegacyCleanupPending { .. }) => {
                message_code = "pair.cleanup_pending".into();
            }
            Ok(MigrationOutcome::LegacySourceRefused { reason }) => {
                message_code = reason.into();
            }
            Err(e) => message_code = e.code().into(),
        }
    }
    let saved = if temporary {
        Preferences::default()
    } else {
        prefs.clone()
    };
    let lang = i18n::resolve_language(&prefs.language, &locale);
    let layout = ViewLayout::from_pref(&prefs.layout);
    let mut app = Desktop::new(
        store,
        prefs,
        saved,
        temporary,
        adapter,
        platform,
        locale,
        lang,
        layout,
        message_code,
        message_arg,
    );
    let result = app.run();
    app.shutdown();
    result
}

impl Desktop {
    #[allow(clippy::too_many_arguments)]
    fn new(
        store: Store,
        prefs: Preferences,
        saved: Preferences,
        temporary: bool,
        adapter: Arc<dyn bm_session::Platform>,
        platform: Platform,
        system_locale: String,
        lang: Lang,
        layout: ViewLayout,
        message_code: String,
        message_arg: String,
    ) -> Self {
        let data_dir = bm_desktop_common::paths::data_dir();
        let engine = Engine::new(adapter);
        let mut profile_list_error = String::new();
        if let Err(code) = engine.set_data_dir(data_dir.clone()) {
            profile_list_error = code.to_string();
        }
        let tray_available = platform.available;
        let (history_store, history_error) = match HistoryStore::open(&data_dir) {
            Ok(s) => (Some(s), String::new()),
            Err(e) => (None, e.code().to_string()),
        };
        let mut message_code = message_code;
        if message_code.is_empty() && !profile_list_error.is_empty() {
            message_code = profile_list_error.clone();
        }
        let selected_profile = engine.profile_selected();
        let had_selected_trust = selected_profile.is_some();
        let loader = if let Some(rec) = selected_profile {
            let e = engine.clone();
            let slot = rec.trust_ref.slot.clone();
            Some(thread::spawn(move || {
                let slots = platform::secret_slots();
                match slots.load_slot(&slot) {
                    Ok(Some(bytes)) => e
                        .restore_selected_trust(&slot, &bytes)
                        .err()
                        .map(str::to_string),
                    Ok(None) => Some("pair.secret_missing".to_string()),
                    Err(err) => Some(err.code().to_string()),
                }
            }))
        } else {
            None
        };
        let mut app = Self {
            store,
            saved,
            prefs,
            temporary,
            platform,
            engine,
            data_dir,
            tray_available,
            transport: TransportKind::WifiLan,
            networks: platform::interfaces(),
            net: 0,
            usb_candidates: Vec::new(),
            usb_adapter: String::new(),
            phones: vec![],
            selected: 0,
            scan: None,
            scan_error: String::new(),
            profiles: vec![],
            profile_list_error,
            profile_missing: false,
            reconfirming: false,
            profile_dialog_error: String::new(),
            profile_rename_text: String::new(),
            remember_pair: true,
            pending_switch: None,
            profile_dirty_since: None,
            profile_saved_audio: (0, 80, 1),
            trust_saved: false,
            history_store,
            history_error,
            history_ui: history_ui::HistoryUi::default(),
            deadline: None,
            histories: HistorySet::default(),
            expanded: false,
            dlg: None,
            next: None,
            message_code,
            message_arg,
            report: String::new(),
            path: "briskmic-report.json".into(),
            retest: false,
            retest_wait: false,
            test_mode: Mode::Mic,
            loading: loader,
            vault: None,
            trusted: had_selected_trust,
            lang,
            layout,
            metrics_mode: Mode::Mic,
            settings_tab: 0,
            settings_reset_scroll: false,
            adb_note: String::new(),
            system_locale,
            hotkeys: HotkeyRuntime::default(),
        };
        app.refresh_local_networks();
        app.refresh_profiles();
        app.sync_hotkeys();
        app
    }
    pub(crate) fn t(&self, key: &str) -> String {
        i18n::tr(self.lang, key).unwrap_or("").to_string()
    }
    pub(crate) fn tf(&self, key: &str, args: &[String]) -> String {
        tr_fmt(self.lang, key, args)
    }
    pub(crate) fn notice_text(&self, code: &str) -> String {
        if code.starts_with("dlg.") || code.starts_with("tray.") || code.starts_with("usage.") {
            i18n::tr(self.lang, code)
                .unwrap_or_else(|| i18n::tr(self.lang, "notice.unknown").unwrap())
                .to_string()
        } else {
            i18n::notice(self.lang, code)
        }
    }
    fn message_text(&self) -> String {
        if self.message_code.is_empty() {
            String::new()
        } else if self.message_code.starts_with("dlg.") {
            self.t(&self.message_code)
        } else {
            let base = i18n::notice(self.lang, &self.message_code);
            if self.message_arg.is_empty() {
                base
            } else {
                format!("{base} {}", self.message_arg)
            }
        }
    }
    fn set_message(&mut self, code: &str) {
        self.message_code = code.into();
        self.message_arg.clear();
    }
    pub(crate) fn theme(&self, ctx: &Context) {
        ctx.set_theme(match self.prefs.theme {
            0 => ThemePreference::System,
            1 => ThemePreference::Dark,
            _ => ThemePreference::Light,
        });
        ctx.global_style_mut(|s| {
            s.animation_time = if self.prefs.reduced_motion { 0. } else { 0.14 }
        });
    }
    fn set_language(&mut self, pref: &str) {
        self.prefs.language = pref.into();
        self.lang = i18n::resolve_language(&self.prefs.language, &self.system_locale);
    }
    /// Refresh local interface metadata without touching ADB. Safe on startup,
    /// profile navigation, Wi-Fi, new USB and help screens.
    fn refresh_local_networks(&mut self) {
        self.networks = platform::interfaces();
        if self.net >= self.networks.len() {
            self.net = 0;
        }
        self.usb_candidates = platform::usb_candidates();
        if !self.usb_candidates.iter().any(|c| c.id == self.usb_adapter) {
            self.usb_adapter = self
                .usb_candidates
                .first()
                .map(|c| c.id.clone())
                .unwrap_or_default();
        }
    }
    /// Explicit legacy USB-with-ADB scenario only. No other screen or startup
    /// path may call this function.
    fn scan_adb(&mut self) {
        if self.scan.is_some() {
            return;
        }
        self.scan_error.clear();
        let adb = self.prefs.adb.clone();
        self.scan = Some(thread::spawn(move || platform::devices(&adb)));
    }
    fn refresh_profiles(&mut self) {
        self.profiles = self.engine.profile_list_sorted();
    }
    fn now_utc() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
    fn adb_code(err: &anyhow::Error) -> &'static str {
        let s = err.to_string().to_lowercase();
        if s.contains("not found") || s.contains("adb не найден") || s.contains("не найден")
        {
            "usb.adb_missing"
        } else if s.contains("3 s") || s.contains("timeout") || s.contains("не ответил") {
            "usb.timeout"
        } else if s.contains("unauthorized") {
            "usb.unauthorized"
        } else if s.contains("offline") {
            "usb.offline"
        } else if s.contains("порт") || s.contains("port") || s.contains("busy") {
            "usb.busy"
        } else {
            "usb.no_device"
        }
    }
    pub(crate) fn poll(&mut self, s: &Snapshot) {
        if self.scan.as_ref().is_some_and(JoinHandle::is_finished) {
            let list = self
                .scan
                .take()
                .unwrap()
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("usb.no_device")));
            match list {
                Ok(phones) => {
                    self.phones = phones;
                    self.scan_error.clear();
                }
                Err(e) => {
                    self.scan_error = format!("notice.{}", Self::adb_code(&e));
                    self.phones.clear();
                }
            }
            self.selected = if self.phones.len() == 1 {
                0
            } else if self.selected < self.phones.len() {
                self.selected
            } else {
                usize::MAX
            };
        }
        if self.loading.as_ref().is_some_and(JoinHandle::is_finished) {
            let err = self.loading.take().unwrap().join().unwrap_or(None);
            if let Some(code) = err {
                self.profile_missing = code == "pair.secret_missing";
                self.set_message(&code);
            }
            self.trusted = self.engine.snapshot().trusted;
            if !self.trusted {
                self.reset_pair_audio_settings();
            }
        }
        if self.vault.as_ref().is_some_and(JoinHandle::is_finished) {
            let result = self
                .vault
                .take()
                .unwrap()
                .join()
                .unwrap_or(Err("storage.unavailable".into()));
            match result {
                Ok(()) => {
                    self.trust_saved = true;
                    self.set_message("pair.saved");
                }
                Err(_) => {
                    self.trust_saved = false;
                    self.set_message("storage.unavailable");
                }
            }
        }
        let cleanup = self.engine.take_slot_cleanup();
        if !cleanup.is_empty() {
            let slots = platform::secret_slots();
            let mut pending = false;
            for rec in cleanup {
                match migration::request_revocation(&self.data_dir, slots.as_ref(), &rec) {
                    Ok(true) => {}
                    Ok(false) | Err(_) => pending = true,
                }
            }
            if pending {
                self.set_message("pair.remove_pending");
            }
        }
        if s.attempt_generation != self.history_ui.last_attempt {
            self.history_ui.last_attempt = s.attempt_generation;
            self.history_ui.last_session_key.clear();
        }
        if s.session != 0 && self.history_ui.last_session_key.is_empty() {
            self.history_ui.last_session_key = format!("{}-{}", s.attempt_generation, s.session);
        }
        if self.loading.is_none()
            && self.vault.is_none()
            && self.trusted != self.engine.snapshot().trusted
        {
            let s = self.engine.snapshot();
            let key = self.engine.trust();
            self.trusted = key.is_some() && s.trusted;
            self.profile_missing = false;
            if self.trusted {
                self.reconfirming = false;
                let profile_id = if s.profile_id.is_empty() {
                    if self.remember_pair {
                        match self
                            .engine
                            .profile_create_adopting_trust(None, PartnerRole::Phone)
                        {
                            Ok(rec) => {
                                self.refresh_profiles();
                                Some(rec)
                            }
                            Err(e) => {
                                self.set_message(e.code());
                                None
                            }
                        }
                    } else {
                        self.set_message("pair.temporary");
                        None
                    }
                } else {
                    self.engine.profile_record(&s.profile_id)
                };
                if let Some(rec) = profile_id
                    && let Some(payload) = self.engine.trust()
                {
                    let slot = rec.trust_ref.slot.clone();
                    let version = rec.trust_ref.version;
                    if let Ok(data) = SlotContainer::encode(&slot, version, &payload) {
                        let data = data.to_vec();
                        let slots = platform::secret_slots();
                        self.vault = Some(thread::spawn(move || {
                            slots
                                .save_slot(&slot, &data)
                                .map_err(|e| e.code().to_string())?;
                            let back = slots
                                .load_slot(&slot)
                                .map_err(|e| e.code().to_string())?
                                .ok_or_else(|| "storage.corrupt".to_string())?;
                            if SlotContainer::decode(&back, &slot, version).is_err() {
                                return Err("storage.corrupt".into());
                            }
                            Ok(())
                        }));
                    }
                }
            } else {
                self.reset_pair_audio_settings();
                self.save();
            }
        }
        if let Some(id) = self.pending_switch.clone()
            && !self.engine.active()
        {
            self.pending_switch = None;
            self.apply_select_profile(&id);
        }
        let cur_audio = (s.settings.gain, s.settings.volume, s.settings.profile);
        if !s.profile_id.is_empty() && cur_audio != self.profile_saved_audio {
            self.profile_saved_audio = cur_audio;
            self.profile_dirty_since = Some(Instant::now());
        }
        if self
            .profile_dirty_since
            .is_some_and(|t| t.elapsed() >= Duration::from_millis(450))
        {
            self.profile_dirty_since = None;
            self.persist_profile_audio();
        }
        self.refresh_profiles();
        if s.phase == Phase::Listening && self.deadline.is_none() {
            self.deadline = Some(Instant::now() + Duration::from_secs(s.seconds_left as u64))
        }
        if matches!(s.phase, Phase::Idle | Phase::Failed | Phase::Ready) {
            self.deadline = None;
        }
        if self.retest {
            let any_active = s.mic.phase.active() || s.speakers.phase.active();
            let any_pending =
                s.mic.outgoing || s.mic.requested || s.speakers.outgoing || s.speakers.requested;
            if !s.any_online() {
                self.retest = false;
            } else if !any_active && !any_pending {
                if s.mode != self.test_mode {
                    self.engine.dispatch(Action::Change(self.test_mode));
                    self.retest = false;
                    // One more explicit Test action is sent by the click below;
                    // re-arm once the mode switch has been requested.
                    self.retest_wait = true;
                } else {
                    self.engine.dispatch(Action::Test);
                    self.retest = false;
                }
            }
        }
        if self.retest_wait
            && s.any_online()
            && !s.mic.phase.busy()
            && !s.speakers.phase.busy()
            && s.mode == self.test_mode
        {
            self.retest_wait = false;
            self.engine.dispatch(Action::Test);
        }
        self.histories.collect(s);
    }
    fn reset_pair_audio_settings(&mut self) {
        let s = self.engine.snapshot().settings;
        if s.gain != 0 || s.volume != 80 || s.profile != 1 {
            self.engine.settings(bm_domain::Settings::initial());
            self.profile_saved_audio = (0, 80, 1);
        }
    }
    pub(crate) fn save(&mut self) {
        if self.temporary || self.prefs == self.saved {
            return;
        }
        match self.store.save(&self.prefs) {
            Ok(()) => self.saved = self.prefs.clone(),
            Err(_) => self.set_message("settings.save_failed"),
        }
    }
    fn start(&mut self) {
        let target = match self.transport {
            TransportKind::WifiLan => {
                let Some((_, addr)) = self.networks.get(self.net) else {
                    return;
                };
                Target::ServeWifi(SocketAddr::from((*addr, 47619)))
            }
            TransportKind::UsbAdb => {
                let Some(phone) = self.phones.get(self.selected) else {
                    return;
                };
                self.platform.set_usb(&self.prefs.adb, &phone.serial);
                Target::ServeUsbAdb
            }
            TransportKind::UsbNetwork => {
                let Some(c) = self
                    .usb_candidates
                    .iter()
                    .find(|c| c.id == self.usb_adapter)
                    .cloned()
                else {
                    self.set_message("usb_net.waiting");
                    return;
                };
                // Re-validate the selected adapter and direct route from a
                // fresh OS snapshot before binding any socket.
                let snap = platform::network_snapshot();
                let bind = match bm_network::validate_pc_usb_bind(&snap, &self.usb_adapter) {
                    Ok(addr) => addr,
                    Err(issue) => {
                        self.refresh_local_networks();
                        self.set_message(issue.key());
                        return;
                    }
                };
                if *bind.ip() != c.ipv4 {
                    self.refresh_local_networks();
                    self.set_message("usb_net.unverified");
                    return;
                }
                Target::ServeUsbNetwork(SocketAddr::V4(bind))
            }
        };
        self.message_code.clear();
        self.trust_saved = false;
        if let Err(err) = self.engine.begin(target, String::new()) {
            let code = err.to_string();
            self.set_message(if code.contains(' ') {
                "link.error"
            } else {
                &code
            });
        }
    }
    fn persist_profile_audio(&mut self) {
        let s = self.engine.snapshot();
        if s.profile_id.is_empty() {
            return;
        }
        if let Some(rec) = self.engine.profile_record(&s.profile_id) {
            let _ = self.engine.profile_update_params(
                &rec.id,
                rec.record_revision,
                s.settings.gain,
                s.settings.volume,
                s.settings.profile,
                Some(s.transport),
            );
        }
    }
    fn apply_select_profile(&mut self, id: &str) {
        self.message_code.clear();
        match self.engine.profile_select(id) {
            Ok(rec) => {
                self.refresh_profiles();
                self.profile_missing = false;
                self.profile_saved_audio = (rec.gain_db, rec.volume_pct, rec.buffer_preset);
                self.trusted = false;
                self.trust_saved = false;
                let slots = platform::secret_slots();
                match slots.load_slot(&rec.trust_ref.slot) {
                    Ok(Some(bytes)) => {
                        if let Err(code) = self
                            .engine
                            .restore_selected_trust(&rec.trust_ref.slot, &bytes)
                        {
                            self.profile_missing = code == "storage.corrupt";
                            self.set_message(code);
                        } else {
                            self.trusted = self.engine.snapshot().trusted;
                        }
                    }
                    Ok(None) => {
                        self.profile_missing = true;
                        self.set_message("pair.secret_missing");
                    }
                    Err(e) => self.set_message(e.code()),
                }
            }
            Err(e) => self.set_message(e.code()),
        }
    }
    fn platform_busy(&self, s: &Snapshot) -> bool {
        (s.mode == Mode::Speakers || s.speakers.phase.active())
            && self.engine.audio.producer_dir(Mode::Speakers)
    }
    fn open_report(&mut self) {
        let s = self.engine.snapshot();
        let points = self.histories.recent(self.metrics_mode);
        self.report = config::report(&s, &points);
        self.dlg = Some(Dialog::Export);
    }
    fn sync_hotkeys(&mut self) {
        // Pure unregister when disabled.
        if !self.prefs.shortcuts.enabled {
            for (i, active) in self.hotkeys.active.iter_mut().enumerate() {
                if active.is_some() {
                    self.platform.unregister_hotkey(platform::hotkey_slot_id(i));
                    *active = None;
                }
                self.hotkeys.status[i] = BindingStatus::Disabled;
            }
            self.hotkeys.capture = None;
            return;
        }
        if !self.platform.hotkeys_available() {
            self.hotkeys.status.fill(BindingStatus::Unavailable);
            self.hotkeys.last_error = Some(ShortcutError::Unavailable);
            return;
        }
        // Parse and validate all bindings against each other first.
        let mut parsed: [Option<Shortcut>; 4] = [None; 4];
        let mut valid = true;
        for (i, action) in shortcuts::ACTIONS.iter().enumerate() {
            if let Some(raw) = self.prefs.shortcuts.bindings.get(*action) {
                match Shortcut::parse(raw) {
                    Ok(sc) => {
                        parsed[i] = Some(sc);
                        self.hotkeys.status[i] = BindingStatus::Requested;
                    }
                    Err(e) => {
                        self.hotkeys.status[i] = BindingStatus::Rejected(e);
                        self.hotkeys.last_error = Some(e);
                        valid = false;
                    }
                }
            } else {
                parsed[i] = None;
                self.hotkeys.status[i] = BindingStatus::Active;
            }
        }
        if !valid {
            return;
        }
        for i in 0..4 {
            let desired = parsed[i];
            let current = self.hotkeys.active[i];
            if current == desired
                && current.is_some()
                && self.hotkeys.status[i] == BindingStatus::Active
            {
                continue;
            }
            if current == desired && current.is_none() {
                self.hotkeys.status[i] = BindingStatus::Active;
                continue;
            }
            let slot = platform::hotkey_slot_id(i);
            if current.is_some() {
                self.platform.unregister_hotkey(slot);
                self.hotkeys.active[i] = None;
            }
            if let Some(new_sc) = desired {
                let action = shortcuts::ACTIONS[i];
                let mut others = self.prefs.shortcuts.bindings.clone();
                others.remove(action);
                if let Err(e) = shortcuts::validate_binding(action, &new_sc.canonical(), &others) {
                    self.hotkeys.status[i] = if e == ShortcutError::Duplicate {
                        BindingStatus::Busy
                    } else {
                        BindingStatus::Rejected(e)
                    };
                    self.hotkeys.last_error = Some(e);
                    if let Some(old) = current
                        && self.platform.register_hotkey(slot, old).is_ok()
                    {
                        self.hotkeys.active[i] = Some(old);
                    }
                    continue;
                }
                match self.platform.register_hotkey(slot, new_sc) {
                    Ok(()) => {
                        self.hotkeys.active[i] = Some(new_sc);
                        self.hotkeys.status[i] = BindingStatus::Active;
                    }
                    Err(e) => {
                        self.hotkeys.status[i] = if e == ShortcutError::Duplicate {
                            BindingStatus::Busy
                        } else if e == ShortcutError::Unavailable {
                            BindingStatus::Unavailable
                        } else {
                            BindingStatus::Rejected(e)
                        };
                        self.hotkeys.last_error = Some(e);
                        if let Some(old) = current
                            && self.platform.register_hotkey(slot, old).is_ok()
                        {
                            self.hotkeys.active[i] = Some(old);
                        }
                    }
                }
            } else {
                self.hotkeys.status[i] = BindingStatus::Active;
            }
        }
    }
    fn apply_shortcut_capture(&mut self, ctx: &Context) {
        let Some(idx) = self.hotkeys.capture else {
            return;
        };
        let events = ctx.input(|i| i.events.clone());
        let mods = ctx.input(|i| i.modifiers);
        let mut handled = false;
        let mut escape = false;
        let mut new_key: Option<shortcuts::KeyCode> = None;
        for ev in events {
            if let Event::Key {
                key, pressed: true, ..
            } = ev
            {
                handled = true;
                if key == Key::Escape {
                    escape = true;
                    break;
                }
                new_key = egui_key_to_code(key);
                if new_key.is_some() {
                    break;
                }
            }
        }
        if !handled {
            return;
        }
        ctx.input_mut(|i| i.events.clear());
        if escape {
            self.hotkeys.capture = None;
            self.hotkeys.last_error = None;
            return;
        }
        let Some(key) = new_key else {
            return;
        };
        let sc = Shortcut::new(
            mods.ctrl,
            mods.alt,
            mods.shift,
            mods.mac_cmd || mods.command,
            key,
        );
        let action = shortcuts::ACTIONS[idx];
        let mut others = self.prefs.shortcuts.bindings.clone();
        others.remove(action);
        match shortcuts::validate_binding(action, &sc.canonical(), &others) {
            Ok(parsed) => {
                self.prefs
                    .shortcuts
                    .bindings
                    .insert(action.into(), parsed.canonical());
                self.hotkeys.status[idx] = BindingStatus::Requested;
                self.hotkeys.last_error = None;
                self.hotkeys.capture = None;
                self.sync_hotkeys();
                self.save();
            }
            Err(e) => {
                self.hotkeys.status[idx] = if e == ShortcutError::Duplicate {
                    BindingStatus::Busy
                } else {
                    BindingStatus::Rejected(e)
                };
                self.hotkeys.last_error = Some(e);
                self.hotkeys.capture = None;
            }
        }
    }
    fn shortcut_status_text(&self, i: usize) -> String {
        match self.hotkeys.status[i] {
            BindingStatus::Disabled => self.t("shortcut.status.disabled"),
            BindingStatus::Requested => self.t("shortcut.status.requested"),
            BindingStatus::Active => self.t("shortcut.status.active"),
            BindingStatus::Busy => self.t("shortcut.status.busy"),
            BindingStatus::Rejected(e) => {
                format!(
                    "{}: {}",
                    self.t("shortcut.status.rejected"),
                    self.t(&shortcut_error_key(e))
                )
            }
            BindingStatus::Unavailable => self.t("shortcut.status.unavailable"),
        }
    }
    fn handle_platform_event(
        &mut self,
        event: PlatformEvent,
        window: Option<&winit::window::Window>,
    ) {
        match event {
            PlatformEvent::Available(available) => {
                self.tray_available = available;
                if !available && window.is_none() {
                    self.next = Some(Destination::Window(None));
                }
            }
            PlatformEvent::StopMic => {
                self.retest = false;
                self.engine.dispatch(Action::StopDirection(Mode::Mic));
            }
            PlatformEvent::PauseSpeakers => {
                self.engine.dispatch(Action::StopDirection(Mode::Speakers));
            }
            PlatformEvent::StopAll => {
                self.retest = false;
                self.retest_wait = false;
                self.engine.dispatch(Action::StopAll);
            }
            PlatformEvent::Hotkey(slot) => {
                let action = platform::hotkey_slot_action(slot);
                if let Some(action) = action {
                    if action == "window.show" {
                        self.show_window_request(window, None);
                    } else if self.hotkeys.active[platform::hotkey_action_slot(action).unwrap_or(0)]
                        .is_some()
                    {
                        if action == "mic.mute" {
                            self.retest = false;
                        }
                        platform::dispatch_action(
                            &self.engine,
                            &PlatformEvent::Hotkey(slot),
                            Some(action),
                        );
                    }
                }
            }
            PlatformEvent::Hide => {
                if window.is_some() && self.tray_available {
                    self.next = Some(Destination::Tray);
                }
            }
            PlatformEvent::Activate => {
                if window.is_some_and(winit::window::Window::has_focus) && self.tray_available {
                    self.next = Some(Destination::Tray);
                } else {
                    self.show_window_request(window, None);
                }
            }
            PlatformEvent::Show => self.show_window_request(window, None),
            PlatformEvent::ShowToken(token) => self.show_window_request(window, Some(token)),
            PlatformEvent::InstanceActivated => self.show_window_request(window, None),
            PlatformEvent::Disconnect => {
                if self.engine.snapshot().any_online() {
                    self.dlg = Some(Dialog::Disconnect);
                }
            }
            PlatformEvent::Quit => {
                if self.confirm_exit(&self.engine.snapshot()) {
                    self.dlg = Some(Dialog::Close);
                } else {
                    self.next = Some(Destination::Exit);
                }
            }
        }
    }
    fn show_window_request(
        &mut self,
        window: Option<&winit::window::Window>,
        token: Option<String>,
    ) {
        match window {
            None => self.next = Some(Destination::Window(token)),
            Some(w) => {
                if let Err(e) = platform::configure_window(w, None, token) {
                    eprintln!("briskmic: window activation: {e}");
                }
                w.set_minimized(false);
                w.focus_window();
            }
        }
    }
    pub(crate) fn handle_events(&mut self, window: Option<&winit::window::Window>) {
        let events = self.platform.drain_events();
        for ev in events {
            self.handle_platform_event(ev, window);
            if self.next.is_some() && self.next != Some(Destination::Window(None)) {
                // keep processing remaining events; window closure handled by caller
            }
        }
    }
    pub(crate) fn tray_update(&mut self, s: &Snapshot, hidden: bool) {
        self.tray_available = self.tray_available || self.platform.available;
        self.platform.update(s, self.lang, hidden);
    }
    pub(crate) fn needs_poll(&self, s: &Snapshot) -> bool {
        self.engine.active()
            || self.scan.is_some()
            || self.loading.is_some()
            || self.vault.is_some()
            || self.trusted != s.trusted
            || self.pending_switch.is_some()
            || self.profile_dirty_since.is_some()
            || !s.profile_id.is_empty()
                && (s.settings.gain, s.settings.volume, s.settings.profile)
                    != self.profile_saved_audio
            || self.retest
            || self.retest_wait
    }
    pub(crate) fn confirm_exit(&self, s: &Snapshot) -> bool {
        s.any_online() || self.platform_busy(s)
    }
    fn persistence_ok(&self) -> bool {
        !self.temporary
    }
    fn save_on_ui(&mut self) {
        if self.persistence_ok() {
            self.save();
        }
    }
    fn quick_stop_row(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, w: f32) {
        let labels = [
            (
                self.t("tray.stop_mic"),
                Action::StopDirection(Mode::Mic),
                s.mic.phase.busy() || s.mic.requested || s.mic.outgoing,
            ),
            (
                self.t("tray.pause_spk"),
                Action::StopDirection(Mode::Speakers),
                s.speakers.phase.busy() || s.speakers.requested || s.speakers.outgoing,
            ),
        ];
        ui.horizontal_wrapped(|ui| {
            for (label, cmd, enabled) in labels {
                ui.add_enabled_ui(enabled, |ui| {
                    if p.action(ui, &label, false, (w - 12.) / 2.).clicked() {
                        self.retest = false;
                        self.engine.dispatch(cmd.clone());
                    }
                });
            }
        });
        self.stop_all_btn(ui, p, s, w);
    }
    fn stop_all_btn(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, width: f32) {
        let enabled = s.mic.phase.busy()
            || s.speakers.phase.busy()
            || s.mic.requested
            || s.speakers.requested
            || s.mic.outgoing
            || s.speakers.outgoing;
        ui.add_enabled_ui(enabled, |ui| {
            if p.danger(ui, &self.t("controls.stop_all"), width).clicked() {
                self.retest = false;
                self.retest_wait = false;
                self.engine.dispatch(Action::StopAll);
            }
        });
    }
    fn settings_help_tab(&self, ui: &mut Ui, p: &Palette) {
        ui.label(visual::title(self.t("help.usage_title"), 16.));
        ui.add(Label::new(self.t("help.usage")).wrap());
        ui.separator();
        ui.label(visual::title(self.t("help.problems_title"), 16.));
        for (title_key, text_key) in [
            ("help.problem_connect_title", "help.problem_connect"),
            ("help.problem_vpn_title", "help.problem_vpn"),
            ("help.problem_audio_title", "help.problem_audio"),
            ("help.problem_tether_title", "help.problem_tether"),
        ] {
            ui.label(RichText::new(self.t(title_key)).strong());
            ui.add(Label::new(self.t(text_key)).wrap());
            ui.add_space(4.);
        }
        ui.separator();
        ui.label(p.hint(self.t("help.offline_note")));
    }
    fn settings_about_tab(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, logo: &TextureHandle) {
        ui.horizontal(|ui| {
            ui.add(
                Image::new(logo)
                    .fit_to_exact_size(vec2(68., 68.))
                    .corner_radius(16),
            );
            ui.add_space(6.);
            ui.vertical(|ui| {
                ui.label(visual::title(APP_ID, 25.));
                ui.label(p.hint(self.tf(
                    "set.version",
                    &[if cfg!(windows) {
                        "Windows".into()
                    } else {
                        "Linux".into()
                    }],
                )));
            });
        });
        ui.add_space(2.);
        ui.add(Label::new(self.t("set.about_desc")).wrap());
        ui.separator();
        ui.label(visual::title(self.t("set.about_components_title"), 16.));
        ui.add(Label::new(self.t("set.about_components")).wrap());
        ui.separator();
        ui.label(visual::title(self.t("set.about_author_title"), 16.));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("leocallidus").strong());
            ui.label(p.hint("·"));
            ui.hyperlink_to(
                "https://github.com/leocallidus",
                "https://github.com/leocallidus",
            );
        });
        ui.label(p.hint(self.t("set.about_created")));
        ui.separator();
        ui.label(visual::title(self.t("set.about_service"), 16.));
        if ui.button(self.t("set.save_report")).clicked() {
            self.open_report();
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(self.t("history.save")).clicked() {
                self.dlg = None;
                self.open_save_preview();
            }
            if ui.button(self.t("history.open")).clicked() {
                self.open_history();
            }
        });
        if ui.button(self.t("device.repair")).clicked() {
            if self.engine.active() && s.any_online() {
                if s.mode == Mode::Mic {
                    self.engine.dispatch(Action::Change(Mode::Mic));
                } else {
                    self.engine.dispatch(Action::Change(Mode::Speakers));
                }
            } else {
                self.set_message("route.missing");
            }
        }
        ui.label(p.hint(self.t("set.about_note")));
        ui.label(p.hint(self.t("conn.hint_usb")));
    }
    fn settings_dialog(
        &mut self,
        ui: &mut Ui,
        ctx: &Context,
        p: &Palette,
        s: &Snapshot,
        logo: &TextureHandle,
    ) {
        let w = visual::dialog_width(ui, 520.);
        ui.set_width(w);
        ui.label(p.heading(self.t("dlg.prefs")));
        self.quick_stop_row(ui, p, s, w);
        ui.separator();
        let tab_labels = [
            self.t("set.tab.connection"),
            self.t("set.tab.sound"),
            self.t("set.tab.appearance"),
            self.t("set.tab.controls"),
            self.t("set.tab.trust"),
            self.t("set.tab.help"),
            self.t("set.tab.about"),
        ];
        let labels_ref: Vec<&str> = tab_labels.iter().map(String::as_str).collect();
        if let Some(i) = p.tabs(ui, &labels_ref, self.settings_tab)
            && i != self.settings_tab
        {
            self.settings_tab = i;
            self.settings_reset_scroll = true;
        }
        let used = ui.min_rect().height();
        let max_content = (ui.ctx().content_rect().height() - 74. - used - 110.).clamp(24., 360.);
        let mut scroll = ScrollArea::vertical()
            .id_salt("settings_content")
            .min_scrolled_height(24.)
            .max_height(max_content);
        if self.settings_reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.);
            self.settings_reset_scroll = false;
        }
        scroll.show(ui, |ui| match self.settings_tab {
            0 => {
                ui.label(p.hint(self.t("set.adb_hint")));
                ui.label(p.hint(self.t("set.adb_label")));
                let find_label = self.t("set.adb_find");
                let field_w = (ui.available_width() - 140.).max(120.);
                let mut find_clicked = false;
                ui.horizontal(|ui| {
                    ui.add(TextEdit::singleline(&mut self.prefs.adb).desired_width(field_w));
                    if ui.add_sized([130., 28.], Button::new(find_label)).clicked() {
                        find_clicked = true;
                    }
                });
                if find_clicked {
                    match bm_desktop_common::adb::locate_adb() {
                        Some(path) => {
                            self.prefs.adb = path.clone();
                            self.adb_note = self.tf("set.adb_found", &[path]);
                        }
                        None => self.adb_note = self.t("set.adb_not_found"),
                    }
                }
                if !self.adb_note.is_empty() {
                    ui.label(p.hint(&self.adb_note));
                }
                // ADB device discovery itself stays on the explicit button
                // in the legacy USB-with-ADB connection panel.
            }
            1 => {
                ui.label(p.hint(self.t("set.sound_note")));
                let mut gain = s.settings.gain;
                ui.horizontal(|ui| {
                    ui.label(self.t("controls.gain"));
                    let gap = ui.spacing().item_spacing.x;
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - 86. - 72. - gap * 2.).max(60.);
                    if ui
                        .add(Slider::new(&mut gain, -12..=24).show_value(false))
                        .changed()
                    {
                        if s.any_online() {
                            self.engine.dispatch(Action::Gain(gain));
                        } else {
                            let mut next = s.settings;
                            next.gain = gain;
                            self.engine.settings(next);
                        }
                    }
                    ui.allocate_ui_with_layout(
                        vec2(86., 22.),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.label(
                                RichText::new(i18n::fmt_db(self.lang, gain as f32)).monospace(),
                            );
                        },
                    );
                    if ui
                        .add_sized(
                            [72., 24.],
                            Button::new(RichText::new(self.t("nav.reset")).size(13.)),
                        )
                        .clicked()
                    {
                        if s.any_online() {
                            self.engine.dispatch(Action::Gain(0));
                        } else {
                            let mut next = s.settings;
                            next.gain = 0;
                            self.engine.settings(next);
                        }
                    }
                });
                let mut volume = s.settings.volume;
                ui.horizontal(|ui| {
                    ui.label(self.t("controls.volume"));
                    let gap = ui.spacing().item_spacing.x;
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - 86. - 72. - gap * 2.).max(60.);
                    if ui
                        .add(Slider::new(&mut volume, 0..=100).show_value(false))
                        .changed()
                    {
                        if s.any_online() {
                            self.engine.dispatch(Action::Volume(volume));
                        } else {
                            let mut next = s.settings;
                            next.volume = volume;
                            self.engine.settings(next);
                        }
                    }
                    ui.allocate_ui_with_layout(
                        vec2(86., 22.),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.label(RichText::new(format!("{volume} %")).monospace());
                        },
                    );
                    if ui
                        .add_sized(
                            [72., 24.],
                            Button::new(RichText::new(self.t("nav.reset")).size(13.)),
                        )
                        .clicked()
                    {
                        if s.any_online() {
                            self.engine.dispatch(Action::Volume(80));
                        } else {
                            let mut next = s.settings;
                            next.volume = 80;
                            self.engine.settings(next);
                        }
                    }
                });
                let profiles = [
                    self.t("profile.auto"),
                    self.t("profile.fast"),
                    self.t("profile.stable"),
                ];
                if let Some(i) = p.tabs(
                    ui,
                    &[&profiles[0], &profiles[1], &profiles[2]],
                    (s.settings.profile.clamp(1, 3) - 1) as usize,
                ) {
                    let next_profile = i as i32 + 1;
                    if s.any_online() {
                        self.engine.dispatch(Action::Profile(next_profile));
                    } else {
                        let mut next = s.settings;
                        next.profile = next_profile;
                        self.engine.settings(next);
                    }
                }
            }
            2 => {
                ui.label(self.t("set.theme"));
                let themes = [
                    self.t("theme.system"),
                    self.t("theme.light"),
                    self.t("theme.dark"),
                ];
                if let Some(i) = p.tabs(
                    ui,
                    &[&themes[0], &themes[1], &themes[2]],
                    self.prefs.theme as usize,
                ) {
                    self.prefs.theme = i as u8;
                    self.theme(ctx);
                }
                let reduced_label = self.t("set.reduced_motion");
                if ui
                    .checkbox(&mut self.prefs.reduced_motion, reduced_label)
                    .changed()
                {
                    self.theme(ctx);
                }
                ui.separator();
                ui.label(self.t("set.language"));
                let langs = [self.t("lang.system"), self.t("lang.ru"), self.t("lang.en")];
                let cur_lang = match self.prefs.language.as_str() {
                    "ru" => 1,
                    "en" => 2,
                    _ => 0,
                };
                if let Some(i) = p.tabs(ui, &[&langs[0], &langs[1], &langs[2]], cur_lang) {
                    let pref = ["system", "ru", "en"][i];
                    self.set_language(pref);
                }
                ui.separator();
                ui.label(self.t("set.layout"));
                let layouts = [
                    self.t("layout.standard"),
                    self.t("layout.compact"),
                    self.t("layout.diagnostics"),
                ];
                let cur_layout = match self.layout {
                    ViewLayout::Standard => 0,
                    ViewLayout::Compact => 1,
                    ViewLayout::Diagnostics => 2,
                };
                if let Some(i) = p.tabs(ui, &[&layouts[0], &layouts[1], &layouts[2]], cur_layout) {
                    self.layout = [
                        ViewLayout::Standard,
                        ViewLayout::Compact,
                        ViewLayout::Diagnostics,
                    ][i];
                    self.prefs.layout = self.layout.as_pref().into();
                }
                ui.separator();
                let close_label = self.t("set.close_to_tray");
                if ui
                    .checkbox(&mut self.prefs.close_to_tray, close_label)
                    .changed()
                {
                    self.save_on_ui();
                }
                ui.add(Label::new(p.hint(self.t("set.close_to_tray_hint"))).wrap());
                if !self.tray_available {
                    ui.label(p.hint(self.t("set.close_to_tray_off")));
                }
            }
            3 => {
                ui.label(p.hint(self.t("set.shortcuts_hint")));
                let mut enabled = self.prefs.shortcuts.enabled;
                if ui
                    .checkbox(&mut enabled, self.t("set.shortcuts_enabled"))
                    .changed()
                {
                    self.prefs.shortcuts.enabled = enabled;
                    self.sync_hotkeys();
                    self.save_on_ui();
                }
                if !self.platform.hotkeys_available() {
                    ui.colored_label(p.alert, self.t("shortcut.err.unavailable"));
                }
                if let Some(idx) = self.hotkeys.capture {
                    ui.colored_label(
                        p.warn,
                        format!(
                            "{}: {}",
                            self.t(shortcuts::ACTIONS[idx]),
                            self.t("set.shortcuts_capture")
                        ),
                    );
                }
                for (i, action) in shortcuts::ACTIONS.iter().enumerate() {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(visual::title(self.t(&format!("shortcut.{action}")), 15.));
                        let bound = self
                            .prefs
                            .shortcuts
                            .bindings
                            .get(*action)
                            .cloned()
                            .unwrap_or_else(|| self.t("set.shortcuts_none"));
                        ui.label(RichText::new(bound).monospace().color(p.mint));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(p.hint(self.shortcut_status_text(i)));
                        let assigning = self.hotkeys.capture == Some(i);
                        if ui
                            .add_enabled(!assigning, Button::new(self.t("set.shortcuts_assign")))
                            .clicked()
                        {
                            self.hotkeys.capture = Some(i);
                            self.hotkeys.last_error = None;
                        }
                        let has_binding = self.prefs.shortcuts.bindings.contains_key(*action);
                        if ui
                            .add_enabled(has_binding, Button::new(self.t("set.shortcuts_clear")))
                            .clicked()
                        {
                            self.prefs.shortcuts.bindings.remove(*action);
                            self.hotkeys.capture = None;
                            self.sync_hotkeys();
                            self.save_on_ui();
                        }
                    });
                }
                if let Some(err) = self.hotkeys.last_error {
                    ui.colored_label(p.alert, self.t(&shortcut_error_key(err)));
                }
                if ui.button(self.t("set.shortcuts_reset")).clicked() {
                    self.prefs.shortcuts.bindings.clear();
                    self.prefs.shortcuts.enabled = false;
                    self.hotkeys.capture = None;
                    self.sync_hotkeys();
                    self.save_on_ui();
                }
                ui.label(p.hint(self.t("set.shortcuts_hint")));
            }
            4 => {
                ui.label(self.t("conn.trusted"));
                if !s.profile_alias.is_empty() {
                    ui.label(visual::title(
                        format!("{} · {}", s.profile_alias, self.t("profiles.title")),
                        16.,
                    ));
                }
                ui.label(p.hint(self.t(if s.trusted {
                    "set.trust_ok"
                } else {
                    "set.trust_none"
                })));
                if self.trust_saved {
                    ui.label(p.hint(self.t("pair.saved")));
                }
                ui.label(p.hint(self.t("dlg.forget_details")));
                if s.trusted && ui.button(self.t("set.forget")).clicked() {
                    if !s.profile_id.is_empty() {
                        self.dlg = Some(Dialog::ForgetProfile(s.profile_id.clone()));
                    } else {
                        self.dlg = Some(Dialog::Forget);
                    }
                }
            }
            5 => self.settings_help_tab(ui, p),
            6 => self.settings_about_tab(ui, p, s, logo),
            _ => {}
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if p.action(ui, &self.t("nav.apply"), true, 160.).clicked() {
                if self.prefs.layout != self.layout.as_pref() {
                    self.layout = ViewLayout::from_pref(&self.prefs.layout);
                }
                self.save_on_ui();
                self.dlg = None;
            }
            if ui.button(self.t("nav.cancel")).clicked() {
                self.dlg = None;
            }
        });
    }
    fn dialogs(&mut self, ctx: &Context, s: &Snapshot, p: &Palette, logo: &TextureHandle) {
        let Some(dlg) = self.dlg.clone() else { return };
        let id = Id::unique("dialog");
        // Keep the top edge fixed so changing dialog height (tabs, errors)
        // never shifts the whole dialog around the screen.
        let area = Modal::default_area(id).anchor(Align2::CENTER_TOP, vec2(0., 16.));
        let modal = Modal::new(id).area(area).frame(p.card()).show(ctx, |ui| {
            p.setup(ui, self.prefs.reduced_motion);
            match dlg.clone() {
                Dialog::Prefs => self.settings_dialog(ui, ctx, p, s, logo),
                Dialog::Export => {
                    let w = visual::dialog_width(ui, 430.);
                    ui.set_width(w);
                    ui.label(p.heading(self.t("dlg.export")));
                    let list_h = (ui.ctx().content_rect().height() - 300.).clamp(60., 220.);
                    ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                        ui.monospace(&self.report);
                    });
                    ui.label(p.hint(self.t("dlg.export_preview_hint")));
                    ui.label(p.hint(self.t("dlg.export_path")));
                    ui.add(TextEdit::singleline(&mut self.path).desired_width(f32::INFINITY));
                    if p.action(ui, &self.t("dlg.save_report"), true, w).clicked() {
                        if config::export(&self.path, &self.report).is_ok() {
                            self.set_message("dlg.export_ok");
                        } else {
                            self.set_message("export.failed");
                        }
                        self.dlg = None;
                    }
                    if ui.button(self.t("nav.cancel")).clicked() {
                        self.dlg = None;
                    }
                }
                Dialog::Test => {
                    let w = visual::dialog_width(ui, 410.);
                    ui.set_width(w);
                    let mic = self.test_mode == Mode::Mic;
                    ui.label(p.heading(self.t(if mic {
                        "dlg.test_title_mic"
                    } else {
                        "dlg.test_title_spk"
                    })));
                    ui.label(if mic {
                        self.t("probe.desc_mic")
                    } else {
                        self.t("probe.desc_spk")
                    });
                    if (s.mic.phase.active() || s.speakers.phase.active()) && mic {
                        ui.colored_label(p.alert, self.t("probe.desc_mic_duplex"));
                    }
                    if p.action(ui, &self.t("dlg.test_confirm"), true, w).clicked() {
                        self.dlg = None;
                        let any_active = s.mic.phase.active() || s.speakers.phase.active();
                        if any_active || s.mic.phase == Phase::Review {
                            self.retest = true;
                            self.engine.dispatch(Action::StopAll);
                        } else if s.mode != self.test_mode {
                            self.engine.dispatch(Action::Change(self.test_mode));
                            self.retest_wait = true;
                        } else {
                            self.engine.dispatch(Action::Test);
                        }
                    }
                }
                Dialog::Close => {
                    let w = visual::dialog_width(ui, 390.);
                    ui.set_width(w);
                    ui.label(p.heading(self.t("dlg.close_title")));
                    ui.label(self.t("dlg.close_details"));
                    if self.platform_busy(s) {
                        ui.colored_label(p.alert, self.t("dlg.player_warning"));
                    }
                    if self.tray_available && ui.button(self.t("dlg.minimize_tray")).clicked() {
                        self.dlg = None;
                        self.minimize(ctx);
                    }
                    if p.action(ui, &self.t("dlg.stop_and_exit"), true, w)
                        .clicked()
                    {
                        self.dlg = None;
                        self.engine.dispatch(Action::Disconnect);
                        self.finish_window(ctx, Destination::Exit);
                    }
                }
                Dialog::Disconnect => {
                    let w = visual::dialog_width(ui, 390.);
                    ui.set_width(w);
                    ui.label(p.heading(self.t("dlg.disconnect_title")));
                    ui.label(self.t("dlg.disconnect_details"));
                    if self.platform_busy(s) {
                        ui.colored_label(p.alert, self.t("dlg.player_warning"));
                    }
                    if p.action(ui, &self.t("dlg.disconnect_button"), true, w)
                        .clicked()
                    {
                        self.dlg = None;
                        self.engine.dispatch(Action::Disconnect);
                    }
                }
                Dialog::Forget => {
                    let w = visual::dialog_width(ui, 390.);
                    ui.set_width(w);
                    ui.label(p.heading(self.t("dlg.forget_title")));
                    ui.label(self.t("dlg.forget_details"));
                    if p.action(ui, &self.t("dlg.forget_button"), true, w)
                        .clicked()
                    {
                        self.dlg = None;
                        self.engine.dispatch(Action::Forget);
                        self.reset_pair_audio_settings();
                        self.refresh_profiles();
                        self.save_on_ui();
                    }
                }
                Dialog::History => self.history_dialog(ui, p, s, true),
                Dialog::SavePreview => self.save_preview_dialog(ui, p, s),
                Dialog::RenameProfile(id, rev) => self.rename_profile_dialog(ui, p, &id, rev),
                Dialog::ForgetProfile(id) => self.forget_profile_dialog(ui, p, &id),
                Dialog::SwitchProfile(id) => self.switch_profile_dialog(ui, p, s, &id),
                Dialog::ReplaceTrust(id, rev) => self.replace_trust_dialog(ui, p, &id, rev),
                Dialog::DeleteConfirm => self.history_delete_dialog(ui, p, s),
            }
            if self.dlg.as_ref() == Some(&dlg)
                && !matches!(
                    dlg,
                    Dialog::Prefs
                        | Dialog::Export
                        | Dialog::Test
                        | Dialog::History
                        | Dialog::SavePreview
                        | Dialog::RenameProfile(_, _)
                        | Dialog::ForgetProfile(_)
                        | Dialog::SwitchProfile(_)
                        | Dialog::ReplaceTrust(_, _)
                        | Dialog::DeleteConfirm
                )
                && ui.button(self.t("nav.cancel")).clicked()
            {
                self.dlg = None;
            }
        });
        if modal.should_close() && self.hotkeys.capture.is_none() {
            if self.dlg == Some(Dialog::Prefs) {
                self.save_on_ui();
            }
            self.dlg = None;
        }
    }
    pub(crate) fn draw(&mut self, ui: &mut Ui, logo: &TextureHandle, s: &Snapshot) {
        let ctx = ui.ctx().clone();
        self.apply_shortcut_capture(&ctx);
        // Local Ctrl+M mutes the microphone only, never while typing/capturing.
        let typing = ctx.memory(|m| m.focused().is_some()) || ctx.egui_wants_keyboard_input();
        if local_mute_allowed(typing, self.hotkeys.capture.is_some())
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::M))
        {
            self.retest = false;
            self.engine.dispatch(Action::StopDirection(Mode::Mic));
        }
        if self.hotkeys.capture.is_none()
            && ctx.input(|i| i.key_pressed(Key::Escape))
            && self.dlg.is_some()
            && !self
                .dlg
                .as_ref()
                .is_some_and(|d| matches!(d, Dialog::Prefs | Dialog::Export))
        {
            self.dlg = None;
        }
        let p = Palette::new(ctx.theme() == Theme::Dark);
        let size = ui.available_size();
        if size.x >= 480. && size.y >= 420. {
            self.prefs.size = [size.x.round(), size.y.round()];
        }
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(20, 14)),
            )
            .show(ui, |ui| {
                p.setup(ui, self.prefs.reduced_motion);
                self.toolbar(ui, &p, s, logo);
                ui.separator();
                let message = self.message_text();
                if !message.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(p.violet, &message);
                        if ui.small_button(self.t("nav.close")).clicked() {
                            self.message_code.clear();
                        }
                    });
                }
                if s.phase.online() || s.any_online() {
                    self.controls(ui, &p, s);
                } else {
                    self.connection(ui, &p, s);
                }
            });
        self.dialogs(&ctx, s, &p, logo);
    }
    fn toolbar(&mut self, ui: &mut Ui, p: &Palette, s: &Snapshot, logo: &TextureHandle) {
        ui.horizontal(|ui| {
            ui.add(
                Image::new(logo)
                    .fit_to_exact_size(vec2(34., 34.))
                    .corner_radius(10),
            );
            if !self.tray_available || !s.phase.online() || ui.available_width() >= 420. {
                ui.label(visual::title(APP_ID, 22.));
            }
            if ui.available_width() > 430. {
                ui.add_space(8.);
                let online = s.phase.online() || s.any_online();
                let color = if online { p.mint } else { p.sub };
                let status: String = if online {
                    let label = match s.transport {
                        TransportKind::WifiLan => self.t("transport.wifi_lan"),
                        TransportKind::UsbAdb => self.t("transport.usb_adb"),
                        TransportKind::UsbNetwork => self.t("transport.usb_network"),
                    };
                    if s.peer_name.is_empty() {
                        label
                    } else {
                        format!("{label} · {}", s.peer_name)
                    }
                } else if s.phase == Phase::Failed {
                    self.t("status.failed")
                } else if self.engine.active() {
                    self.t("status.connecting")
                } else {
                    self.t("status.offline")
                };
                let (dot, _) = ui.allocate_exact_size(vec2(7., 7.), Sense::hover());
                ui.painter().circle_filled(dot.center(), 3.5, color);
                ui.add(Label::new(RichText::new(status).size(14.).color(color)).truncate());
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(self.t("nav.settings")).clicked() {
                    self.adb_note.clear();
                    self.settings_reset_scroll = true;
                    self.dlg = Some(Dialog::Prefs);
                }
                if (s.phase.online() || s.any_online())
                    && ui.button(self.t("nav.disconnect")).clicked()
                {
                    self.dlg = Some(Dialog::Disconnect);
                }
            });
        });
    }
    pub(crate) fn shutdown(&mut self) {
        self.sync_hotkeys();
        for i in 0..4 {
            if self.hotkeys.active[i].is_some() {
                self.platform.unregister_hotkey(platform::hotkey_slot_id(i));
                self.hotkeys.active[i] = None;
            }
        }
        self.engine.dispatch(Action::Disconnect);
        let t = Instant::now();
        while self.engine.active() && t.elapsed() < Duration::from_secs(4) {
            thread::sleep(Duration::from_millis(15))
        }
        self.persist_profile_audio();
        self.save();
        self.platform.shutdown();
    }
}

/// Local Ctrl+M is allowed only when no text field has focus/composition and
/// the shortcut editor is not capturing keys. It can only mute the microphone.
fn local_mute_allowed(typing_or_focused: bool, capturing_shortcut: bool) -> bool {
    !typing_or_focused && !capturing_shortcut
}

fn egui_key_to_code(key: Key) -> Option<shortcuts::KeyCode> {
    use shortcuts::KeyCode as K;
    Some(match key {
        Key::A => K::Letter('A'),
        Key::B => K::Letter('B'),
        Key::C => K::Letter('C'),
        Key::D => K::Letter('D'),
        Key::E => K::Letter('E'),
        Key::F => K::Letter('F'),
        Key::G => K::Letter('G'),
        Key::H => K::Letter('H'),
        Key::I => K::Letter('I'),
        Key::J => K::Letter('J'),
        Key::K => K::Letter('K'),
        Key::L => K::Letter('L'),
        Key::M => K::Letter('M'),
        Key::N => K::Letter('N'),
        Key::O => K::Letter('O'),
        Key::P => K::Letter('P'),
        Key::Q => K::Letter('Q'),
        Key::R => K::Letter('R'),
        Key::S => K::Letter('S'),
        Key::T => K::Letter('T'),
        Key::U => K::Letter('U'),
        Key::V => K::Letter('V'),
        Key::W => K::Letter('W'),
        Key::X => K::Letter('X'),
        Key::Y => K::Letter('Y'),
        Key::Z => K::Letter('Z'),
        Key::Num0 => K::Digit('0'),
        Key::Num1 => K::Digit('1'),
        Key::Num2 => K::Digit('2'),
        Key::Num3 => K::Digit('3'),
        Key::Num4 => K::Digit('4'),
        Key::Num5 => K::Digit('5'),
        Key::Num6 => K::Digit('6'),
        Key::Num7 => K::Digit('7'),
        Key::Num8 => K::Digit('8'),
        Key::Num9 => K::Digit('9'),
        Key::F1 => K::Function(1),
        Key::F2 => K::Function(2),
        Key::F3 => K::Function(3),
        Key::F4 => K::Function(4),
        Key::F5 => K::Function(5),
        Key::F6 => K::Function(6),
        Key::F7 => K::Function(7),
        Key::F8 => K::Function(8),
        Key::F9 => K::Function(9),
        Key::F10 => K::Function(10),
        Key::F11 => K::Function(11),
        Key::F12 => K::Function(12),
        Key::F13 => K::Function(13),
        Key::F14 => K::Function(14),
        Key::F15 => K::Function(15),
        Key::F16 => K::Function(16),
        Key::F17 => K::Function(17),
        Key::F18 => K::Function(18),
        Key::F19 => K::Function(19),
        Key::F20 => K::Function(20),
        Key::Home => K::Home,
        Key::End => K::End,
        Key::PageUp => K::PageUp,
        Key::PageDown => K::PageDown,
        Key::Insert => K::Insert,
        Key::Delete => K::Delete,
        Key::ArrowUp => K::Up,
        Key::ArrowDown => K::Down,
        Key::ArrowLeft => K::Left,
        Key::ArrowRight => K::Right,
        _ => return None,
    })
}
fn shortcut_error_key(e: ShortcutError) -> String {
    match e {
        ShortcutError::Empty => "shortcut.err.empty",
        ShortcutError::NoMainKey => "shortcut.err.no_main_key",
        ShortcutError::SinglePrintable => "shortcut.err.single_key",
        ShortcutError::NeedsNonShiftModifier => "shortcut.err.needs_modifier",
        ShortcutError::ReservedLocal => "shortcut.err.reserved_local",
        ShortcutError::ReservedOs => "shortcut.err.reserved_os",
        ShortcutError::Unknown => "shortcut.err.unknown",
        ShortcutError::Duplicate => "shortcut.err.duplicate",
        ShortcutError::InvalidAction => "shortcut.err.invalid_action",
        ShortcutError::Unavailable => "shortcut.err.unavailable",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct IdlePlatform;
    impl bm_session::Platform for IdlePlatform {}

    #[test]
    fn android_bridge_transport_serializes_as_snake_case_names() {
        let mut s = Snapshot::default();
        assert_eq!(
            serde_json::to_value(&s).unwrap().get("transport"),
            Some(&serde_json::json!("wifi_lan"))
        );
        s.transport = TransportKind::UsbAdb;
        assert_eq!(
            serde_json::to_value(&s).unwrap().get("transport"),
            Some(&serde_json::json!("usb_adb"))
        );
        s.transport = TransportKind::UsbNetwork;
        assert_eq!(
            serde_json::to_value(&s).unwrap().get("transport"),
            Some(&serde_json::json!("usb_network"))
        );
    }

    #[test]
    fn adb_errors_are_classified_in_russian_and_english() {
        for (msg, want) in [
            ("adb не найден в PATH", "usb.adb_missing"),
            ("not found", "usb.adb_missing"),
            ("adb не ответил за 3 s", "usb.timeout"),
            ("timeout", "usb.timeout"),
            ("порт занят", "usb.busy"),
            ("port busy", "usb.busy"),
            ("unauthorized", "usb.unauthorized"),
            ("offline", "usb.offline"),
            ("что-то ещё", "usb.no_device"),
        ] {
            assert_eq!(Desktop::adb_code(&anyhow::anyhow!(msg)), want, "{msg}");
        }
    }

    #[test]
    fn desktop_sources_have_no_mojibake_markers() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        // Escaped so this test file itself never contains the markers it rejects.
        let bad = [
            "\u{432}\u{0402}",
            "\u{432}\u{20ac}",
            "\u{412}\u{00b7}",
            "\u{420}\u{0405}\u{420}\u{00b5}",
            "\u{420}\u{0455}\u{421}\u{201a}",
            "\u{420}\u{0457}\u{420}\u{0455}\u{421}\u{0402}",
        ];
        let mut stack = vec![dir];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(".old"))
                {
                    continue;
                }
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for marker in bad {
                        assert!(
                            !text.contains(marker),
                            "{} contains {marker:?}",
                            path.display()
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn layout_and_key_mapping_roundtrip() {
        for l in [
            ViewLayout::Standard,
            ViewLayout::Compact,
            ViewLayout::Diagnostics,
        ] {
            assert_eq!(ViewLayout::from_pref(l.as_pref()), l);
        }
        assert_eq!(ViewLayout::from_pref("unknown"), ViewLayout::Standard);
        assert_eq!(
            egui_key_to_code(Key::M),
            Some(shortcuts::KeyCode::Letter('M'))
        );
        assert_eq!(
            egui_key_to_code(Key::Num7),
            Some(shortcuts::KeyCode::Digit('7'))
        );
        assert_eq!(
            egui_key_to_code(Key::F11),
            Some(shortcuts::KeyCode::Function(11))
        );
        assert_eq!(egui_key_to_code(Key::Tab), None);
        assert_eq!(platform::hotkey_slot_action(1), Some("mic.mute"));
        assert_eq!(platform::hotkey_slot_action(4), Some("window.show"));
        assert_eq!(platform::hotkey_action_slot("audio.stop_all"), Some(2));
        // Local Ctrl+M never fires while typing/composing or capturing a shortcut.
        assert!(!local_mute_allowed(true, false));
        assert!(!local_mute_allowed(false, true));
        assert!(local_mute_allowed(false, false));
    }

    #[test]
    fn shortcut_and_tray_actions_never_start_audio_without_a_session() {
        let engine = Engine::new(Arc::new(IdlePlatform));
        for action in ["mic.mute", "speakers.pause", "audio.stop_all"] {
            let ev = platform::PlatformEvent::Hotkey(1);
            platform::dispatch_action(&engine, &ev, Some(action));
        }
        platform::dispatch_action(&engine, &platform::PlatformEvent::StopMic, None);
        platform::dispatch_action(&engine, &platform::PlatformEvent::PauseSpeakers, None);
        platform::dispatch_action(&engine, &platform::PlatformEvent::StopAll, None);
        let s = engine.snapshot();
        assert!(!s.mic.phase.active() && !s.speakers.phase.active());
        assert_eq!(engine.audio.gate_dir(Mode::Mic), 0);
        assert_eq!(engine.audio.gate_dir(Mode::Speakers), 0);
        assert!(!s.trusted);
        // window.show is handled by UI, not an audio start.
        assert!(!platform::dispatch_action(
            &engine,
            &platform::PlatformEvent::Hotkey(4),
            Some("window.show")
        ));
    }

    fn android_string_keys(path: &std::path::Path) -> BTreeMap<String, String> {
        let text = std::fs::read_to_string(path).unwrap();
        let mut map = BTreeMap::new();
        let mut rest = text.as_str();
        while let Some(pos) = rest.find("<string name=\"") {
            let after = &rest[pos + "<string name=\"".len()..];
            let Some(q) = after.find('"') else { break };
            let key = after[..q].to_string();
            let Some(gt) = after.find('>') else { break };
            let Some(end) = after[gt..].find("</string>") else {
                break;
            };
            let value = after[gt + 1..gt + end].to_string();
            map.insert(key, value);
            rest = &after[gt + end + "</string>".len()..];
        }
        map
    }

    #[test]
    fn android_ru_en_catalogs_have_identical_keys_and_required_notices() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ru = android_string_keys(
            &root.join("../../apps/android/app/src/main/res/values/strings.xml"),
        );
        let en = android_string_keys(
            &root.join("../../apps/android/app/src/main/res/values-en/strings.xml"),
        );
        assert!(ru.len() > 180, "RU keys {}", ru.len());
        assert_eq!(
            ru.keys().collect::<Vec<_>>(),
            en.keys().collect::<Vec<_>>(),
            "RU/EN key sets differ"
        );
        for (k, v) in &ru {
            assert!(!v.trim().is_empty(), "empty RU {k}");
        }
        for (k, v) in &en {
            assert!(!v.trim().is_empty(), "empty EN {k}");
        }
        // Placeholder counts must match between RU and EN.
        for key in ru.keys() {
            let count = |s: &str| s.matches("%1$").count() + s.matches("%2$").count();
            assert_eq!(
                count(&ru[key]),
                count(&en[key]),
                "placeholder mismatch {key}"
            );
        }
        // Android Resources.getString(id, args) passes these strings to
        // java.util.Formatter: a bare '%' (e.g. "%1$s %") crashes Compose.
        fn check_android_format(key: &str, s: &str) {
            let b = s.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] != b'%' {
                    i += 1;
                    continue;
                }
                if i + 1 < b.len() && b[i + 1] == b'%' {
                    i += 2;
                    continue;
                }
                let start = i;
                i += 1;
                let digits = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                assert!(i > digits, "{key}: bare % in {s:?}");
                assert!(
                    i < b.len() && b[i] == b'$',
                    "{key}: positional marker missing in {s:?}"
                );
                i += 1;
                assert!(
                    i < b.len() && (b[i] == b's' || b[i] == b'd'),
                    "{key}: unsupported conversion in {:?}",
                    &s[start..]
                );
                i += 1;
            }
        }
        for key in ru.keys() {
            check_android_format(key, &ru[key]);
            check_android_format(key, &en[key]);
        }
        let codes = [
            "link.ready",
            "mic.muted",
            "mic.pending",
            "spk.wait",
            "spk.paused",
            "duplex.route_changed",
            "duplex.wired_only",
            "duplex.not_eligible",
            "duplex.incompatible",
            "duplex.wait_phone",
            "duplex.wait_pc",
            "duplex.cancelled",
            "duplex.request_timeout",
            "audio.waiting_phone",
            "audio.waiting_pc",
            "audio.stopping.release",
            "audio.stopping.confirm",
            "audio.held",
            "audio.fault",
            "speakers.confirm_phone",
            "test.confirm_phone",
            "pair.code_expired",
            "pair.too_many",
            "pair.code_invalid",
            "pair.key_changed",
            "pair.failed",
            "link.recovering",
            "link.error",
            "route.missing",
            "route.version",
            "probe.no_output",
            "probe.denied",
            "probe.failed",
            "storage.unavailable",
            "storage.corrupt",
            "usb.channel_missing",
            "usb.adb_missing",
            "conn.manual_address",
            "link.busy",
            "launch.open_app",
            "launch.schema",
            "launch.unavailable",
            "launch.permission_pending",
            "launch.ask_pc_add",
            "launch.duplex_unavailable",
            "launch.route_unverified",
            "launch.busy",
            "launch.ask_pc",
            "launch.consent_done",
            "launch.hidden",
            "launch.expired",
            "launch.stale",
            "launch.mic_denied",
            "launch.service_failed",
            "error.pc_not_found",
            "error.lan_denied",
            "error.pair_unavailable",
            "usb_net.waiting",
            "usb_net.multiple",
            "usb_net.unverified",
            "usb_net.permission",
            "usb_net.lost",
            "usb_net.port_busy",
            "pair.mismatch",
            "pair.temporary",
            "pair.limit",
            "pair.remove_pending",
            "pair.secret_missing",
            "pair.confirm_again",
            "pair.cleanup_pending",
            "pair.saved",
            "pair.removed",
            "pair.enter_code_new",
            "history.saved",
            "history.deleted",
            "history.no_data",
            "history.peer_unsupported",
            "history.delete_partial",
            "history.too_large",
            "history.full",
            "history.corrupt",
            "history.not_found",
            "history.conflict",
            "history.future_schema",
            "history.save_failed",
            "storage.invalid",
            "bridge.invalid",
            "conn.transport",
            "conn.manual_address",
            "net.loopback",
            "net.multicast",
            "net.broadcast",
            "net.unspecified",
            "net.not_local",
            "net.own_address",
            "net.outside_subnet",
            "net.ambiguous_subnet",
            "net.gateway_route",
            "net.vpn_route",
            "net.permission",
        ];
        for code in codes {
            let key = format!("notice_{}", code.replace('.', "_"));
            assert!(ru.contains_key(&key), "Android RU missing {key}");
            assert!(en.contains_key(&key), "Android EN missing {key}");
        }
        // System device names stay literal in both locales.
        assert!(ru["route_mic"].contains("briskmic Microphone"));
        assert!(en["route_mic"].contains("briskmic Microphone"));
        assert!(ru["route_spk"].contains("briskmic Speakers"));
        assert!(en["route_spk"].contains("briskmic Speakers"));
    }
    #[test]
    fn adb_scan_has_only_explicit_legacy_entrypoint_in_ui_and_catalog_keeps_notices() {
        let ui = include_str!("connection.rs");
        let main_src = include_str!("main.rs");
        assert_eq!(ui.matches("self.scan_adb()").count(), 1);
        assert!(ui.contains("TransportKind::UsbAdb => self.scan_adb()"));
        let devices_needle = concat!("platform::", "devices(");
        assert_eq!(main_src.matches(devices_needle).count(), 1);
        let scan_at = main_src.find("fn scan_adb").unwrap();
        let devices_at = main_src.find(devices_needle).unwrap();
        assert!(devices_at > scan_at && devices_at - scan_at < 1200);
        // Startup/refresh path never invokes ADB discovery.
        let refresh_at = main_src.find("fn refresh_local_networks").unwrap();
        let refresh_end = main_src[refresh_at..].find("\n    ///").unwrap_or(1200);
        let refresh = &main_src[refresh_at..refresh_at + refresh_end.min(1200)];
        assert!(!refresh.contains("scan_adb"));
        assert!(!refresh.contains("devices("));
    }
}

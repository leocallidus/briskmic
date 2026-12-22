use super::*;
use bm_desktop_common::adb::Phone;
use bm_desktop_common::shortcuts::Shortcut;
use bm_windows::host::{Host, HostEvent, StartOutcome, TrayIconKind, TrayState, Wake};
use bm_windows::platform::Windows as WindowsAdapter;
use bm_windows::store::DpapiStore;

pub fn system_locale() -> String {
    bm_windows::platform::system_locale()
}
pub fn devices(adb: &str) -> anyhow::Result<Vec<Phone>> {
    bm_windows::platform::devices(adb)
}
pub fn interfaces() -> Vec<(String, Ipv4Addr)> {
    bm_desktop_common::net::interfaces()
}
pub fn load_trust() -> std::result::Result<Option<Zeroizing<Vec<u8>>>, String> {
    let store = DpapiStore::open_default();
    store.load().map_err(|_| "storage.corrupt".to_string())
}
pub fn save_trust(key: Option<&[u8]>) -> anyhow::Result<()> {
    DpapiStore::open_default().save(key)
}
pub fn configure_window(
    window: &winit::window::Window,
    _icon: Option<&eframe::egui::IconData>,
    _token: Option<String>,
) -> anyhow::Result<bool> {
    let _ = window;
    Ok(false)
}

fn to_icon(k: TrayIconState) -> TrayIconKind {
    match k {
        TrayIconState::Idle => TrayIconKind::Idle,
        TrayIconState::MicActive => TrayIconKind::MicActive,
        TrayIconState::MicMuted => TrayIconKind::MicMuted,
        TrayIconState::MicWaiting => TrayIconKind::MicWaiting,
    }
}
fn to_state(m: &TrayModel) -> TrayState {
    TrayState {
        tooltip: m.tooltip.clone(),
        status_line: m.status_line.clone(),
        show_label: m.show_label.clone(),
        hide_label: m.hide_label.clone(),
        stop_mic_label: m.stop_mic_label.clone(),
        pause_label: m.pause_label.clone(),
        stop_all_label: m.stop_all_label.clone(),
        disconnect_label: m.disconnect_label.clone(),
        quit_label: m.quit_label.clone(),
        hidden: m.hidden,
        icon: to_icon(m.icon),
    }
}
fn map_event(e: HostEvent) -> PlatformEvent {
    match e {
        HostEvent::Available(v) => PlatformEvent::Available(v),
        HostEvent::Activate => PlatformEvent::Activate,
        HostEvent::Show => PlatformEvent::Show,
        HostEvent::Hide => PlatformEvent::Hide,
        HostEvent::StopMic => PlatformEvent::StopMic,
        HostEvent::PauseSpeakers => PlatformEvent::PauseSpeakers,
        HostEvent::StopAll => PlatformEvent::StopAll,
        HostEvent::Disconnect => PlatformEvent::Disconnect,
        HostEvent::Quit => PlatformEvent::Quit,
        HostEvent::Hotkey(id) => PlatformEvent::Hotkey(id),
        HostEvent::InstanceActivated => PlatformEvent::InstanceActivated,
    }
}

pub struct Platform {
    pub adapter: Arc<WindowsAdapter>,
    host: Host,
    pub available: bool,
    pending: Vec<PlatformEvent>,
}
impl Platform {
    pub fn create(lang: Lang) -> std::result::Result<CreateOutcome, String> {
        let adapter = Arc::new(WindowsAdapter::default());
        let model = build_tray_model(&Snapshot::default(), lang, false);
        match Host::start(to_state(&model))? {
            StartOutcome::AlreadyRunning => Ok(CreateOutcome::AlreadyRunning),
            StartOutcome::Started(host) => Ok(CreateOutcome::Started {
                adapter: adapter.clone(),
                platform: Self {
                    adapter,
                    host,
                    available: true,
                    pending: Vec::new(),
                },
            }),
        }
    }
    pub fn set_usb(&self, adb: &str, serial: &str) {
        *self.adapter.usb.lock().unwrap() = (adb.to_string(), serial.to_string());
    }
    pub fn set_window(&self, ctx: Option<eframe::egui::Context>) {
        if let Some(ctx) = ctx {
            let wake: Wake = Arc::new(move || ctx.request_repaint());
            self.host.set_wake(wake);
        }
    }
    pub fn update(&mut self, s: &Snapshot, lang: Lang, hidden: bool) {
        let model = build_tray_model(s, lang, hidden);
        self.host.update_tray(to_state(&model));
    }
    pub fn drain_events(&mut self) -> Vec<PlatformEvent> {
        while let Ok(e) = self.host.events.try_recv() {
            if let HostEvent::Available(v) = &e {
                self.available = *v;
            }
            self.pending.push(map_event(e));
        }
        std::mem::take(&mut self.pending)
    }
    pub fn wait_event(&mut self, timeout: Duration) -> Option<PlatformEvent> {
        match self.host.events.recv_timeout(timeout) {
            Ok(e) => {
                if let HostEvent::Available(v) = &e {
                    self.available = *v;
                }
                Some(map_event(e))
            }
            Err(_) => None,
        }
    }
    pub fn hotkeys_available(&self) -> bool {
        true
    }
    pub fn register_hotkey(
        &mut self,
        slot: u32,
        shortcut: Shortcut,
    ) -> std::result::Result<(), bm_desktop_common::shortcuts::ShortcutError> {
        self.host.register_hotkey(slot, shortcut)
    }
    pub fn unregister_hotkey(&mut self, slot: u32) {
        self.host.unregister_hotkey(slot);
    }
    pub fn shutdown(&mut self) {
        // Host drop joins the hidden message thread and removes tray icon/hotkeys.
    }
}

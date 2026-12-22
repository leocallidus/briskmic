use super::*;
use crate::linux_hotkeys::Hotkeys;
use crate::tray::Tray;
use bm_desktop_common::adb::Phone;
use bm_desktop_common::shortcuts::Shortcut;
use bm_linux::Linux as LinuxAdapter;
use std::sync::mpsc;

pub fn system_locale() -> String {
    for name in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(v) = std::env::var(name)
            && !v.trim().is_empty()
        {
            return v;
        }
    }
    "ru-RU".into()
}
pub fn devices(adb: &str) -> anyhow::Result<Vec<Phone>> {
    bm_linux::devices(adb)
}
pub fn interfaces() -> Vec<(String, Ipv4Addr)> {
    bm_linux::interfaces()
}
pub fn load_trust() -> std::result::Result<Option<Zeroizing<Vec<u8>>>, String> {
    Ok(bm_linux::load_key())
}
pub fn save_trust(key: Option<&[u8]>) -> anyhow::Result<()> {
    bm_linux::save_key(key)
}
pub fn configure_window(
    window: &winit::window::Window,
    icon: Option<&eframe::egui::IconData>,
    token: Option<String>,
) -> anyhow::Result<bool> {
    crate::wayland::configure(window, icon, token)
}

pub struct Platform {
    pub adapter: Arc<LinuxAdapter>,
    tray: Tray,
    hotkeys: Hotkeys,
    hotkey_rx: mpsc::Receiver<u32>,
    pub available: bool,
    pending: Vec<PlatformEvent>,
}
impl Platform {
    pub fn create(lang: Lang) -> std::result::Result<CreateOutcome, String> {
        let adapter = Arc::new(LinuxAdapter::default());
        let (tx, rx) = std::sync::mpsc::channel();
        Ok(CreateOutcome::Started {
            adapter: adapter.clone(),
            platform: Self {
                adapter,
                tray: Tray::new(lang),
                hotkeys: Hotkeys::new(tx),
                hotkey_rx: rx,
                available: false,
                pending: Vec::new(),
            },
        })
    }
    pub fn set_usb(&self, adb: &str, serial: &str) {
        *self.adapter.usb.lock().unwrap() = (adb.to_string(), serial.to_string());
    }
    pub fn set_window(&self, ctx: Option<eframe::egui::Context>) {
        self.tray.set_window(ctx);
    }
    pub fn update(&mut self, s: &Snapshot, lang: Lang, hidden: bool) {
        let model = build_tray_model(s, lang, hidden);
        self.tray.update(model, &mut self.available);
    }
    pub fn drain_events(&mut self) -> Vec<PlatformEvent> {
        let mut out = std::mem::take(&mut self.pending);
        out.extend(self.tray.try_events());
        while let Ok(slot) = self.hotkey_rx.try_recv() {
            out.push(PlatformEvent::Hotkey(slot));
        }
        for e in &out {
            if let PlatformEvent::Available(v) = e {
                self.available = *v;
            }
        }
        out
    }
    pub fn wait_event(&mut self, timeout: Duration) -> Option<PlatformEvent> {
        if let Some(e) = self.pending.pop() {
            return Some(e);
        }
        if let Ok(slot) = self.hotkey_rx.try_recv() {
            return Some(PlatformEvent::Hotkey(slot));
        }
        if let Some(e) = self.tray.wait_event(timeout) {
            return Some(e);
        }
        if let Ok(slot) = self.hotkey_rx.try_recv() {
            return Some(PlatformEvent::Hotkey(slot));
        }
        None
    }
    pub fn hotkeys_available(&self) -> bool {
        self.hotkeys.available()
    }
    pub fn register_hotkey(
        &mut self,
        slot: u32,
        shortcut: Shortcut,
    ) -> std::result::Result<(), bm_desktop_common::shortcuts::ShortcutError> {
        self.hotkeys.register(slot, shortcut)
    }
    pub fn unregister_hotkey(&mut self, slot: u32) {
        self.hotkeys.unregister(slot);
    }
    pub fn shutdown(&mut self) {}
}

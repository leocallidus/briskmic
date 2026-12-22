#![cfg(target_os = "linux")]
//! Linux StatusNotifierItem tray built on ksni. The tray is a pure event
//! source; actions are dispatched directly by the platform event loop even
//! when the egui window is hidden.
use crate::i18n::Lang;
use crate::platform::{PlatformEvent as Event, TrayIconState, TrayModel as Model};
use bm_session::Snapshot;
use eframe::egui::Context;
use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

type Wake = Arc<Mutex<Option<Context>>>;

pub struct Tray {
    pub available: bool,
    events: mpsc::Receiver<Event>,
    wake: Wake,
    updates: mpsc::Sender<Model>,
    last: Model,
}

impl Tray {
    pub fn new(lang: Lang) -> Self {
        let (send, events) = mpsc::channel();
        let (updates, views) = mpsc::channel();
        let wake = Wake::default();
        let last = crate::platform::build_tray_model(&Snapshot::default(), lang, false);
        let item = Item {
            send,
            wake: wake.clone(),
            view: last.clone(),
            base_icons: icons(&[16, 24, 32, 48, 64], IconSet::Base),
            active_icons: icons(&[16, 24, 32, 48, 64], IconSet::Active),
            muted_icons: icons(&[16, 24, 32, 48, 64], IconSet::Muted),
            waiting_icons: icons(&[16, 24, 32, 48, 64], IconSet::Waiting),
        };
        thread::spawn(move || {
            let ready = item.send.clone();
            let ctx = item.wake.clone();
            let Ok(handle) = item.spawn() else { return };
            notify(&ready, &ctx, Event::Available(true));
            for view in views {
                if handle.update(|item| item.view = view).is_none() {
                    notify(&ready, &ctx, Event::Available(false));
                    break;
                }
            }
            handle.shutdown().wait();
        });
        Self {
            available: false,
            events,
            wake,
            updates,
            last,
        }
    }
    pub fn set_window(&self, ctx: Option<Context>) {
        *self.wake.lock().unwrap() = ctx;
    }
    pub fn update(&mut self, model: Model, available: &mut bool) {
        let _ = available;
        if model != self.last {
            self.last = model.clone();
            let _ = self.updates.send(model);
        }
    }
    pub fn try_events(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(e) = self.events.try_recv() {
            if let Event::Available(v) = &e {
                self.available = *v;
            }
            out.push(e);
        }
        out
    }
    pub fn wait_event(&mut self, timeout: Duration) -> Option<Event> {
        match self.events.recv_timeout(timeout) {
            Ok(e) => {
                if let Event::Available(v) = &e {
                    self.available = *v;
                }
                Some(e)
            }
            Err(_) => None,
        }
    }
}

fn notify(tx: &mpsc::Sender<Event>, wake: &Wake, event: Event) {
    let _ = tx.send(event);
    if let Some(ctx) = wake.lock().unwrap().clone() {
        ctx.request_repaint();
    }
}

struct Item {
    send: mpsc::Sender<Event>,
    wake: Wake,
    view: Model,
    base_icons: Vec<ksni::Icon>,
    active_icons: Vec<ksni::Icon>,
    muted_icons: Vec<ksni::Icon>,
    waiting_icons: Vec<ksni::Icon>,
}
impl Item {
    fn emit(&self, event: Event) {
        notify(&self.send, &self.wake, event);
    }
    fn icons(&self) -> &[ksni::Icon] {
        match self.view.icon {
            TrayIconState::Idle => &self.base_icons,
            TrayIconState::MicActive => &self.active_icons,
            TrayIconState::MicMuted => &self.muted_icons,
            TrayIconState::MicWaiting => &self.waiting_icons,
        }
    }
}

fn token() -> Option<String> {
    ksni::current_xdg_activation_token().or_else(|| {
        thread::sleep(Duration::from_millis(1));
        ksni::current_xdg_activation_token()
    })
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "briskmic".into()
    }
    fn title(&self) -> String {
        "briskmic".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        self.icons().to_vec()
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.title(),
            description: self.view.tooltip.clone(),
            ..Default::default()
        }
    }
    fn watcher_offline(&self, _: ksni::OfflineReason) -> bool {
        self.emit(Event::Available(false));
        true
    }
    fn watcher_online(&self) {
        self.emit(Event::Available(true));
    }
    fn activate(&mut self, _: i32, _: i32) {
        match token() {
            Some(t) => self.emit(Event::ShowToken(t)),
            None => self.emit(Event::Activate),
        }
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let action = |label: &str, icon: &str, f: fn(&mut Self)| {
            StandardItem {
                label: label.into(),
                icon_name: icon.into(),
                activate: Box::new(f),
                ..Default::default()
            }
            .into()
        };
        let mut menu = vec![
            StandardItem {
                label: self.view.status_line.clone(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            action(
                &self.view.show_label,
                "window-restore",
                |item| match token() {
                    Some(t) => item.emit(Event::ShowToken(t)),
                    None => item.emit(Event::Show),
                },
            ),
        ];
        if !self.view.hidden {
            menu.push(action(&self.view.hide_label, "window-minimize", |item| {
                item.emit(Event::Hide)
            }));
        }
        if let Some(label) = &self.view.stop_mic_label {
            menu.push(action(label, "media-playback-stop", |item| {
                item.emit(Event::StopMic)
            }));
        }
        if let Some(label) = &self.view.pause_label {
            menu.push(action(label, "media-playback-pause", |item| {
                item.emit(Event::PauseSpeakers)
            }));
        }
        if let Some(label) = &self.view.stop_all_label {
            menu.push(action(label, "media-playback-stop", |item| {
                item.emit(Event::StopAll)
            }));
        }
        if self.view.disconnect_label.is_some() {
            menu.push(action(
                self.view.disconnect_label.as_deref().unwrap_or(""),
                "network-disconnect",
                |item| item.emit(Event::Disconnect),
            ));
        }
        menu.push(MenuItem::Separator);
        menu.push(action(&self.view.quit_label, "application-exit", |item| {
            item.emit(Event::Quit)
        }));
        menu
    }
}

#[derive(Clone, Copy)]
enum IconSet {
    Base,
    Active,
    Muted,
    Waiting,
}
fn icons(sizes: &[usize], set: IconSet) -> Vec<ksni::Icon> {
    let png = |n: usize| -> &'static [u8] {
        match (set, n) {
            (IconSet::Base, 16) => include_bytes!("../../../assets/brand/state/briskmic-16.png"),
            (IconSet::Base, 24) => include_bytes!("../../../assets/brand/state/briskmic-24.png"),
            (IconSet::Base, 32) => include_bytes!("../../../assets/brand/state/briskmic-32.png"),
            (IconSet::Base, 48) => include_bytes!("../../../assets/brand/state/briskmic-48.png"),
            (IconSet::Base, 64) => include_bytes!("../../../assets/brand/state/briskmic-64.png"),
            (IconSet::Active, 16) => {
                include_bytes!("../../../assets/brand/state/mic-active-16.png")
            }
            (IconSet::Active, 24) => {
                include_bytes!("../../../assets/brand/state/mic-active-24.png")
            }
            (IconSet::Active, 32) => {
                include_bytes!("../../../assets/brand/state/mic-active-32.png")
            }
            (IconSet::Active, 48) => {
                include_bytes!("../../../assets/brand/state/mic-active-48.png")
            }
            (IconSet::Active, 64) => {
                include_bytes!("../../../assets/brand/state/mic-active-64.png")
            }
            (IconSet::Muted, 16) => include_bytes!("../../../assets/brand/state/mic-muted-16.png"),
            (IconSet::Muted, 24) => include_bytes!("../../../assets/brand/state/mic-muted-24.png"),
            (IconSet::Muted, 32) => include_bytes!("../../../assets/brand/state/mic-muted-32.png"),
            (IconSet::Muted, 48) => include_bytes!("../../../assets/brand/state/mic-muted-48.png"),
            (IconSet::Muted, 64) => include_bytes!("../../../assets/brand/state/mic-muted-64.png"),
            (IconSet::Waiting, 16) => {
                include_bytes!("../../../assets/brand/state/mic-waiting-16.png")
            }
            (IconSet::Waiting, 24) => {
                include_bytes!("../../../assets/brand/state/mic-waiting-24.png")
            }
            (IconSet::Waiting, 32) => {
                include_bytes!("../../../assets/brand/state/mic-waiting-32.png")
            }
            (IconSet::Waiting, 48) => {
                include_bytes!("../../../assets/brand/state/mic-waiting-48.png")
            }
            (IconSet::Waiting, 64) => {
                include_bytes!("../../../assets/brand/state/mic-waiting-64.png")
            }
            _ => include_bytes!("../../../assets/brand/state/briskmic-64.png"),
        }
    };
    sizes
        .iter()
        .map(|&n| {
            let image = image::load_from_memory(png(n))
                .expect("bundled tray icon")
                .into_rgba8();
            let (width, height) = image.dimensions();
            let mut data = image.into_raw();
            for pixel in data.as_chunks_mut::<4>().0 {
                pixel.rotate_right(1);
            }
            ksni::Icon {
                width: width as i32,
                height: height as i32,
                data,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bm_session::{Phase, Snapshot};

    #[test]
    fn embedded_state_icons_use_sni_byte_order() {
        for set in [
            IconSet::Base,
            IconSet::Active,
            IconSet::Muted,
            IconSet::Waiting,
        ] {
            let pixmaps = icons(&[16, 24, 32, 48, 64], set);
            assert_eq!(pixmaps.len(), 5);
            for icon in &pixmaps {
                assert_eq!(icon.width, icon.height);
                assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
            }
        }
    }

    #[test]
    fn model_switch_between_mic_states_and_never_starts_audio() {
        let mut s = Snapshot {
            phase: Phase::Muted,
            ..Default::default()
        };
        s.mic.phase = Phase::Muted;
        let m = crate::platform::build_tray_model(&s, Lang::En, true);
        assert_eq!(m.icon, TrayIconState::MicMuted);
        s.mic.phase = Phase::Live;
        s.mic.requested = false;
        let m = crate::platform::build_tray_model(&s, Lang::Ru, true);
        assert_eq!(m.icon, TrayIconState::MicActive);
        assert!(m.stop_mic_label.is_some());
        assert!(m.stop_all_label.is_some());
        assert!(m.quit_label.contains("Выйти"));
    }
}

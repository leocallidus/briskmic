//! OS boundary for the desktop UI: adapter selection, tray, global hotkeys,
//! trusted storage and system locale. UI code never touches OS-specific
//! modules directly.
use crate::i18n::{self, Lang};
use bm_domain::Phase;
use bm_session::{Engine, Mode, Snapshot};
use std::{net::Ipv4Addr, sync::Arc, time::Duration};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{configure_window, devices, interfaces, system_locale};
#[cfg(target_os = "windows")]
pub use windows::{configure_window, devices, interfaces, system_locale};

use bm_desktop_common::migration::SecretSlots;
use bm_network::{HostPathSnapshot, InterfaceSnapshot};

pub fn secret_slots() -> Arc<dyn SecretSlots> {
    #[cfg(target_os = "linux")]
    {
        Arc::new(bm_linux::slots::LinuxSlots)
    }
    #[cfg(target_os = "windows")]
    {
        Arc::new(bm_windows::store::DpapiSlots::open_default())
    }
}
pub fn usb_candidates() -> Vec<InterfaceSnapshot> {
    #[cfg(target_os = "linux")]
    {
        bm_linux::usbpath::candidates()
    }
    #[cfg(target_os = "windows")]
    {
        bm_windows::usbpath::candidates()
    }
}
pub fn network_snapshot() -> HostPathSnapshot {
    #[cfg(target_os = "linux")]
    {
        bm_linux::usbpath::snapshot()
    }
    #[cfg(target_os = "windows")]
    {
        bm_windows::usbpath::snapshot()
    }
}

#[cfg(target_os = "linux")]
pub use linux::Platform;
#[cfg(target_os = "windows")]
pub use windows::Platform;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlatformEvent {
    Available(bool),
    Activate,
    Show,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    ShowToken(String),
    Hide,
    StopMic,
    PauseSpeakers,
    StopAll,
    Disconnect,
    Quit,
    Hotkey(u32),
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    InstanceActivated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayIconState {
    Idle,
    MicActive,
    MicMuted,
    MicWaiting,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrayModel {
    pub tooltip: String,
    pub status_line: String,
    pub show_label: String,
    pub hide_label: String,
    pub stop_mic_label: Option<String>,
    pub pause_label: Option<String>,
    pub stop_all_label: Option<String>,
    pub disconnect_label: Option<String>,
    pub quit_label: String,
    pub hidden: bool,
    pub icon: TrayIconState,
}

pub enum CreateOutcome {
    Started {
        adapter: Arc<dyn bm_session::Platform>,
        platform: Box<Platform>,
    },
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    AlreadyRunning,
}

pub fn status_key_for(s: &Snapshot, mode: Mode) -> &'static str {
    let d = s.direction(mode);
    match d.phase {
        Phase::Idle if !s.any_online() => "status.offline",
        Phase::Idle => "status.offline",
        Phase::Listening => "status.listening",
        Phase::Connecting => "status.connecting",
        Phase::Pairing => "status.pairing",
        Phase::Confirm => "status.pairing_confirm",
        Phase::Ready => "link.ready",
        Phase::Preparing => "status.preparing",
        Phase::Waiting if mode == Mode::Speakers => "status.waiting_source",
        Phase::Waiting => "status.preparing",
        Phase::Live if mode == Mode::Mic => "status.live_mic",
        Phase::Live => "status.live_spk",
        Phase::Testing if mode == Mode::Mic => "status.testing_mic",
        Phase::Testing => "status.testing_spk",
        Phase::Muted => "status.muted",
        Phase::Paused => "status.paused",
        Phase::Stopping => "status.stopping",
        Phase::Review => "status.review",
        Phase::Recovering => "status.recovering",
        Phase::Held => "status.held",
        Phase::Failed => "status.failed",
    }
}

pub fn status_key_for_snapshot_dir(d: &bm_domain::DirectionSnapshot) -> &'static str {
    match d.phase {
        Phase::Idle => "status.offline",
        Phase::Listening => "status.listening",
        Phase::Connecting => "status.connecting",
        Phase::Pairing => "status.pairing",
        Phase::Confirm => "status.pairing_confirm",
        Phase::Ready => "link.ready",
        Phase::Preparing => "status.preparing",
        Phase::Waiting if d.direction == Mode::Speakers => "status.waiting_source",
        Phase::Waiting => "status.preparing",
        Phase::Live if d.direction == Mode::Mic => "status.live_mic",
        Phase::Live => "status.live_spk",
        Phase::Testing if d.direction == Mode::Mic => "status.testing_mic",
        Phase::Testing => "status.testing_spk",
        Phase::Muted => "status.muted",
        Phase::Paused => "status.paused",
        Phase::Stopping => "status.stopping",
        Phase::Review => "status.review",
        Phase::Recovering => "status.recovering",
        Phase::Held => "status.held",
        Phase::Failed => "status.failed",
    }
}

pub fn build_tray_model(s: &Snapshot, lang: Lang, hidden: bool) -> TrayModel {
    let t = |k: &str| i18n::tr(lang, k).unwrap_or("").to_string();
    let mic_busy = s.mic.phase.busy()
        || s.mic.requested
        || s.mic.outgoing
        || s.pending_add == Some(Mode::Mic)
        || s.pending_intent == Some(Mode::Mic);
    let spk_busy = s.speakers.phase.busy()
        || s.speakers.requested
        || s.speakers.outgoing
        || s.pending_add == Some(Mode::Speakers)
        || s.pending_intent == Some(Mode::Speakers);
    let online = s.any_online() || s.phase.online();
    let icon = if s.mic.phase == Phase::Live || s.mic.phase == Phase::Testing {
        TrayIconState::MicActive
    } else if s.mic.phase == Phase::Muted {
        TrayIconState::MicMuted
    } else if s.mic.requested
        || s.mic.outgoing
        || s.mic.phase == Phase::Stopping
        || s.pending_intent == Some(Mode::Mic)
        || s.mic.notice_code.contains("waiting")
    {
        TrayIconState::MicWaiting
    } else if s.speakers.phase.busy() {
        TrayIconState::MicActive
    } else {
        TrayIconState::Idle
    };
    let base_status = if s.any_online() {
        let key = if s.mic.phase.busy() || s.mic.phase == Phase::Live || s.mic.phase == Phase::Muted
        {
            status_key_for(s, Mode::Mic)
        } else {
            status_key_for(s, Mode::Speakers)
        };
        t(key)
    } else {
        t(status_key_for(s, s.mode))
    };
    let link = if online {
        Some(match s.transport {
            bm_domain::TransportKind::WifiLan => "Wi-Fi",
            bm_domain::TransportKind::UsbAdb => "USB ADB",
            bm_domain::TransportKind::UsbNetwork => "USB",
        })
    } else {
        None
    };
    let mut status_line = match link {
        Some(l) => format!("{l} · {base_status}"),
        None => base_status.clone(),
    };
    let mut tooltip = status_line.clone();
    if s.duplex_active {
        let spk = t(status_key_for(s, Mode::Speakers));
        tooltip = format!("{tooltip} · {spk}");
        status_line = format!("{status_line} · {spk}");
    }
    let stop_mic_label =
        if mic_busy && s.mic.phase != Phase::Muted && s.mic.phase != Phase::Stopping {
            Some(t(if s.mic.requested || s.mic.outgoing {
                "controls.cancel_request"
            } else if s.mic.phase == Phase::Testing {
                "controls.finish_test"
            } else if s.mic.phase == Phase::Preparing {
                "controls.cancel_test"
            } else {
                "tray.stop_mic"
            }))
        } else {
            None
        };
    let pause_label =
        if spk_busy && s.speakers.phase != Phase::Paused && s.speakers.phase != Phase::Stopping {
            Some(t(if s.speakers.requested || s.speakers.outgoing {
                "controls.cancel_request"
            } else if s.speakers.phase == Phase::Preparing {
                "controls.cancel_test"
            } else {
                "tray.pause_spk"
            }))
        } else {
            None
        };
    let any_action = mic_busy || spk_busy || s.mic.phase.active() || s.speakers.phase.active();
    TrayModel {
        tooltip,
        status_line,
        show_label: t("tray.show"),
        hide_label: t("tray.hide"),
        stop_mic_label,
        pause_label,
        stop_all_label: any_action.then(|| t("tray.stop_all")),
        disconnect_label: online.then(|| t("tray.disconnect")),
        quit_label: t("tray.quit"),
        hidden,
        icon,
    }
}

/// Dispatch a global shortcut / tray action immediately to the engine, never
/// waiting for egui repaint. No action can start Android recording.
pub fn dispatch_action(engine: &Engine, action: &PlatformEvent, slot_action: Option<&str>) -> bool {
    let slot = match action {
        PlatformEvent::Hotkey(_) => slot_action,
        _ => None,
    };
    if let Some(slot) = slot {
        return match slot {
            "mic.mute" => {
                engine.dispatch(bm_session::Action::StopDirection(Mode::Mic));
                true
            }
            "speakers.pause" => {
                engine.dispatch(bm_session::Action::StopDirection(Mode::Speakers));
                true
            }
            "audio.stop_all" => {
                engine.dispatch(bm_session::Action::StopAll);
                true
            }
            "window.show" => false, // handled by UI to show the window
            _ => false,
        };
    }
    match action {
        PlatformEvent::StopMic => {
            engine.dispatch(bm_session::Action::StopDirection(Mode::Mic));
            true
        }
        PlatformEvent::PauseSpeakers => {
            engine.dispatch(bm_session::Action::StopDirection(Mode::Speakers));
            true
        }
        PlatformEvent::StopAll => {
            engine.dispatch(bm_session::Action::StopAll);
            true
        }
        _ => false,
    }
}

pub fn hotkey_slot_id(slot: usize) -> u32 {
    (slot + 1) as u32
}
pub fn hotkey_slot_action(slot: u32) -> Option<&'static str> {
    match slot {
        1 => Some("mic.mute"),
        2 => Some("speakers.pause"),
        3 => Some("audio.stop_all"),
        4 => Some("window.show"),
        _ => None,
    }
}
pub fn hotkey_action_slot(action: &str) -> Option<usize> {
    bm_desktop_common::shortcuts::ACTIONS
        .iter()
        .position(|a| *a == action)
}

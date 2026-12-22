//! Win32 hidden message host shared by the tray icon, global hotkeys and the
//! single-instance activation signal. It survives hidden/minimised windows and
//! has no dependency on egui or the audio engine.
use bm_desktop_common::shortcuts::{Shortcut, ShortcutError};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use windows::{
    Win32::{
        Foundation::{
            ERROR_ALREADY_EXISTS, GetLastError, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
        },
        System::LibraryLoader::GetModuleHandleW,
        System::Threading::CreateMutexW,
        UI::{
            Input::KeyboardAndMouse::{
                HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey,
                UnregisterHotKey,
            },
            Shell::{
                NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
                DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos,
                GetMessageW, GetWindowLongPtrW, HWND_BROADCAST, LR_DEFAULTCOLOR, MF_SEPARATOR,
                MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassExW,
                RegisterWindowMessageW, SetForegroundWindow, SetWindowLongPtrW, TPM_NONOTIFY,
                TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
                WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP, WM_USER,
                WNDCLASSEXW, WS_OVERLAPPED,
            },
        },
    },
    core::PCWSTR,
};

const ICON_BASE: &[u8] = include_bytes!("../../../assets/brand/ico/briskmic.ico");
const ICON_ACTIVE: &[u8] = include_bytes!("../../../assets/brand/ico/mic-active.ico");
const ICON_MUTED: &[u8] = include_bytes!("../../../assets/brand/ico/mic-muted.ico");
const ICON_WAITING: &[u8] = include_bytes!("../../../assets/brand/ico/mic-waiting.ico");

const TRAY_ID: u32 = 1;
const MENU_SHOW: usize = 1001;
const MENU_HIDE: usize = 1002;
const MENU_STOP_MIC: usize = 1011;
const MENU_PAUSE: usize = 1012;
const MENU_STOP_ALL: usize = 1013;
const MENU_DISCONNECT: usize = 1014;
const MENU_QUIT: usize = 1015;
const WM_HOST_CMD: u32 = WM_APP + 1;
const WM_HOST_REFRESH: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TrayIconKind {
    Idle,
    MicActive,
    MicMuted,
    MicWaiting,
}

#[derive(Clone, Debug)]
pub struct TrayState {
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
    pub icon: TrayIconKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
    Available(bool),
    Activate,
    Show,
    Hide,
    StopMic,
    PauseSpeakers,
    StopAll,
    Disconnect,
    Quit,
    Hotkey(u32),
    InstanceActivated,
}

enum Cmd {
    Register {
        id: u32,
        shortcut: Shortcut,
        reply: mpsc::Sender<Result<(), ShortcutError>>,
    },
    Unregister {
        id: u32,
        reply: mpsc::Sender<()>,
    },
    Shutdown,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;
struct Shared {
    hwnd: AtomicIsize,
    events: mpsc::Sender<HostEvent>,
    state: Mutex<TrayState>,
    commands: Mutex<VecDeque<Cmd>>,
    icons: Mutex<HashMap<TrayIconKind, isize>>,
    wake: Mutex<Option<Wake>>,
    tray_added: AtomicBool,
    wm_tray: u32,
    wm_show: u32,
}
impl Shared {
    fn emit(&self, event: HostEvent) {
        let _ = self.events.send(event);
        let wake = self.wake.lock().unwrap().clone();
        if let Some(w) = wake {
            w();
        }
    }
}

pub enum StartOutcome {
    Started(Host),
    AlreadyRunning,
}

pub struct Host {
    shared: Arc<Shared>,
    pub events: mpsc::Receiver<HostEvent>,
    thread: Option<JoinHandle<()>>,
    _mutex: isize,
}
unsafe impl Send for Host {}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn copy_wide(dst: &mut [u16], text: &str) {
    dst.fill(0);
    for (slot, unit) in dst.iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}

fn load_icon(bytes: &[u8]) -> Option<isize> {
    if bytes.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut best: Option<(usize, usize, usize, usize)> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        if off + 16 > bytes.len() {
            break;
        }
        let w = if bytes[off] == 0 {
            256
        } else {
            bytes[off] as usize
        };
        let h = if bytes[off + 1] == 0 {
            256
        } else {
            bytes[off + 1] as usize
        };
        let size = u32::from_le_bytes(bytes[off + 8..off + 12].try_into().ok()?) as usize;
        let pos = u32::from_le_bytes(bytes[off + 12..off + 16].try_into().ok()?) as usize;
        if pos + size <= bytes.len() && (w == 32 || w == 48 || w == 256) {
            let score = if w == 32 {
                3
            } else if w == 48 {
                2
            } else {
                1
            };
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, pos, size, w.max(h)));
            }
        }
    }
    let (_, pos, size, dim) = best?;
    unsafe {
        let icon = CreateIconFromResourceEx(
            &bytes[pos..pos + size],
            true,
            0x0003_0000,
            dim as i32,
            dim as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()?;
        Some(icon.0 as isize)
    }
}

fn shortcut_to_win(sc: Shortcut) -> (HOT_KEY_MODIFIERS, u32) {
    let mut mods = MOD_NOREPEAT;
    if sc.ctrl {
        mods |= MOD_CONTROL;
    }
    if sc.alt {
        mods |= MOD_ALT;
    }
    if sc.shift {
        mods |= MOD_SHIFT;
    }
    let vk = match sc.key {
        bm_desktop_common::shortcuts::KeyCode::Letter(c) => c as u32,
        bm_desktop_common::shortcuts::KeyCode::Digit(c) => c as u32,
        bm_desktop_common::shortcuts::KeyCode::Function(n) => 0x70 + n as u32 - 1,
        bm_desktop_common::shortcuts::KeyCode::Home => 0x24,
        bm_desktop_common::shortcuts::KeyCode::End => 0x23,
        bm_desktop_common::shortcuts::KeyCode::PageUp => 0x21,
        bm_desktop_common::shortcuts::KeyCode::PageDown => 0x22,
        bm_desktop_common::shortcuts::KeyCode::Insert => 0x2D,
        bm_desktop_common::shortcuts::KeyCode::Delete => 0x2E,
        bm_desktop_common::shortcuts::KeyCode::Up => 0x26,
        bm_desktop_common::shortcuts::KeyCode::Down => 0x28,
        bm_desktop_common::shortcuts::KeyCode::Left => 0x25,
        bm_desktop_common::shortcuts::KeyCode::Right => 0x27,
        bm_desktop_common::shortcuts::KeyCode::MediaPlayPause => 0xB3,
        bm_desktop_common::shortcuts::KeyCode::MediaStop => 0xB2,
        bm_desktop_common::shortcuts::KeyCode::MediaNext => 0xB0,
        bm_desktop_common::shortcuts::KeyCode::MediaPrev => 0xB1,
    };
    (mods, vk)
}

impl Host {
    pub fn start(initial: TrayState) -> Result<StartOutcome, String> {
        unsafe {
            let name = wide("Local\\briskmic.single");
            let mutex = CreateMutexW(None, true, PCWSTR(name.as_ptr()))
                .map_err(|_| "single_instance_failed".to_string())?;
            let already = GetLastError() == ERROR_ALREADY_EXISTS;
            if already {
                let _ = windows::Win32::Foundation::CloseHandle(mutex);
                let show = RegisterWindowMessageW(PCWSTR(wide("briskmic.show").as_ptr()));
                if show != 0 {
                    let _ = PostMessageW(Some(HWND_BROADCAST), show, WPARAM(0), LPARAM(0));
                }
                return Ok(StartOutcome::AlreadyRunning);
            }
            let (tx, rx) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
            let shared = Arc::new(Shared {
                hwnd: AtomicIsize::new(0),
                events: tx,
                state: Mutex::new(initial),
                commands: Mutex::new(VecDeque::new()),
                icons: Mutex::new(HashMap::new()),
                wake: Mutex::new(None),
                tray_added: AtomicBool::new(false),
                wm_tray: WM_APP + 10,
                wm_show: RegisterWindowMessageW(PCWSTR(wide("briskmic.show").as_ptr())),
            });
            let shared2 = shared.clone();
            let thread = thread::Builder::new()
                .name("briskmic-win-host".into())
                .spawn(move || {
                    let ready = ready_tx.clone();
                    if let Err(e) = run_host(shared2.clone(), ready_tx) {
                        let _ = ready.send(Err(e));
                    }
                })
                .map_err(|_| "host_thread_failed".to_string())?;
            let outcome = ready_rx
                .recv()
                .map_err(|_| "host_start_failed".to_string())?;
            if let Err(e) = outcome {
                let _ = thread.join();
                return Err(e);
            }
            Ok(StartOutcome::Started(Host {
                shared,
                events: rx,
                thread: Some(thread),
                _mutex: mutex.0 as isize,
            }))
        }
    }
    pub fn set_wake(&self, wake: Wake) {
        *self.shared.wake.lock().unwrap() = Some(wake);
    }
    pub fn update_tray(&self, state: TrayState) {
        *self.shared.state.lock().unwrap() = state;
        unsafe {
            let hwnd = HWND(self.shared.hwnd.load(Ordering::Acquire) as *mut _);
            if !hwnd.0.is_null() {
                let _ = PostMessageW(Some(hwnd), WM_HOST_REFRESH, WPARAM(0), LPARAM(0));
            }
        }
    }
    pub fn register_hotkey(&self, id: u32, shortcut: Shortcut) -> Result<(), ShortcutError> {
        shortcut.validate()?;
        let (tx, rx) = mpsc::channel();
        self.shared
            .commands
            .lock()
            .unwrap()
            .push_back(Cmd::Register {
                id,
                shortcut,
                reply: tx,
            });
        self.post(WM_HOST_CMD);
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .unwrap_or(Err(ShortcutError::Unknown))
    }
    pub fn unregister_hotkey(&self, id: u32) {
        let (tx, rx) = mpsc::channel();
        self.shared
            .commands
            .lock()
            .unwrap()
            .push_back(Cmd::Unregister { id, reply: tx });
        self.post(WM_HOST_CMD);
        let _ = rx.recv_timeout(std::time::Duration::from_secs(1));
    }
    fn post(&self, msg: u32) {
        unsafe {
            let hwnd = HWND(self.shared.hwnd.load(Ordering::Acquire) as *mut _);
            if !hwnd.0.is_null() {
                let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
            }
        }
    }
    pub fn shutdown(mut self) {
        self.shutdown_inner();
    }
    fn shutdown_inner(&mut self) {
        self.shared
            .commands
            .lock()
            .unwrap()
            .push_back(Cmd::Shutdown);
        self.post(WM_HOST_CMD);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if self._mutex != 0 {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(
                    windows::Win32::Foundation::HANDLE(self._mutex as *mut _),
                );
            }
            self._mutex = 0;
        }
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

fn run_host(shared: Arc<Shared>, ready: mpsc::Sender<Result<(), String>>) -> Result<(), String> {
    unsafe {
        let hinstance: HINSTANCE = GetModuleHandleW(None)
            .map_err(|_| "module_handle".to_string())?
            .into();
        let class_name = wide("BriskmicHostWindow");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let title = wide("briskmic-host");
        let hwnd = CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            None,
        )
        .map_err(|_| "create_window".to_string())?;
        shared.hwnd.store(hwnd.0 as isize, Ordering::Release);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Arc::as_ptr(&shared) as isize);

        let mut icons = HashMap::new();
        for (kind, bytes) in [
            (TrayIconKind::Idle, ICON_BASE),
            (TrayIconKind::MicActive, ICON_ACTIVE),
            (TrayIconKind::MicMuted, ICON_MUTED),
            (TrayIconKind::MicWaiting, ICON_WAITING),
        ] {
            if let Some(h) = load_icon(bytes) {
                icons.insert(kind, h);
            }
        }
        *shared.icons.lock().unwrap() = icons;
        refresh_tray(hwnd, &shared);
        let added = shared.tray_added.load(Ordering::Acquire);
        let _ = ready.send(Ok(()));
        shared.emit(HostEvent::Available(added));

        let mut msg = MSG::default();
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shared.hwnd.store(0, Ordering::Release);
        Ok(())
    }
}

fn refresh_tray(hwnd: HWND, shared: &Shared) {
    unsafe {
        let state = shared.state.lock().unwrap().clone();
        let icons = shared.icons.lock().unwrap();
        let icon = icons
            .get(&state.icon)
            .or_else(|| icons.get(&TrayIconKind::Idle))
            .copied()
            .unwrap_or(0);
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ID,
            uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
            uCallbackMessage: shared.wm_tray,
            hIcon: windows::Win32::UI::WindowsAndMessaging::HICON(icon as *mut _),
            ..Default::default()
        };
        copy_wide(&mut data.szTip, &state.tooltip);
        if shared.tray_added.load(Ordering::Acquire) {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        } else if Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
            shared.tray_added.store(true, Ordering::Release);
        }
    }
}

fn show_menu(hwnd: HWND, shared: &Shared) {
    unsafe {
        let state = shared.state.lock().unwrap().clone();
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let add = |label: &str, id: usize| {
            let w = wide(label);
            let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr()));
        };
        if !state.status_line.is_empty() {
            add(&state.status_line, 0);
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        }
        if state.hidden {
            add(&state.show_label, MENU_SHOW);
        } else {
            add(&state.show_label, MENU_SHOW);
            add(&state.hide_label, MENU_HIDE);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        if let Some(label) = &state.stop_mic_label {
            add(label, MENU_STOP_MIC);
        }
        if let Some(label) = &state.pause_label {
            add(label, MENU_PAUSE);
        }
        if let Some(label) = &state.stop_all_label {
            add(label, MENU_STOP_ALL);
        }
        if let Some(label) = &state.disconnect_label {
            add(label, MENU_DISCONNECT);
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(&state.quit_label, MENU_QUIT);
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let event = match cmd.0 as usize {
            MENU_SHOW => Some(HostEvent::Show),
            MENU_HIDE => Some(HostEvent::Hide),
            MENU_STOP_MIC => Some(HostEvent::StopMic),
            MENU_PAUSE => Some(HostEvent::PauseSpeakers),
            MENU_STOP_ALL => Some(HostEvent::StopAll),
            MENU_DISCONNECT => Some(HostEvent::Disconnect),
            MENU_QUIT => Some(HostEvent::Quit),
            _ => None,
        };
        if let Some(e) = event {
            shared.emit(e);
        }
        let _ = windows::Win32::UI::WindowsAndMessaging::DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_USER + 1, WPARAM(0), LPARAM(0));
    }
}

fn process_commands(hwnd: HWND, shared: &Shared) {
    loop {
        let cmd = shared.commands.lock().unwrap().pop_front();
        let Some(cmd) = cmd else { break };
        match cmd {
            Cmd::Register {
                id,
                shortcut,
                reply,
            } => {
                let (mods, vk) = shortcut_to_win(shortcut);
                let res = unsafe { RegisterHotKey(Some(hwnd), id as i32, mods, vk) };
                let result = match res {
                    Ok(()) => Ok(()),
                    Err(_) => Err(ShortcutError::Duplicate),
                };
                let _ = reply.send(result);
            }
            Cmd::Unregister { id, reply } => {
                unsafe {
                    let _ = UnregisterHotKey(Some(hwnd), id as i32);
                }
                let _ = reply.send(());
            }
            Cmd::Shutdown => {
                unsafe {
                    let data = NOTIFYICONDATAW {
                        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: hwnd,
                        uID: TRAY_ID,
                        ..Default::default()
                    };
                    if shared.tray_added.swap(false, Ordering::AcqRel) {
                        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
                    }
                    for id in 1..=16 {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                    let _ = DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
                return;
            }
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let raw = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        if raw == 0 {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let shared = &*(raw as *const Shared);
        if msg == shared.wm_tray {
            let mouse = (lparam.0 & 0xFFFF) as u32;
            match mouse {
                WM_LBUTTONUP => {
                    shared.emit(HostEvent::Activate);
                }
                WM_LBUTTONDBLCLK => {
                    shared.emit(HostEvent::Show);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, shared),
                _ => {}
            }
            return LRESULT(0);
        }
        if msg == WM_HOTKEY {
            shared.emit(HostEvent::Hotkey(wparam.0 as u32));
            return LRESULT(0);
        }
        if shared.wm_show != 0 && msg == shared.wm_show {
            shared.emit(HostEvent::InstanceActivated);
            return LRESULT(0);
        }
        if msg == WM_HOST_CMD {
            process_commands(hwnd, shared);
            return LRESULT(0);
        }
        if msg == WM_HOST_REFRESH {
            refresh_tray(hwnd, shared);
            return LRESULT(0);
        }
        if msg == WM_CLOSE {
            shared.emit(HostEvent::Quit);
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bm_desktop_common::shortcuts::Shortcut;

    fn state() -> TrayState {
        TrayState {
            tooltip: "test".into(),
            status_line: "USB".into(),
            show_label: "Show".into(),
            hide_label: "Hide".into(),
            stop_mic_label: None,
            pause_label: None,
            stop_all_label: None,
            disconnect_label: None,
            quit_label: "Quit".into(),
            hidden: true,
            icon: TrayIconKind::Idle,
        }
    }

    #[test]
    fn host_registers_conflicts_and_releases_hotkeys_and_single_instance() {
        let outcome = Host::start(state()).expect("host start");
        let host = match outcome {
            StartOutcome::Started(h) => h,
            StartOutcome::AlreadyRunning => panic!("host unexpectedly already running"),
        };
        // A second process-level host must detect the single-instance mutex.
        match Host::start(state()) {
            Ok(StartOutcome::AlreadyRunning) => {}
            _ => panic!("second host was not rejected"),
        }
        let combo = Shortcut::parse("Ctrl+Alt+Shift+F11").unwrap();
        host.register_hotkey(1, combo).expect("register");
        // Same combination under another id is owned by us already -> conflict.
        let dup = host.register_hotkey(2, combo);
        assert_eq!(dup, Err(ShortcutError::Duplicate));
        host.unregister_hotkey(1);
        host.register_hotkey(2, combo)
            .expect("re-register after release");
        host.unregister_hotkey(2);
        // Reserved shortcuts are rejected before calling the OS.
        let reserved = Shortcut::new(
            true,
            true,
            false,
            false,
            bm_desktop_common::shortcuts::KeyCode::Delete,
        );
        assert_eq!(
            host.register_hotkey(3, reserved),
            Err(ShortcutError::ReservedOs)
        );
        host.shutdown();
    }
}

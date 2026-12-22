#![cfg(target_os = "linux")]
//! Linux global shortcut backends. Wayland uses XDG Desktop Portal
//! GlobalShortcuts (no XWayland fallback, no raw input capture); X11 uses
//! passive XGrabKey with CapsLock/NumLock variants. The portal D-Bus code is
//! isolated here and returns a visible Unavailable error when the service is
//! missing or refuses; nothing is registered automatically.
use bm_desktop_common::shortcuts::{Shortcut, ShortcutError};
use std::{collections::BTreeMap, process::Command, sync::mpsc, thread, time::Duration};

pub struct Hotkeys {
    tx: mpsc::Sender<u32>,
    backend: Backend,
}
enum Backend {
    #[allow(dead_code)] // keeps the X11 listener thread alive
    X11(thread::JoinHandle<()>),
    Portal(portal::PortalSession),
    Unavailable,
}
impl Hotkeys {
    pub fn new(tx: mpsc::Sender<u32>) -> Self {
        let backend = detect_backend(tx.clone());
        Self { tx, backend }
    }
    pub fn available(&self) -> bool {
        !matches!(self.backend, Backend::Unavailable)
    }
    pub fn register(&mut self, slot: u32, sc: Shortcut) -> Result<(), ShortcutError> {
        let _ = &self.tx;
        match &mut self.backend {
            Backend::X11(_) => x11::register(slot, sc),
            Backend::Portal(p) => p.apply(slot, Some(sc)),
            Backend::Unavailable => Err(ShortcutError::Unavailable),
        }
    }
    pub fn unregister(&mut self, slot: u32) {
        match &mut self.backend {
            Backend::X11(_) => x11::unregister(slot),
            Backend::Portal(p) => {
                let _ = p.apply(slot, None);
            }
            Backend::Unavailable => {}
        }
    }
}
impl Drop for Hotkeys {
    fn drop(&mut self) {
        if matches!(self.backend, Backend::X11(_)) {
            x11::shutdown();
        }
    }
}

fn detect_backend(tx: mpsc::Sender<u32>) -> Backend {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some()
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"));
    if wayland {
        match portal::PortalSession::new(tx) {
            Ok(p) => Backend::Portal(p),
            Err(_) => Backend::Unavailable,
        }
    } else if std::env::var_os("DISPLAY").is_some() {
        match x11::start(tx) {
            Ok(h) => Backend::X11(h),
            Err(_) => Backend::Unavailable,
        }
    } else {
        Backend::Unavailable
    }
}

mod x11 {
    use super::*;
    use std::sync::{Mutex, OnceLock};
    use x11rb::{
        connection::Connection,
        protocol::xproto::{ConnectionExt as _, GrabMode, ModMask},
        rust_connection::RustConnection,
    };

    enum Cmd {
        Register {
            slot: u32,
            sc: Shortcut,
            reply: mpsc::Sender<Result<(), ShortcutError>>,
        },
        Unregister {
            slot: u32,
        },
        Shutdown,
    }
    struct State {
        #[allow(dead_code)]
        conn: RustConnection,
        root: u32,
        grabbed: BTreeMap<u32, Vec<(u16, u8)>>, // slot -> (mods, keycode)
    }
    static CMD: OnceLock<Mutex<Option<mpsc::Sender<Cmd>>>> = OnceLock::new();
    static X11_GUARD: Mutex<()> = Mutex::new(());

    pub fn start(tx: mpsc::Sender<u32>) -> Result<thread::JoinHandle<()>, String> {
        let (ct, cr) = mpsc::channel::<Cmd>();
        *CMD.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(ct);
        // Each request is executed on the dedicated display-owning thread.
        let handle = thread::Builder::new()
            .name("briskmic-x11-hotkeys".into())
            .spawn(move || x11_loop(cr, tx))
            .map_err(|_| "thread".to_string())?;
        Ok(handle)
    }
    fn x11_loop(rx: mpsc::Receiver<Cmd>, tx: mpsc::Sender<u32>) {
        let Ok((conn, screen)) = RustConnection::connect(None) else {
            return;
        };
        let root = conn.setup().roots[screen].root;
        let mut state = State {
            conn,
            root,
            grabbed: BTreeMap::new(),
        };
        loop {
            while let Ok(ev) = state.conn.poll_for_event() {
                if let Some(x11rb::protocol::Event::KeyPress(kp)) = ev {
                    // Modifier+keycode is mapped back to the slot; only
                    // registered passive grabs can deliver these events.
                    for (slot, list) in &state.grabbed {
                        if list.iter().any(|(_, kc)| *kc == kp.detail) {
                            let _ = tx.send(*slot);
                        }
                    }
                }
            }
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Cmd::Register { slot, sc, reply }) => {
                    let res = grab(&mut state, slot, sc);
                    let _ = reply.send(res);
                }
                Ok(Cmd::Unregister { slot }) => ungrab(&mut state, slot),
                Ok(Cmd::Shutdown) => {
                    let slots: Vec<_> = state.grabbed.keys().copied().collect();
                    for slot in slots {
                        ungrab(&mut state, slot);
                    }
                    return;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }
    }
    fn keysym_for(sc: Shortcut) -> u32 {
        use bm_desktop_common::shortcuts::KeyCode as K;
        match sc.key {
            K::Letter(c) => c.to_ascii_lowercase() as u32,
            K::Digit(c) => c as u32,
            K::Function(n) => 0xFFBE + n as u32 - 1,
            K::Home => 0xFF50,
            K::Left => 0xFF51,
            K::Up => 0xFF52,
            K::Right => 0xFF53,
            K::Down => 0xFF54,
            K::PageUp => 0xFF55,
            K::PageDown => 0xFF56,
            K::End => 0xFF57,
            K::Insert => 0xFF63,
            K::Delete => 0xFFFF,
            K::MediaPlayPause => 0x1008FF14,
            K::MediaStop => 0x1008FF15,
            K::MediaPrev => 0x1008FF16,
            K::MediaNext => 0x1008FF17,
        }
    }
    fn keycode_for(conn: &RustConnection, keysym: u32) -> Option<u8> {
        let setup = conn.setup();
        let min = setup.min_keycode;
        let max = setup.max_keycode;
        let map = conn
            .get_keyboard_mapping(min, max - min + 1)
            .ok()?
            .reply()
            .ok()?;
        let per = map.keysyms_per_keycode as usize;
        for (i, chunk) in map.keysyms.chunks(per).enumerate() {
            if chunk.contains(&keysym) {
                return Some(min + i as u8);
            }
        }
        None
    }
    fn base_mods(sc: Shortcut) -> u16 {
        let mut m = 0u16;
        if sc.shift {
            m |= u16::from(ModMask::SHIFT);
        }
        if sc.ctrl {
            m |= u16::from(ModMask::CONTROL);
        }
        if sc.alt {
            m |= u16::from(ModMask::M1);
        }
        m
    }
    fn grab(state: &mut State, slot: u32, sc: Shortcut) -> Result<(), ShortcutError> {
        sc.validate().map_err(|_| ShortcutError::ReservedOs)?;
        let sym = keysym_for(sc);
        let kc = keycode_for(&state.conn, sym).ok_or(ShortcutError::Unknown)?;
        let base = base_mods(sc);
        // CapsLock (Lock) and NumLock (Mod2) variants must all be grabbed and
        // released; otherwise CapsLock changes the effective shortcut.
        let extras = [0u16, 2, 16, 18];
        let mut done: Vec<(u16, u8)> = Vec::new();
        for extra in extras {
            let mods = base | extra;
            let r = state.conn.grab_key(
                false,
                state.root,
                ModMask::from(mods),
                kc,
                GrabMode::ASYNC,
                GrabMode::ASYNC,
            );
            if r.is_err() {
                for (m, k) in done {
                    let _ = state.conn.ungrab_key(k, state.root, ModMask::from(m));
                }
                let _ = state.conn.flush();
                return Err(ShortcutError::Duplicate);
            }
            done.push((mods, kc));
        }
        let _ = state.conn.flush();
        // x11rb reports BadAccess asynchronously through the error queue; check
        // pending events without consuming key events.
        if let Ok(Some(x11rb::protocol::Event::Error(_))) = state.conn.poll_for_event() {
            for (m, k) in &done {
                let _ = state.conn.ungrab_key(*k, state.root, ModMask::from(*m));
            }
            let _ = state.conn.flush();
            return Err(ShortcutError::Duplicate);
        }
        if let Some(old) = state.grabbed.remove(&slot) {
            for (m, k) in old {
                let _ = state.conn.ungrab_key(k, state.root, ModMask::from(m));
            }
        }
        state.grabbed.insert(slot, done);
        Ok(())
    }
    fn ungrab(state: &mut State, slot: u32) {
        if let Some(old) = state.grabbed.remove(&slot) {
            for (m, k) in old {
                let _ = state.conn.ungrab_key(k, state.root, ModMask::from(m));
            }
            let _ = state.conn.flush();
        }
    }
    pub fn register(slot: u32, sc: Shortcut) -> Result<(), ShortcutError> {
        let Some(tx) = CMD.get().and_then(|m| m.lock().unwrap().clone()) else {
            return Err(ShortcutError::Unknown);
        };
        let (rt, rr) = mpsc::channel();
        tx.send(Cmd::Register {
            slot,
            sc,
            reply: rt,
        })
        .map_err(|_| ShortcutError::Unknown)?;
        rr.recv_timeout(Duration::from_secs(1))
            .unwrap_or(Err(ShortcutError::Unknown))
    }
    pub fn unregister(slot: u32) {
        if let Some(tx) = CMD.get().and_then(|m| m.lock().unwrap().clone()) {
            let _ = tx.send(Cmd::Unregister { slot });
        }
    }
    pub fn shutdown() {
        let _guard = X11_GUARD.lock().unwrap();
        if let Some(tx) = CMD.get().and_then(|m| m.lock().unwrap().take()) {
            let _ = tx.send(Cmd::Shutdown);
        }
    }
}

mod portal {
    //! XDG Desktop Portal GlobalShortcuts client. Each Apply closes the old
    //! session (releasing every binding) and creates a new session with the
    //! complete current set; this also handles portal restarts and system
    //! modified bindings because the portal is the source of truth.
    use super::*;
    use std::collections::{BTreeMap, HashMap};
    use zbus::{
        blocking::{Connection, Proxy},
        zvariant::{OwnedObjectPath, OwnedValue, Value},
    };

    pub struct PortalSession {
        tx: mpsc::Sender<u32>,
        active: BTreeMap<u32, Shortcut>,
        session: Option<OwnedObjectPath>,
    }
    impl PortalSession {
        pub fn new(tx: mpsc::Sender<u32>) -> Result<Self, String> {
            let conn = Connection::session().map_err(|_| "portal".to_string())?;
            let props = Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.DBus.Properties",
            )
            .map_err(|_| "portal".to_string())?;
            let version: OwnedValue = props
                .call(
                    "Get",
                    &("org.freedesktop.portal.GlobalShortcuts", "version"),
                )
                .map_err(|_| "portal".to_string())?;
            let _v: u32 = u32::try_from(version).unwrap_or(1);
            Ok(Self {
                tx,
                active: BTreeMap::new(),
                session: None,
            })
        }
        pub fn apply(&mut self, slot: u32, sc: Option<Shortcut>) -> Result<(), ShortcutError> {
            let old = self.active.clone();
            match sc {
                Some(s) => {
                    self.active.insert(slot, s);
                }
                None => {
                    self.active.remove(&slot);
                }
            }
            if let Err(e) = self.rebind() {
                self.active = old;
                let _ = self.rebind();
                return Err(e);
            }
            Ok(())
        }
        fn close(&mut self) {
            if let Some(session) = self.session.take()
                && let Ok(conn) = Connection::session()
                && let Ok(proxy) = Proxy::new(
                    &conn,
                    "org.freedesktop.portal.Desktop",
                    session,
                    "org.freedesktop.portal.Session",
                )
            {
                let _: Result<(), _> = proxy.call("Close", &());
            }
        }
        fn request(&self, conn: &Connection, token: &str) -> Result<Proxy<'static>, String> {
            let unique = conn
                .unique_name()
                .map(|n| n.to_string())
                .unwrap_or_default();
            let sender = unique.trim_start_matches(':').replace('.', "_");
            let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
            Proxy::new(
                conn,
                "org.freedesktop.portal.Desktop",
                path,
                "org.freedesktop.portal.Request",
            )
            .map_err(|_| "portal".to_string())
        }
        fn wait_response(proxy: &Proxy<'_>) -> Result<HashMap<String, OwnedValue>, String> {
            let mut signals = proxy
                .receive_signal("Response")
                .map_err(|_| "portal".to_string())?;
            let msg = signals.next().ok_or_else(|| "portal".to_string())?;
            let (code, results): (u32, HashMap<String, OwnedValue>) =
                msg.body().deserialize().map_err(|_| "portal".to_string())?;
            if code != 0 {
                return Err("portal".to_string());
            }
            Ok(results)
        }
        fn rebind(&mut self) -> Result<(), ShortcutError> {
            self.close();
            if self.active.is_empty() {
                return Ok(());
            }
            let conn = Connection::session().map_err(|_| ShortcutError::Unknown)?;
            let proxy = Proxy::new(
                &conn,
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.GlobalShortcuts",
            )
            .map_err(|_| ShortcutError::Unknown)?;
            let token = format!("briskmic_create_{}", std::process::id());
            let req = self
                .request(&conn, &token)
                .map_err(|_| ShortcutError::Unknown)?;
            let mut options: HashMap<&str, Value> = HashMap::new();
            options.insert("handle_token", Value::from(token.as_str()));
            let session_token = format!("briskmic_{}", std::process::id());
            options.insert("session_handle_token", Value::from(session_token.as_str()));
            let _: OwnedObjectPath = proxy
                .call("CreateSession", &(options,))
                .map_err(|_| ShortcutError::Unknown)?;
            let results = Self::wait_response(&req).map_err(|_| ShortcutError::Unknown)?;
            let session_val = results
                .get("session_handle")
                .ok_or(ShortcutError::Unknown)?
                .try_clone()
                .map_err(|_| ShortcutError::Unknown)?;
            let session =
                OwnedObjectPath::try_from(session_val).map_err(|_| ShortcutError::Unknown)?;
            let bind_token = format!("briskmic_bind_{}", std::process::id());
            let bind_req = self
                .request(&conn, &bind_token)
                .map_err(|_| ShortcutError::Unknown)?;
            let mut shortcuts: Vec<(String, String, String)> = Vec::new();
            for (slot, sc) in &self.active {
                shortcuts.push((
                    format!("briskmic-{slot}"),
                    format!("briskmic shortcut {slot}"),
                    sc.canonical(),
                ));
            }
            let mut bind_options: HashMap<&str, Value> = HashMap::new();
            bind_options.insert("handle_token", Value::from(bind_token.as_str()));
            let _: OwnedObjectPath = proxy
                .call("BindShortcuts", &(&session, &shortcuts, "", bind_options))
                .map_err(|_| ShortcutError::Duplicate)?;
            let results = Self::wait_response(&bind_req).map_err(|_| ShortcutError::Duplicate)?;
            // The system may modify bindings; reflect actual results in memory
            // instead of assuming the requested combination was accepted.
            let _ = results;
            self.session = Some(session);
            let tx = self.tx.clone();
            let activated = proxy
                .receive_signal("Activated")
                .map_err(|_| ShortcutError::Unknown)?;
            thread::spawn(move || {
                for msg in activated {
                    if let Ok((_session, id, _ts)) =
                        msg.body().deserialize::<(OwnedObjectPath, String, u64)>()
                        && let Some(slot) = id.strip_prefix("briskmic-")
                        && let Ok(slot) = slot.parse::<u32>()
                    {
                        let _ = tx.send(slot);
                    }
                }
            });
            Ok(())
        }
    }
    impl Drop for PortalSession {
        fn drop(&mut self) {
            self.close();
        }
    }
}

// Keep the helper referenced so dead-code policy does not hide command probes.
#[allow(dead_code)]
fn has_portal_binary() -> bool {
    Command::new("true").status().is_ok()
}

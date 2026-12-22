//! One application process owns one engine. Direction, transport, profiles and
//! history are explicit on every audio/JNI call; never expose a raw Rust pointer
//! to Kotlin. Secrets are stored only by the Kotlin Keystore vault; Rust receives
//! bounded slot containers and validates their slot/version binding.
use bm_history::{
    HistoryFilter, HistoryStore, SavedSession, capture_for_snapshot, comparison_view_json,
    draft_from_snapshot,
};
use bm_network::{HostPathSnapshot, parse_manual_endpoint, validate_phone_usb_bind};
use bm_profiles::{MAX_SLOT_CONTAINER, PartnerRole, SlotContainer};
use bm_session::{Action, Engine, Mode, Platform, Target, TransportKind, TrustBundle};
use jni::{
    JNIEnv,
    objects::{JByteArray, JByteBuffer, JObject, JString},
    sys::{jbyteArray, jint, jlong, jstring},
};
use std::{
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
struct Android;
static DEVICE_NAME: Mutex<String> = Mutex::new(String::new());
impl Platform for Android {
    fn device_name(&self) -> String {
        DEVICE_NAME.lock().unwrap().clone()
    }
}
fn engine() -> &'static Arc<Engine> {
    static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
    ENGINE.get_or_init(|| Engine::new(Arc::new(Android)))
}
fn text(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or_default()
}
fn jstr(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s)
        .map(|v| v.into())
        .map_err(|_| "bridge.invalid".to_string())
}
fn jbytes(env: &JNIEnv, a: &JByteArray) -> Result<Vec<u8>, String> {
    env.convert_byte_array(a)
        .map_err(|_| "bridge.invalid".to_string())
}
fn mode_of(direction: jint) -> Option<Mode> {
    match direction {
        1 => Some(Mode::Mic),
        2 => Some(Mode::Speakers),
        _ => None,
    }
}
fn now_utc() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
fn err_json(code: &str) -> String {
    serde_json::json!({"error": code}).to_string()
}
fn ok_record(rec: &bm_profiles::ProfileRecord) -> String {
    serde_json::json!({"ok": true, "record": rec}).to_string()
}

static DATA_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static HISTORY: Mutex<Option<HistoryStore>> = Mutex::new(None);

fn history_error_code(e: &bm_history::HistoryError) -> &'static str {
    e.code()
}
fn history_with<T>(
    f: impl FnOnce(&mut HistoryStore) -> Result<T, bm_history::HistoryError>,
) -> Result<T, String> {
    let dir = DATA_DIR
        .lock()
        .unwrap()
        .clone()
        .ok_or_else(|| "storage.unavailable".to_string())?;
    let mut guard = HISTORY.lock().unwrap();
    if guard.is_none() {
        let store = HistoryStore::open(&dir).map_err(|e| e.code().to_string())?;
        *guard = Some(store);
    }
    f(guard.as_mut().unwrap()).map_err(|e| history_error_code(&e).to_string())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_snapshot(
    mut env: JNIEnv,
    _: JObject,
) -> jstring {
    text(
        &mut env,
        serde_json::to_string(&engine().snapshot()).unwrap_or_default(),
    )
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_setDeviceName(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
) {
    if let Ok(name) = jstr(&mut env, &name) {
        let clean: String = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect::<String>()
            .trim()
            .to_string();
        *DEVICE_NAME.lock().unwrap() = clean;
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_setDataDir(
    mut env: JNIEnv,
    _: JObject,
    path: JString,
) -> jstring {
    let result = (|| -> Result<(), String> {
        let p = jstr(&mut env, &path)?;
        let dir = PathBuf::from(p);
        *DATA_DIR.lock().unwrap() = Some(dir.clone());
        *HISTORY.lock().unwrap() = None;
        engine().set_data_dir(dir).map_err(|code| code.to_string())
    })();
    text(&mut env, result.err().unwrap_or_default())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_connectTransport(
    mut env: JNIEnv,
    _: JObject,
    kind: jint,
    address: JString,
    bind: JString,
    code: JString,
) -> jstring {
    let result = (|| -> Result<(), String> {
        let address = jstr(&mut env, &address)?;
        let bind = jstr(&mut env, &bind)?;
        let pin: String = jstr(&mut env, &code)?;
        let kind = TransportKind::from_code(kind as i64).ok_or("conn.transport")?;
        let target = match kind {
            TransportKind::UsbAdb => Target::PhoneUsbAdb,
            TransportKind::WifiLan => {
                let addr: SocketAddrV4 = address
                    .trim()
                    .parse()
                    .map_err(|_| "conn.manual_address".to_string())?;
                if addr.port() == 0
                    || (!addr.ip().is_private() && !addr.ip().is_link_local())
                    || addr.ip().is_loopback()
                    || addr.ip().is_unspecified()
                {
                    return Err("conn.manual_address".into());
                }
                Target::PhoneWifi(addr.into())
            }
            TransportKind::UsbNetwork => {
                let remote = parse_manual_endpoint(&address).map_err(|e| e.key().to_string())?;
                let bind_ip: Ipv4Addr = bind
                    .trim()
                    .parse()
                    .map_err(|_| "usb_net.unverified".to_string())?;
                if bind_ip.is_unspecified()
                    || bind_ip.is_loopback()
                    || bind_ip.is_multicast()
                    || bind_ip.is_broadcast()
                    || (!bind_ip.is_private() && !bind_ip.is_link_local())
                {
                    return Err("usb_net.unverified".into());
                }
                if bind_ip == *remote.ip() {
                    return Err("net.own_address".into());
                }
                Target::PhoneUsbNetwork {
                    remote: SocketAddr::V4(remote),
                    bind: SocketAddr::V4(SocketAddrV4::new(bind_ip, 0)),
                }
            }
        };
        engine()
            .begin(target, pin)
            .map_err(|_| "link.busy".to_string())
    })();
    text(&mut env, result.err().unwrap_or_default())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_validateUsbEndpoint(
    mut env: JNIEnv,
    _: JObject,
    remote: JString,
    bind: JString,
    snapshot_json: JString,
) -> jstring {
    let result = (|| -> Result<(), String> {
        let remote = jstr(&mut env, &remote)?;
        let bind = jstr(&mut env, &bind)?;
        let snap_s = jstr(&mut env, &snapshot_json)?;
        let addr = parse_manual_endpoint(&remote).map_err(|e| e.key().to_string())?;
        let bind_ip: Ipv4Addr = bind
            .trim()
            .parse()
            .map_err(|_| "net.not_local".to_string())?;
        let snap: HostPathSnapshot =
            serde_json::from_str(&snap_s).map_err(|_| "usb_net.unverified".to_string())?;
        validate_phone_usb_bind(addr, bind_ip, &snap).map_err(|e| e.key().to_string())?;
        Ok(())
    })();
    text(&mut env, result.err().unwrap_or_default())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_command(
    _: JNIEnv,
    _: JObject,
    cmd: jint,
    v: jint,
) {
    engine().dispatch(match cmd {
        1 => return,
        2 => Action::StopAll,
        3 => Action::Disconnect,
        4 => Action::Gain(v),
        5 => Action::Volume(v),
        6 => Action::Profile(v),
        7 => Action::Change(if v == 1 { Mode::Mic } else { Mode::Speakers }),
        8 => Action::Forget,
        9 => Action::Request,
        10 => Action::Fault("audio.fault".into()),
        _ => return,
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_stopDirection(
    _: JNIEnv,
    _: JObject,
    direction: jint,
) {
    if let Some(mode) = mode_of(direction) {
        engine().dispatch(Action::StopDirection(mode));
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_stopAll(_: JNIEnv, _: JObject) {
    engine().dispatch(Action::StopAll);
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_routeChanged(
    _: JNIEnv,
    _: JObject,
    generation: jlong,
    eligible: jint,
    reason: jint,
) {
    if generation > 0 {
        engine().update_route(generation, eligible != 0, reason as i64);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_startAuthorized(
    _: JNIEnv,
    _: JObject,
    attempt: jlong,
    session: jlong,
    epoch: jlong,
    mode: jint,
    purpose: jint,
) -> jint {
    if attempt <= 0 || session <= 0 || epoch < 0 {
        return -1;
    }
    let Some(mode) = mode_of(mode) else {
        return -1;
    };
    match engine().start_authorized(
        attempt as u64,
        session as u64,
        epoch as u64,
        mode,
        purpose as i64,
    ) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_resourceClosed(
    _: JNIEnv,
    _: JObject,
    id: jlong,
) {
    if id > 0 {
        engine().resource_closed(id as u64);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_key(
    env: JNIEnv,
    _: JObject,
) -> jbyteArray {
    let k = engine().trust();
    let bytes = k.as_ref().map_or(&[][..], |s| s.as_slice());
    env.byte_array_from_slice(bytes)
        .map(|a| a.into_raw())
        .unwrap_or_default()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_restore(
    env: JNIEnv,
    _: JObject,
    k: JByteArray,
) {
    if let Ok(bytes) = env.convert_byte_array(k)
        && bytes.len() >= 16
        && bytes.len() <= bm_profiles::MAX_TRUST_BUNDLE
        && !engine().active()
    {
        engine().set_trust(Some(bytes.into()))
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_gate(
    _: JNIEnv,
    _: JObject,
    direction: jint,
) -> jlong {
    mode_of(direction)
        .map(|mode| engine().audio.gate_dir(mode) as i64)
        .unwrap_or(0)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_pcm(
    env: JNIEnv,
    _: JObject,
    direction: jint,
    id: jlong,
    buffer: JByteBuffer,
    n: jint,
    channels: jint,
) -> jint {
    let Some(mode) = mode_of(direction) else {
        return -1;
    };
    let expected_channels = if mode == Mode::Mic { 1 } else { 2 };
    if id <= 0
        || channels != expected_channels
        || !(1..=8192).contains(&n)
        || n % (2 * channels) != 0
        || engine().audio.gate_dir(mode) != id as u64
    {
        return -1;
    }
    let Ok(max) = env.get_direct_buffer_capacity(&buffer) else {
        return -1;
    };
    let Ok(ptr) = env.get_direct_buffer_address(&buffer) else {
        return -1;
    };
    if max < n as usize || !(ptr as usize).is_multiple_of(2) {
        return -1;
    }
    let pcm = unsafe { std::slice::from_raw_parts_mut(ptr.cast::<i16>(), n as usize / 2) };
    if mode == Mode::Mic {
        engine().audio.capture_dir(Mode::Mic, id as u64, pcm, 1)
    } else {
        engine().audio.play_dir(Mode::Speakers, id as u64, pcm, 2)
    }
    n
}

// ---- Profile catalog / secure slot bridge ----

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profilesJson(
    mut env: JNIEnv,
    _: JObject,
) -> jstring {
    let out = engine()
        .catalog_json()
        .unwrap_or_else(|e| err_json(e.code()));
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileClearSelection(
    mut env: JNIEnv,
    _: JObject,
) -> jstring {
    let out = match engine().profile_clear_selection() {
        Ok(()) => String::new(),
        Err(e) => e.code().to_string(),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileCreateAdoptingTrust(
    mut env: JNIEnv,
    _: JObject,
    alias: JString,
    role_pc: jint,
) -> jstring {
    let mut out = String::new();
    if let Ok(alias_s) = jstr(&mut env, &alias) {
        let alias_opt = if alias_s.trim().is_empty() {
            None
        } else {
            Some(alias_s.as_str())
        };
        let role = if role_pc != 0 {
            PartnerRole::Pc
        } else {
            PartnerRole::Phone
        };
        out = match engine().profile_create_adopting_trust(alias_opt, role) {
            Ok(rec) => ok_record(&rec),
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileSelect(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
) -> jstring {
    let mut out = String::new();
    if let Ok(id) = jstr(&mut env, &id) {
        out = match engine().profile_select(&id) {
            Ok(rec) => ok_record(&rec),
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileRename(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
    alias: JString,
    expected_revision: jlong,
) -> jstring {
    let mut out = String::new();
    if let (Ok(id), Ok(alias)) = (jstr(&mut env, &id), jstr(&mut env, &alias)) {
        out = match engine().profile_rename(&id, &alias, expected_revision.max(0) as u64) {
            Ok(rec) => ok_record(&rec),
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileUpdateParams(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
    expected_revision: jlong,
    gain: jint,
    volume: jint,
    preset: jint,
    transport: jint,
) -> jstring {
    let mut out = String::new();
    if let Ok(id) = jstr(&mut env, &id) {
        let tr = if transport == 0 {
            None
        } else {
            TransportKind::from_code(transport as i64)
        };
        out = match engine().profile_update_params(
            &id,
            expected_revision.max(0) as u64,
            gain,
            volume,
            preset,
            tr,
        ) {
            Ok(rec) => ok_record(&rec),
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileReplaceTrust(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
    expected_revision: jlong,
) -> jstring {
    let mut out = String::new();
    if let Ok(id) = jstr(&mut env, &id) {
        out = match engine().profile_replace_trust(&id, expected_revision.max(0) as u64) {
            Ok((rec, old_slot)) => {
                serde_json::json!({"ok": true, "record": rec, "old_slot": old_slot}).to_string()
            }
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_profileRemove(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
) -> jstring {
    let mut out = String::new();
    if let Ok(id) = jstr(&mut env, &id) {
        out = match engine().profile_remove(&id) {
            Ok(rec) => ok_record(&rec),
            Err(e) => err_json(e.code()),
        };
    }
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_restoreSelectedTrust(
    mut env: JNIEnv,
    _: JObject,
    slot: JString,
    container: JByteArray,
) -> jint {
    let Ok(slot) = jstr(&mut env, &slot) else {
        return -1;
    };
    let Ok(bytes) = jbytes(&env, &container) else {
        return -2;
    };
    if bytes.is_empty() || bytes.len() > MAX_SLOT_CONTAINER {
        return -3;
    }
    match engine().restore_selected_trust(&slot, &bytes) {
        Ok(()) => 0,
        Err(_) => -4,
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_encodeSlotContainer(
    env: JNIEnv,
    _: JObject,
    slot: JString,
    version: jlong,
    payload: JByteArray,
) -> jbyteArray {
    let mut env = env;
    let result = (|| -> Result<Vec<u8>, ()> {
        let slot = jstr(&mut env, &slot).map_err(|_| ())?;
        let bytes = jbytes(&env, &payload).map_err(|_| ())?;
        if version <= 0 {
            return Err(());
        }
        let enc = SlotContainer::encode(&slot, version as u64, &bytes).map_err(|_| ())?;
        Ok(enc.to_vec())
    })();
    let data = result.unwrap_or_default();
    env.byte_array_from_slice(&data)
        .map(|a| a.into_raw())
        .unwrap_or_default()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_validateLegacyTrust(
    env: JNIEnv,
    _: JObject,
    bytes: JByteArray,
) -> jint {
    let Ok(data) = jbytes(&env, &bytes) else {
        return 2;
    };
    if TrustBundle::decode(&data).is_ok() {
        0
    } else if data.len() == 16 {
        1
    } else {
        2
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_takeSlotCleanup(
    mut env: JNIEnv,
    _: JObject,
) -> jstring {
    let slots: Vec<String> = engine()
        .take_slot_cleanup()
        .into_iter()
        .map(|rec| rec.trust_ref.slot)
        .collect();
    let out = serde_json::to_string(&slots).unwrap_or_else(|_| "[]".into());
    text(&mut env, out)
}

// ---- History / comparison bridge ----
// ---- History / comparison bridge ----

fn preview_session(existing_id: &str) -> Result<serde_json::Value, String> {
    let snap = engine().snapshot();
    let capture = capture_for_snapshot(&snap);
    let payload = draft_from_snapshot(&snap, capture, env!("CARGO_PKG_VERSION"), now_utc())
        .map_err(|e| e.code().to_string())?;
    let now = now_utc();
    history_with(|st| {
        if existing_id.is_empty() {
            st.preview(payload, now).map(|session| (session, false))
        } else {
            st.preview_update(existing_id, payload, now)
                .map(|session| (session, true))
        }
    })
    .map(|(session, updated)| {
        serde_json::json!({"ok": true, "session": session, "updated": updated})
    })
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyPreview(
    mut env: JNIEnv,
    _: JObject,
    existing_id: JString,
) -> jstring {
    let out = match jstr(&mut env, &existing_id).and_then(|id| preview_session(id.trim())) {
        Ok(v) => v.to_string(),
        Err(e) => err_json(&e),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historySave(
    mut env: JNIEnv,
    _: JObject,
    session_json: JString,
) -> jstring {
    let out = match jstr(&mut env, &session_json) {
        Ok(raw) => match serde_json::from_str::<SavedSession>(&raw) {
            Ok(session) => match history_with(|st| st.save(&session)) {
                Ok(out) => serde_json::json!({
                    "ok": true,
                    "id": out.saved.shell.id,
                    "replaced": out.replaced,
                    "session": out.saved,
                })
                .to_string(),
                Err(e) => err_json(&e),
            },
            Err(_) => err_json("history.corrupt"),
        },
        Err(_) => err_json("bridge.invalid"),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyList(
    mut env: JNIEnv,
    _: JObject,
    transport_code: jint,
    direction_code: jint,
) -> jstring {
    let filter = HistoryFilter {
        transport: if transport_code == 0 {
            None
        } else {
            TransportKind::from_code(transport_code as i64)
        },
        direction: mode_of(direction_code),
    };
    let out = match history_with(|st| Ok((st.list(filter), st.count()))) {
        Ok((entries, total)) => serde_json::json!({
            "ok": true,
            "entries": entries,
            "total": total,
        })
        .to_string(),
        Err(e) => err_json(&e),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyLoad(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
) -> jstring {
    let out = match jstr(&mut env, &id).and_then(|id| history_with(|st| st.load(&id))) {
        Ok(session) => serde_json::json!({"ok": true, "session": session}).to_string(),
        Err(e) => err_json(&e),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyDeleteOne(
    mut env: JNIEnv,
    _: JObject,
    id: JString,
) -> jstring {
    let out = match jstr(&mut env, &id).and_then(|id| history_with(|st| st.delete_one(&id))) {
        Ok(rep) => serde_json::json!({
            "ok": true,
            "removed": rep.removed,
            "remaining": rep.remaining,
            "failed": rep.failed,
        })
        .to_string(),
        Err(e) => err_json(&e),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyDeleteAll(
    mut env: JNIEnv,
    _: JObject,
) -> jstring {
    let out = match history_with(|st| st.delete_all()) {
        Ok(rep) => serde_json::json!({
            "ok": true,
            "removed": rep.removed,
            "remaining": rep.remaining,
            "failed": rep.failed,
        })
        .to_string(),
        Err(e) => err_json(&e),
    };
    text(&mut env, out)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_briskmic_android_NativeBridge_historyCompare(
    mut env: JNIEnv,
    _: JObject,
    a_json: JString,
    b_json: JString,
    boundary_code: jint,
    lang_code: jint,
) -> jstring {
    let out = match (jstr(&mut env, &a_json), jstr(&mut env, &b_json)) {
        (Ok(a), Ok(b)) => {
            match comparison_view_json(&a, &b, boundary_code as i64, lang_code as i64) {
                Ok(v) => v,
                Err(e) => err_json(&e),
            }
        }
        _ => err_json("bridge.invalid"),
    };
    text(&mut env, out)
}

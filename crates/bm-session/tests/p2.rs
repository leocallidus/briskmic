use bm_profiles::{ProfileError, SlotContainer};
use bm_session::*;
use std::{
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};
static ATTEMPT: AtomicU64 = AtomicU64::new(1);
static TEMP: AtomicU64 = AtomicU64::new(1);
fn st(s: Settings) -> (i32, i32, i32) {
    (s.gain, s.volume, s.profile)
}

struct Stub;
impl Platform for Stub {}

#[derive(Default)]
struct CountingPlatform {
    publish: AtomicUsize,
    announce: AtomicUsize,
    reverse: AtomicUsize,
    verify: Mutex<Vec<(SocketAddr, Option<SocketAddr>)>>,
    reject_verify: bool,
}
impl Platform for CountingPlatform {
    fn publish(&self, _addr: SocketAddr) -> anyhow::Result<Box<dyn Send>> {
        self.publish.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(()))
    }
    fn announce_usb(&self, _addr: SocketAddr) -> anyhow::Result<Box<dyn Send>> {
        self.announce.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(()))
    }
    fn reverse(&self, _ports: [u16; 2]) -> anyhow::Result<Box<dyn Send>> {
        self.reverse.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(()))
    }
    fn verify_usb_network(
        &self,
        local: SocketAddr,
        peer: Option<SocketAddr>,
    ) -> Result<(), String> {
        self.verify.lock().unwrap().push((local, peer));
        if self.reject_verify {
            return Err("usb_net.unverified".into());
        }
        // Model-time approval only: production adapters require a verified
        // private USB adapter from the OS snapshot.
        if local.ip() == Ipv4Addr::LOCALHOST {
            Ok(())
        } else {
            Err("usb_net.unverified".into())
        }
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "briskmic-p2-{name}-{}-{}",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn wait(e: &Engine, check: impl Fn(&Snapshot) -> bool) {
    let t = Instant::now();
    while !check(&e.snapshot()) {
        let s = e.snapshot();
        assert!(
            t.elapsed() < Duration::from_secs(6) && s.phase != Phase::Failed,
            "phase={:?} code={} mic={:?} spk={:?}",
            s.phase,
            s.notice_code,
            s.mic.phase,
            s.speakers.phase
        );
        sleep(Duration::from_millis(5));
    }
}

fn phone_start(e: &Engine, mode: Mode, purpose: i64) -> u64 {
    let s = e.snapshot();
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    e.start_authorized(attempt, s.session, s.consent_epoch, mode, purpose)
        .unwrap();
    attempt
}

fn usb_network_pair(pc: &Arc<Engine>, phone: &Arc<Engine>) -> (SocketAddr, SocketAddr) {
    let addr = SocketAddr::from(([127, 0, 0, 1], 0));
    pc.begin(Target::ServeUsbNetwork(addr), String::new())
        .unwrap();
    wait(pc, |s| s.phase == Phase::Listening);
    let shown: SocketAddr = pc.snapshot().listen_addr.parse().expect("listen address");
    assert_ne!(shown.ip(), Ipv4Addr::UNSPECIFIED);
    phone
        .begin(
            Target::PhoneUsbNetwork {
                remote: shown,
                bind: SocketAddr::from(([127, 0, 0, 1], 0)),
            },
            pc.snapshot().code,
        )
        .unwrap();
    wait(pc, |s| s.phase == Phase::Confirm);
    pc.dispatch(Action::Allow);
    wait(phone, |s| s.phase == Phase::Ready);
    wait(pc, |s| s.phase == Phase::Ready);
    (shown, addr)
}

struct NamedPlatform(&'static str);
impl Platform for NamedPlatform {
    fn device_name(&self) -> String {
        self.0.into()
    }
}

#[test]
fn hello_device_names_feed_ui_and_default_pair_alias() {
    let pc = Engine::new(Arc::new(NamedPlatform("work-pc")));
    let phone = Engine::new(Arc::new(NamedPlatform("Pixel 8 Pro")));
    usb_network_pair(&pc, &phone);
    assert_eq!(pc.snapshot().peer_name, "Pixel 8 Pro");
    assert_eq!(phone.snapshot().peer_name, "work-pc");
    // New pairs use the remote device name instead of a generic Android/PC.
    let pc_pair = pc
        .profile_create_adopting_trust(None, PartnerRole::Phone)
        .unwrap();
    assert_eq!(pc_pair.alias, "Pixel 8 Pro");
    let phone_pair = phone
        .profile_create_adopting_trust(None, PartnerRole::Pc)
        .unwrap();
    assert_eq!(phone_pair.alias, "work-pc");
    pc.dispatch(Action::Disconnect);
    phone.dispatch(Action::Disconnect);
    wait(&pc, |s| s.phase == Phase::Idle);
    wait(&phone, |s| s.phase == Phase::Idle);
}

#[test]
fn usb_network_transport_negotiates_summaries_and_skips_adb_and_dns_sd() {
    let pc_platform = Arc::new(CountingPlatform::default());
    let pc = Engine::new(pc_platform.clone());
    let phone = Engine::new(Arc::new(Stub));
    usb_network_pair(&pc, &phone);
    let ps = pc.snapshot();
    let hs = phone.snapshot();
    assert_eq!(ps.transport, TransportKind::UsbNetwork);
    assert_eq!(hs.transport, TransportKind::UsbNetwork);
    assert!(ps.summaries && hs.summaries);
    assert_eq!(pc_platform.reverse.load(Ordering::Relaxed), 0);
    assert_eq!(pc_platform.publish.load(Ordering::Relaxed), 0);
    assert_eq!(pc_platform.announce.load(Ordering::Relaxed), 1);
    let calls = pc_platform.verify.lock().unwrap().clone();
    assert!(calls.len() >= 2, "path must be rechecked: {calls:?}");
    assert!(calls[0].1.is_none());
    assert!(calls.iter().any(|(_, peer)| peer.is_some()));
    assert_eq!(pc.audio.gate(), 0);
    assert_eq!(phone.audio.gate(), 0);

    // Start Mic (phone source -> PC receiver), feed synthetic frames, and wait
    // for the periodic cumulative SESSION_STATS to reach the source side.
    phone_start(&phone, Mode::Mic, 1);
    wait(&phone, |s| s.phase == Phase::Waiting);
    let gate = phone.audio.gate_dir(Mode::Mic);
    assert_ne!(gate, 0);
    for _ in 0..20 {
        phone.audio.capture_dir(Mode::Mic, gate, &[1234; 240], 1);
        sleep(Duration::from_millis(5));
    }
    wait(&pc, |s| s.mic.phase == Phase::Live);
    let mut out = [0i16; 240];
    pc.audio
        .play_dir(Mode::Mic, pc.audio.gate_dir(Mode::Mic), &mut out, 1);
    assert!(out.contains(&1234));

    // The PC is the Mic receiver and sends SESSION_STATS to the phone source.
    // Feed continuously so sequence numbers stay aligned with the playout
    // deadline, and wait for a periodic non-final summary with app samples.
    let t = Instant::now();
    let mut periodic: Option<SessionSummary> = None;
    while t.elapsed() < Duration::from_secs(6) {
        phone.audio.capture_dir(Mode::Mic, gate, &[1234; 240], 1);
        sleep(Duration::from_millis(5));
        let s = phone.snapshot();
        if s.mic.summary_from_peer
            && !s.mic.summary_final
            && let Some(sum) = s.mic.summary.clone()
            && sum.expected > 0
            && sum.app.n > 0
        {
            periodic = Some(sum);
            break;
        }
    }
    let periodic = periodic.expect("periodic SESSION_STATS with app samples on source");
    assert_eq!(periodic.direction, Mode::Mic);
    assert!(periodic.validate().is_ok());
    assert!(!periodic.final_stream);
    assert!(
        pc.snapshot()
            .mic
            .summary
            .as_ref()
            .is_some_and(|s| s.expected > 0)
    );
    assert!(!pc.snapshot().mic.summary_from_peer);

    // Stop with resource release confirmation; final summary must mark final
    // and remain available after the link closes.
    let local_pc_gate = pc.audio.gate_dir(Mode::Mic);
    pc.dispatch(Action::StopDirection(Mode::Mic));
    wait(&phone, |s| s.mic.phase == Phase::Stopping);
    phone.resource_closed(gate);
    wait(&pc, |s| s.mic.phase == Phase::Muted);
    wait(&phone, |s| s.mic.phase == Phase::Muted);
    let final_summary = pc
        .snapshot()
        .mic
        .summary
        .clone()
        .expect("local final summary");
    assert!(final_summary.final_stream);
    assert!(final_summary.validate().is_ok());
    assert!(!pc.snapshot().mic.summary_from_peer);
    assert!(final_summary.app.n > 0);
    assert!(final_summary.app.p50_us.is_some());
    assert!(final_summary.app.n > 0);
    assert!(final_summary.app.p50_us.is_some());
    let peer_final = phone
        .snapshot()
        .mic
        .summary
        .clone()
        .expect("final summary reached source");
    assert!(peer_final.final_stream);
    assert!(peer_final.validate().is_ok());
    assert!(phone.snapshot().mic.summary_from_peer);
    let _ = local_pc_gate;
    pc.dispatch(Action::Disconnect);
    phone.dispatch(Action::Disconnect);
    wait(&pc, |s| s.phase == Phase::Idle);
    wait(&phone, |s| s.phase == Phase::Idle);
    assert_eq!(pc.audio.gate(), 0);
    assert_eq!(phone.audio.gate(), 0);
}

#[test]
fn rejected_usb_path_fails_before_any_audio_or_adb() {
    let platform = Arc::new(CountingPlatform {
        reject_verify: true,
        ..Default::default()
    });
    let pc = Engine::new(platform.clone());
    let addr = SocketAddr::from(([192, 168, 42, 129], 47619));
    pc.begin(Target::ServeUsbNetwork(addr), String::new())
        .unwrap();
    let t = Instant::now();
    while pc.snapshot().phase != Phase::Failed {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "verification did not fail"
        );
        sleep(Duration::from_millis(5));
    }
    assert_eq!(pc.snapshot().notice_code, "usb_net.unverified");
    assert_eq!(pc.audio.gate(), 0);
    assert_eq!(platform.reverse.load(Ordering::Relaxed), 0);
    assert_eq!(platform.publish.load(Ordering::Relaxed), 0);
    assert_eq!(platform.announce.load(Ordering::Relaxed), 0);
}

#[test]
fn wifi_path_never_calls_adb_backend() {
    let platform = Arc::new(CountingPlatform::default());
    let pc = Engine::new(platform.clone());
    let phone = Engine::new(Arc::new(Stub));
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let addr = sock.local_addr().unwrap();
    drop(sock);
    pc.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&pc, |s| s.phase == Phase::Listening);
    phone
        .begin(Target::PhoneWifi(addr), pc.snapshot().code)
        .unwrap();
    wait(&pc, |s| s.phase == Phase::Confirm);
    pc.dispatch(Action::Allow);
    wait(&pc, |s| s.phase == Phase::Ready);
    assert_eq!(platform.reverse.load(Ordering::Relaxed), 0);
    assert_eq!(platform.publish.load(Ordering::Relaxed), 1);
    pc.dispatch(Action::Disconnect);
    phone.dispatch(Action::Disconnect);
    wait(&pc, |s| s.phase == Phase::Idle);
    wait(&phone, |s| s.phase == Phase::Idle);
}

#[test]
fn profile_catalog_keeps_pairs_params_and_slots_isolated() {
    let dir = temp_dir("profiles");
    let e = Engine::new(Arc::new(Stub));
    e.set_data_dir(dir.clone()).unwrap();
    let a = e
        .profile_create_new(Some("Дом"), PartnerRole::Phone)
        .unwrap();
    let a = e
        .profile_update_params(
            &a.id,
            a.record_revision,
            6,
            70,
            1,
            Some(TransportKind::UsbNetwork),
        )
        .unwrap();
    let b = e
        .profile_create_new(Some("Работа"), PartnerRole::Phone)
        .unwrap();
    let b = e
        .profile_update_params(
            &b.id,
            b.record_revision,
            -3,
            25,
            3,
            Some(TransportKind::WifiLan),
        )
        .unwrap();
    assert_ne!(a.id, b.id);
    assert_ne!(a.trust_ref.slot, b.trust_ref.slot);
    // §7.4: update only B's volume from the phone and reopen each pair.
    let b2 = e
        .profile_update_params(
            &b.id,
            b.record_revision,
            -3,
            35,
            3,
            Some(TransportKind::WifiLan),
        )
        .unwrap();
    assert_eq!(e.profile_select(&a.id).unwrap().settings().gain, 6);
    assert_eq!(st(e.snapshot().settings), st(a.settings()));
    let sel_b = e.profile_select(&b.id).unwrap();
    assert_eq!(sel_b.record_revision, b2.record_revision);
    assert_eq!(st(e.snapshot().settings), (-3, 35, 3));
    // Rename is local-only and revision-guarded; stale revision is rejected.
    let renamed = e
        .profile_rename(&b.id, "Студия", sel_b.record_revision)
        .unwrap();
    assert_eq!(renamed.alias, "Студия");
    assert_eq!(e.snapshot().profile_alias, "Студия");
    assert_eq!(
        e.profile_rename(&a.id, "Дом 2", 1),
        Err(ProfileError::RevisionConflict)
    );
    // Removing non-selected A leaves B and its settings untouched.
    let removed_a = e.profile_remove(&a.id).unwrap();
    assert_eq!(removed_a.trust_ref.slot, a.trust_ref.slot);
    assert_eq!(e.snapshot().profile_id, b.id);
    assert_eq!(st(e.snapshot().settings), (-3, 35, 3));
    assert_eq!(e.profile_list_sorted().len(), 1);
    // New pair after deletion gets a fresh ID and safe defaults, never A's data.
    let c = e
        .profile_create_new(Some("Дом"), PartnerRole::Phone)
        .unwrap();
    assert_ne!(c.id, a.id);
    assert_ne!(c.trust_ref.slot, a.trust_ref.slot);
    assert_eq!(st(c.settings()), (0, 80, 1));
    // Restart/readback keeps IDs and names; no duplicate import.
    let e2 = Engine::new(Arc::new(Stub));
    e2.set_data_dir(dir.clone()).unwrap();
    assert_eq!(e2.profile_list_sorted().len(), 2);
    assert_eq!(e2.profile_select(&b.id).unwrap().alias, "Студия");
    assert_eq!(st(e2.snapshot().settings), (-3, 35, 3));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn slot_container_binding_rejects_wrong_slot_corruption_and_wrong_owner() {
    let dir = temp_dir("slots");
    let e = Engine::new(Arc::new(Stub));
    e.set_data_dir(dir.clone()).unwrap();
    // No pair was confirmed yet, so adopting trust must fail.
    assert_eq!(
        e.profile_create_adopting_trust(None, PartnerRole::Phone)
            .unwrap_err(),
        ProfileError::Corrupt
    );
    let rec = e
        .profile_create_new(Some("Pair"), PartnerRole::Phone)
        .unwrap();
    assert!(
        e.restore_selected_trust("other", b"not-a-container")
            .is_err()
    );
    let container =
        SlotContainer::encode(&rec.trust_ref.slot, rec.trust_ref.version, b"secret").unwrap();
    // Valid container bytes, but the payload is not a pinned TrustBundle: must
    // never be accepted as a verified saved identity.
    assert_eq!(
        e.restore_selected_trust(&rec.trust_ref.slot, &container),
        Err("storage.corrupt")
    );
    let mut tampered = container.to_vec();
    tampered[container.len() - 1] ^= 1;
    assert_eq!(
        e.restore_selected_trust(&rec.trust_ref.slot, &tampered),
        Err("storage.corrupt")
    );
    assert!(!e.snapshot().trusted);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn catalog_limit_allows_sixteen_and_rejects_seventeenth_without_eviction() {
    let e = Engine::new(Arc::new(Stub));
    let mut ids = Vec::new();
    for i in 0..16 {
        let r = e
            .profile_create_new(Some(&format!("Pair {i}")), PartnerRole::Phone)
            .unwrap();
        ids.push(r.id);
    }
    let err = e
        .profile_create_new(Some("Overflow"), PartnerRole::Phone)
        .unwrap_err();
    assert_eq!(err, ProfileError::Limit);
    assert_eq!(e.profile_list_sorted().len(), 16);
    for id in ids {
        assert!(e.profile_record(&id).is_some());
    }
}

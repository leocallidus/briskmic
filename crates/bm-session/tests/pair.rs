use bm_session::*;
use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread::sleep,
    time::{Duration, Instant},
};
struct Stub;
impl Platform for Stub {}
static ATTEMPT: AtomicU64 = AtomicU64::new(1);
fn phone_start(e: &Engine) -> u64 {
    let s = e.snapshot();
    let purpose = if s.test_requested {
        if s.mode == Mode::Mic { 2 } else { 3 }
    } else {
        1
    };
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    e.start_authorized(attempt, s.session, s.consent_epoch, s.mode, purpose)
        .unwrap();
    attempt
}
fn connect(a: &Arc<Engine>, b: &Arc<Engine>) {
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(a, |s| s.phase == Phase::Listening);
    b.begin(Target::PhoneWifi(addr), a.snapshot().code).unwrap();
    wait(a, |s| s.phase == Phase::Confirm);
    a.dispatch(Action::Allow);
    wait(b, |s| s.phase == Phase::Ready);
    wait(a, |s| s.phase == Phase::Ready);
}
fn wait(e: &Engine, check: impl Fn(&Snapshot) -> bool) {
    let t = Instant::now();
    while !check(&e.snapshot()) {
        let s = e.snapshot();
        assert!(
            t.elapsed() < Duration::from_secs(5) && s.phase != Phase::Failed,
            "{:?} {}",
            s.phase,
            s.notice_code
        );
        sleep(Duration::from_millis(5));
    }
}
#[test]
fn wifi_pair_mic_mute_then_speakers() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Listening);
    b.begin(Target::PhoneWifi(addr), a.snapshot().code).unwrap();
    wait(&a, |s| s.phase == Phase::Confirm);
    a.dispatch(Action::Allow);
    wait(&b, |s| s.phase == Phase::Ready);
    assert_eq!(a.audio.gate(), 0);
    phone_start(&b);
    wait(&b, |s| s.phase == Phase::Waiting);
    for _ in 0..15 {
        b.audio.capture(b.audio.gate(), &[1234; 240], 1);
        sleep(Duration::from_millis(5));
    }
    wait(&a, |s| s.phase == Phase::Live);
    let mut samples = [0; 240];
    a.audio.play(a.audio.gate(), &mut samples, 1);
    assert!(samples.contains(&1234));
    a.dispatch(Action::Stop);
    a.audio.play(a.audio.gate(), &mut samples, 1);
    assert_eq!(samples, [0; 240]);
    wait(&b, |s| s.phase == Phase::Muted);
    wait(&a, |s| s.phase == Phase::Muted);
    a.dispatch(Action::Change(Mode::Speakers));
    wait(&b, |s| s.mode == Mode::Speakers);
    // A repeated request is not consent from the desktop.
    b.dispatch(Action::Request);
    wait(&a, |s| s.requested);
    b.dispatch(Action::Request);
    sleep(Duration::from_millis(80));
    assert_eq!(a.audio.gate(), 0);
    assert_eq!(a.snapshot().phase, Phase::Ready);
    a.dispatch(Action::Start);
    wait(&b, |s| s.requested);
    phone_start(&b);
    wait(&a, |s| s.phase == Phase::Waiting);
    let mut stereo = [0; 480];
    stereo[0] = 10000;
    stereo[1] = -10000;
    for _ in 0..15 {
        a.audio.capture(a.audio.gate(), &stereo, 2);
        sleep(Duration::from_millis(5));
    }
    wait(&b, |s| s.phase == Phase::Live);
    b.audio.play(b.audio.gate(), &mut stereo, 2);
    assert_eq!(&stereo[..2], &[8000, -8000]);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn private_probe_and_reconnect_stay_silent() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    let addr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Listening);
    b.begin(Target::PhoneWifi(addr), a.snapshot().code).unwrap();
    wait(&a, |s| s.phase == Phase::Confirm);
    a.dispatch(Action::Allow);
    wait(&b, |s| s.phase == Phase::Ready);
    a.dispatch(Action::Test);
    wait(&b, |s| s.test_requested);
    assert_eq!(b.audio.gate(), 0);
    phone_start(&b);
    wait(&b, |s| s.phase == Phase::Testing);
    for _ in 0..16 {
        b.audio.capture(b.audio.gate(), &[1234; 240], 1);
        sleep(Duration::from_millis(5))
    }
    wait(&a, |s| s.test_ms >= 30);
    assert_eq!(a.audio.gate(), 0);
    let mut out = [1; 240];
    a.audio.play(0, &mut out, 1);
    assert_eq!(out, [0; 240]);
    let probe_resource = b.audio.gate();
    assert_ne!(probe_resource, 0);
    a.dispatch(Action::FinishTest);
    wait(&b, |s| s.phase == Phase::Stopping);
    b.resource_closed(probe_resource);
    wait(&b, |s| s.phase == Phase::Muted);
    wait(&a, |s| s.phase == Phase::Review);
    a.dispatch(Action::Stop);
    wait(&a, |s| s.phase == Phase::Muted);
    assert_eq!(a.probe.lock().unwrap().duration(), 0);
    phone_start(&b);
    wait(&b, |s| s.phase == Phase::Waiting);
    let previous = b.audio.gate();
    b.dispatch(Action::Disconnect);
    wait(&b, |s| s.phase == Phase::Idle);
    wait(&a, |s| s.phase == Phase::Idle);
    assert_eq!(a.audio.gate(), 0);
    while a.active() || b.active() {
        sleep(Duration::from_millis(10));
    }
    let first_session = b.snapshot().session;
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Listening);
    assert!(a.snapshot().code.is_empty());
    b.begin(Target::PhoneWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Ready);
    wait(&b, |s| s.phase == Phase::Ready);
    assert_ne!(b.snapshot().session, 0);
    assert_ne!(b.snapshot().session, first_session);
    assert_eq!(a.audio.gate(), 0);
    assert_eq!(b.audio.gate(), 0);
    phone_start(&b);
    wait(&b, |s| s.phase == Phase::Waiting);
    assert_ne!(previous, b.audio.gate());
    b.dispatch(Action::Disconnect);
    a.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn stale_and_wrong_purpose_consent_cannot_start() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    connect(&a, &b);
    let s = b.snapshot();
    assert_ne!(s.session, 0);
    assert_eq!(b.audio.gate(), 0);

    // An old unbound Action::Start (the former JNI command path) does nothing.
    b.dispatch(Action::Start);
    sleep(Duration::from_millis(80));
    assert_eq!(b.audio.gate(), 0);
    assert_eq!(b.snapshot().phase, Phase::Ready);
    assert!(!b.snapshot().outgoing);

    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    assert!(
        b.start_authorized(attempt, s.session, s.consent_epoch, s.mode, 2)
            .is_err()
    );
    assert!(
        b.start_authorized(attempt, s.session + 1, s.consent_epoch, s.mode, 1)
            .is_err()
    );
    assert!(
        b.start_authorized(attempt, s.session, s.consent_epoch + 1, s.mode, 1)
            .is_err()
    );
    assert!(
        b.start_authorized(attempt, s.session, s.consent_epoch, Mode::Speakers, 1)
            .is_err()
    );

    // A valid grant works once; a duplicate attempt is rejected.
    b.start_authorized(attempt, s.session, s.consent_epoch, Mode::Mic, 1)
        .unwrap();
    wait(&b, |s| s.phase == Phase::Waiting);
    b.dispatch(Action::Stop);
    wait(&b, |s| s.phase == Phase::Muted);
    assert_eq!(b.audio.gate(), 0);
    assert!(
        b.start_authorized(attempt + 1, s.session, s.consent_epoch, Mode::Mic, 1)
            .is_err(),
        "consent epoch changed after stop"
    );

    // Probe consent is a different purpose and cannot authorize Live speech.
    a.dispatch(Action::Test);
    wait(&b, |s| s.test_requested);
    let probe = b.snapshot();
    let live_attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    assert!(
        b.start_authorized(
            live_attempt,
            probe.session,
            probe.consent_epoch,
            Mode::Mic,
            1
        )
        .is_err()
    );
    assert_eq!(b.audio.gate(), 0);
    b.start_authorized(
        live_attempt + 1,
        probe.session,
        probe.consent_epoch,
        Mode::Mic,
        2,
    )
    .unwrap();
    wait(&b, |s| s.phase == Phase::Testing);

    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn stopped_waits_for_android_resource_release() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    connect(&a, &b);
    phone_start(&b);
    wait(&b, |s| s.phase == Phase::Waiting);
    let mut pcm = [0i16; 240];
    for _ in 0..15 {
        b.audio.capture(b.audio.gate(), &[4321; 240], 1);
        sleep(Duration::from_millis(5));
    }
    wait(&a, |s| s.phase == Phase::Live);
    let resource = b.audio.gate();
    let epoch_b = b.snapshot().consent_epoch;
    let epoch_a = a.snapshot().consent_epoch;
    assert_ne!(resource, 0);
    a.audio.play(resource, &mut pcm, 1);
    assert!(pcm.contains(&4321));
    // Periodic statistics arrive and bump UI generation, but must not revoke
    // a valid consent/session epoch.
    sleep(Duration::from_millis(320));
    assert_eq!(a.snapshot().consent_epoch, epoch_a);
    assert_eq!(b.snapshot().consent_epoch, epoch_b);

    // Desktop stops; phone closes its gate immediately but must not report
    // STOPPED(resource_closed=1) before Kotlin releases AudioRecord.
    a.dispatch(Action::Stop);
    wait(&b, |s| s.phase == Phase::Stopping);
    assert_eq!(b.audio.gate(), 0);
    sleep(Duration::from_millis(120));
    assert_eq!(a.snapshot().phase, Phase::Stopping);
    assert_eq!(a.audio.gate(), 0);

    b.resource_closed(resource);
    wait(&a, |s| s.phase == Phase::Muted);
    wait(&b, |s| s.phase == Phase::Muted);
    assert_eq!(a.audio.gate(), 0);
    assert_eq!(b.audio.gate(), 0);

    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn stop_clears_grant_before_queued_start_is_processed() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    connect(&a, &b);
    let s = b.snapshot();
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    // Queue Start and Stop back-to-back from the caller; the stop must win.
    b.start_authorized(attempt, s.session, s.consent_epoch, Mode::Mic, 1)
        .unwrap();
    b.dispatch(Action::Stop);
    sleep(Duration::from_millis(120));
    assert_eq!(b.audio.gate(), 0);
    assert_ne!(b.snapshot().phase, Phase::Waiting);
    assert_ne!(b.snapshot().phase, Phase::Live);
    assert!(!b.snapshot().outgoing);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn trust_bundle_restores_pinned_keys_and_rejects_key_change() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    connect(&a, &b);
    let a_bundle = a.trust().expect("desktop trust bundle");
    let b_bundle = b.trust().expect("phone trust bundle");
    assert!(a_bundle.len() > 16);
    assert!(b_bundle.len() > 16);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);

    // Fresh processes restore both long-term identities and peer pins.
    let a2 = Engine::new(Arc::new(Stub));
    let b2 = Engine::new(Arc::new(Stub));
    a2.set_trust(Some(a_bundle.clone()));
    b2.set_trust(Some(b_bundle.clone()));
    assert!(a2.snapshot().trusted && b2.snapshot().trusted);
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a2.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a2, |s| s.phase == Phase::Listening);
    assert!(a2.snapshot().code.is_empty());
    b2.begin(Target::PhoneWifi(addr), String::new()).unwrap();
    wait(&a2, |s| s.phase == Phase::Ready);
    wait(&b2, |s| s.phase == Phase::Ready);
    a2.dispatch(Action::Disconnect);
    b2.dispatch(Action::Disconnect);
    wait(&a2, |s| s.phase == Phase::Idle);
    wait(&b2, |s| s.phase == Phase::Idle);

    // A new phone identity cannot silently pair with the restored desktop;
    // it must not fall back to first-contact bootstrap.
    let fake = Engine::new(Arc::new(Stub));
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a2.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a2, |s| s.phase == Phase::Listening);
    fake.begin(Target::PhoneWifi(addr), String::new()).unwrap();
    let t = Instant::now();
    while !matches!(fake.snapshot().phase, Phase::Failed | Phase::Idle) {
        let s = fake.snapshot();
        assert!(
            t.elapsed() < Duration::from_secs(5),
            "key change timed out: {:?} {} / pc {:?}",
            s.phase,
            s.notice_code,
            a2.snapshot().phase
        );
        sleep(Duration::from_millis(5));
    }
    sleep(Duration::from_millis(100));
    assert_ne!(a2.snapshot().phase, Phase::Ready);
    assert_ne!(fake.snapshot().phase, Phase::Ready);
    a2.dispatch(Action::Disconnect);
    wait(&a2, |s| s.phase == Phase::Idle);
}

#[test]
fn five_wrong_codes_clear_code_and_pause_pairing() {
    let a = Engine::new(Arc::new(Stub));
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Listening);
    let real = a.snapshot().code;
    let wrong = if real == "00000000" {
        "00000001".to_owned()
    } else {
        "00000000".to_owned()
    };
    for attempt in 1..=5 {
        let generation = a.snapshot().generation;
        let b = Engine::new(Arc::new(Stub));
        b.begin(Target::PhoneWifi(addr), wrong.clone()).unwrap();
        let t = Instant::now();
        while !matches!(b.snapshot().phase, Phase::Failed | Phase::Idle) {
            assert!(t.elapsed() < Duration::from_secs(5), "phone attempt hung");
            sleep(Duration::from_millis(5));
        }
        if attempt < 5 {
            let t = Instant::now();
            while a.snapshot().generation <= generation || a.snapshot().phase != Phase::Listening {
                assert!(
                    t.elapsed() < Duration::from_secs(3),
                    "desktop attempt did not finish: {:?} {}",
                    a.snapshot().phase,
                    a.snapshot().notice_code
                );
                sleep(Duration::from_millis(5));
            }
        }
    }
    let t = Instant::now();
    while a.snapshot().notice_code != "pair.too_many" {
        assert!(
            t.elapsed() < Duration::from_secs(3),
            "no lockout notice: {:?} {}",
            a.snapshot().phase,
            a.snapshot().notice_code
        );
        sleep(Duration::from_millis(5));
    }
    assert!(a.snapshot().code.is_empty());
    a.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
}

#[test]
fn forget_clears_trust_and_pair_audio_settings() {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    connect(&a, &b);
    a.settings(Settings {
        gain: 7,
        volume: 55,
        profile: 3,
    });
    assert!(a.trust().is_some() && b.trust().is_some());
    a.dispatch(Action::Forget);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
    assert!(a.trust().is_none());
    assert!(b.trust().is_none());
    assert!(!a.snapshot().trusted && !b.snapshot().trusted);
    assert_eq!(a.snapshot().settings.gain, 0);
    assert_eq!(a.snapshot().settings.volume, 80);
    assert_eq!(a.snapshot().settings.profile, 1);
}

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
static ATTEMPT: AtomicU64 = AtomicU64::new(1);
struct Stub;
impl Platform for Stub {}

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
fn connect_with_route() -> (Arc<Engine>, Arc<Engine>) {
    let a = Engine::new(Arc::new(Stub));
    let b = Engine::new(Arc::new(Stub));
    b.set_route(1, true, 0);
    let addr: SocketAddr = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    a.begin(Target::ServeWifi(addr), String::new()).unwrap();
    wait(&a, |s| s.phase == Phase::Listening);
    b.begin(Target::PhoneWifi(addr), a.snapshot().code).unwrap();
    wait(&a, |s| s.phase == Phase::Confirm);
    a.dispatch(Action::Allow);
    wait(&a, |s| s.phase == Phase::Ready);
    wait(&b, |s| s.phase == Phase::Ready);
    assert!(a.snapshot().extension);
    assert!(b.snapshot().extension);
    assert!(a.snapshot().duplex_capable);
    wait(&a, |s| s.route_eligible);
    (a, b)
}
fn phone_start(b: &Engine, mode: Mode, purpose: i64) -> u64 {
    let s = b.snapshot();
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    b.start_authorized(attempt, s.session, s.consent_epoch, mode, purpose)
        .unwrap();
    attempt
}
fn feed_pcm(e: &Engine, mode: Mode, sample_l: i16, sample_r: i16) {
    let id = e.audio.gate_dir(mode);
    if mode == Mode::Mic {
        e.audio.capture_dir(Mode::Mic, id, &[sample_l; 240], 1);
    } else {
        let mut frame = [0i16; 480];
        for pair in frame.as_chunks_mut::<2>().0 {
            pair[0] = sample_l;
            pair[1] = sample_r;
        }
        e.audio.capture_dir(Mode::Speakers, id, &frame, 2);
    }
}
fn start_speakers_single(a: &Engine, b: &Engine) {
    a.dispatch(Action::Change(Mode::Speakers));
    wait(a, |s| s.mode == Mode::Speakers);
    wait(b, |s| s.mode == Mode::Speakers);
    a.dispatch(Action::Start);
    wait(b, |s| s.speakers.requested);
    phone_start(b, Mode::Speakers, 1);
    wait(a, |s| s.speakers.phase == Phase::Waiting);
    wait(b, |s| s.speakers.phase == Phase::Waiting);
    for _ in 0..20 {
        feed_pcm(a, Mode::Speakers, 10000, -10000);
        sleep(Duration::from_millis(5));
    }
    wait(a, |s| s.speakers.phase == Phase::Live);
    wait(b, |s| s.speakers.phase == Phase::Live);
}
fn start_mic_single(a: &Engine, b: &Engine) {
    phone_start(b, Mode::Mic, 1);
    wait(b, |s| s.mic.phase == Phase::Waiting);
    wait(a, |s| s.mic.phase == Phase::Waiting);
    for _ in 0..20 {
        feed_pcm(b, Mode::Mic, 4321, 4321);
        sleep(Duration::from_millis(5));
    }
    wait(a, |s| s.mic.phase == Phase::Live);
    wait(b, |s| s.mic.phase == Phase::Live);
}

#[test]
fn speakers_then_add_mic_duplex_independent_controls_and_ids() {
    let (a, b) = connect_with_route();
    start_speakers_single(&a, &b);
    let spk_id = a.snapshot().speakers.stream;
    assert_ne!(spk_id, 0);
    assert_eq!(b.audio.gate_dir(Mode::Speakers), spk_id);
    assert!(!a.snapshot().mic.phase.active() && a.snapshot().mic.phase.online());
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);

    // PC explicitly adds the second direction; phone still must confirm Mic.
    a.dispatch(Action::AddDirection(Mode::Mic));
    wait(&b, |s| {
        s.pending_intent == Some(Mode::Mic) && s.mic.requested
    });
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(a.snapshot().speakers.stream, spk_id);

    phone_start(&b, Mode::Mic, 1);
    wait(&a, |s| s.mic.phase == Phase::Waiting);
    wait(&b, |s| s.mic.phase == Phase::Waiting);
    let mic_id = b.audio.gate_dir(Mode::Mic);
    assert_ne!(mic_id, 0);
    assert_ne!(mic_id, spk_id);
    assert_eq!(a.audio.gate_dir(Mode::Mic), mic_id);
    for _ in 0..20 {
        feed_pcm(&b, Mode::Mic, 2500, 2500);
        feed_pcm(&a, Mode::Speakers, 12000, -12000);
        sleep(Duration::from_millis(5));
    }
    wait(&a, |s| {
        s.mic.phase == Phase::Live && s.speakers.phase == Phase::Live
    });
    wait(&b, |s| {
        s.mic.phase == Phase::Live && s.speakers.phase == Phase::Live
    });
    // Speaker ID and audio continue while mic produces a different signal.
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    assert_eq!(b.snapshot().mic.stream, mic_id);
    let mut mic_out = [0i16; 240];
    let mut spk_out = [0i16; 480];
    let mut got_mic = false;
    let mut got_spk = false;
    // Drain both outputs at device cadence while feeding deterministic signals.
    for _ in 0..120 {
        feed_pcm(&b, Mode::Mic, 2500, 2500);
        feed_pcm(&a, Mode::Speakers, 12000, -12000);
        sleep(Duration::from_millis(5));
        a.audio.play_dir(Mode::Mic, mic_id, &mut mic_out, 1);
        if mic_out.contains(&2500) && !mic_out.contains(&12000) {
            got_mic = true;
        }
        b.audio.play_dir(Mode::Speakers, spk_id, &mut spk_out, 2);
        // Default stream volume is 80%: 12000 * 0.8 = 9600, distinct L/R.
        if spk_out.contains(&9600) && spk_out.contains(&-9600) {
            got_spk = true;
        }
        if got_mic && got_spk {
            break;
        }
    }
    assert!(got_mic, "Mic path did not deliver its own PCM");
    assert!(got_spk, "Speakers path did not deliver its own L/R PCM");

    // Mute Mic: only Mic stops; Speakers stream/ID continues.
    let mic_gate_before = b.audio.gate_dir(Mode::Mic);
    a.dispatch(Action::StopDirection(Mode::Mic));
    wait(&b, |s| s.mic.phase == Phase::Stopping);
    assert_eq!(
        b.audio.gate_dir(Mode::Mic),
        0,
        "local mic gate closes first"
    );
    assert_eq!(b.audio.gate_dir(Mode::Speakers), spk_id);
    assert_eq!(a.audio.gate_dir(Mode::Speakers), spk_id);
    b.resource_closed(mic_gate_before);
    wait(&a, |s| s.mic.phase == Phase::Muted);
    wait(&b, |s| s.mic.phase == Phase::Muted);
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    assert_eq!(a.snapshot().speakers.phase, Phase::Live);
    assert_eq!(b.snapshot().speakers.stream, spk_id);
    assert_eq!(b.snapshot().speakers.phase, Phase::Live);
    // Mic still silent on PC.
    a.audio.play_dir(Mode::Mic, mic_id, &mut mic_out, 1);
    assert_eq!(mic_out, [0; 240]);

    // Pause Speakers: Mic stays muted, speakers paused; no auto restart.
    a.dispatch(Action::StopDirection(Mode::Speakers));
    wait(&b, |s| s.speakers.phase == Phase::Stopping);
    let spk_gate = b.audio.gate_dir(Mode::Speakers);
    assert_eq!(spk_gate, 0);
    b.resource_closed(spk_id);
    wait(&a, |s| s.speakers.phase == Phase::Paused);
    wait(&b, |s| s.speakers.phase == Phase::Paused);
    assert_eq!(b.snapshot().mic.phase, Phase::Muted);
    assert_eq!(a.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(a.audio.gate_dir(Mode::Speakers), 0);

    // Restart only Mic from the phone while Speakers is paused: explicit add
    // flow must allocate a new ID and leave Speakers paused with its old ID.
    phone_start(&b, Mode::Mic, 1);
    wait(&b, |s| s.mic.phase == Phase::Waiting);
    wait(&a, |s| s.mic.phase == Phase::Waiting);
    let mic_id2 = b.audio.gate_dir(Mode::Mic);
    assert_ne!(mic_id2, 0);
    assert_ne!(mic_id2, mic_id);
    assert_eq!(b.snapshot().speakers.stream, 0);
    assert_eq!(b.snapshot().speakers.phase, Phase::Paused);

    // StopAll stops both and link stays ready for a new explicit action.
    a.dispatch(Action::StopAll);
    wait(&b, |s| s.mic.phase == Phase::Stopping);
    b.resource_closed(mic_id2);
    wait(&a, |s| s.mic.phase == Phase::Muted);
    wait(&b, |s| s.mic.phase == Phase::Muted);
    assert_eq!(a.audio.gate_dir(Mode::Speakers), 0);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn mic_then_add_speakers_reverse_order_and_route_loss_closes_both() {
    let (a, b) = connect_with_route();
    start_mic_single(&a, &b);
    let mic_id = b.audio.gate_dir(Mode::Mic);
    assert_ne!(mic_id, 0);
    assert!(!a.snapshot().speakers.phase.active() && a.snapshot().speakers.phase.online());
    // PC adds Speakers while Mic is live.
    a.dispatch(Action::AddDirection(Mode::Speakers));
    wait(&b, |s| {
        s.pending_intent == Some(Mode::Speakers) && s.speakers.requested
    });
    assert_eq!(b.audio.gate_dir(Mode::Speakers), 0);
    phone_start(&b, Mode::Speakers, 1);
    wait(&a, |s| s.speakers.phase == Phase::Waiting);
    wait(&b, |s| s.speakers.phase == Phase::Waiting);
    let spk_id = b.audio.gate_dir(Mode::Speakers);
    assert_ne!(spk_id, 0);
    assert_ne!(spk_id, mic_id);
    for _ in 0..20 {
        feed_pcm(&a, Mode::Speakers, 9000, -9000);
        feed_pcm(&b, Mode::Mic, 3000, 3000);
        sleep(Duration::from_millis(5));
    }
    wait(&a, |s| {
        s.mic.phase == Phase::Live && s.speakers.phase == Phase::Live
    });
    wait(&b, |s| {
        s.mic.phase == Phase::Live && s.speakers.phase == Phase::Live
    });
    assert_eq!(b.audio.gate_dir(Mode::Mic), mic_id);
    assert_eq!(b.audio.gate_dir(Mode::Speakers), spk_id);

    // Route ineligible (e.g. headphones unplugged): both local gates close
    // immediately, no automatic switch to built-in speaker.
    b.update_route(2, false, 3);
    wait(&a, |s| {
        s.mic.phase == Phase::Muted && s.speakers.phase == Phase::Paused
    });
    wait(&b, |s| {
        s.mic.phase == Phase::Muted && s.speakers.phase == Phase::Paused
    });
    assert_eq!(a.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(a.audio.gate_dir(Mode::Speakers), 0);
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(b.audio.gate_dir(Mode::Speakers), 0);
    assert_eq!(a.snapshot().mic.notice_code, "duplex.route_changed");
    assert_eq!(b.snapshot().speakers.notice_code, "duplex.route_changed");
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn add_direction_is_rejected_without_route_and_keeps_first_flow() {
    let (a, b) = connect_with_route();
    start_mic_single(&a, &b);
    let mic_id = b.audio.gate_dir(Mode::Mic);
    b.update_route(2, false, 3);
    sleep(Duration::from_millis(80));
    wait(&a, |s| s.route_generation == 2 && !s.route_eligible);
    // Single Mic stays live because route loss rule applies to duplex only.
    wait(&a, |s| s.mic.phase == Phase::Live);
    assert!(!a.snapshot().speakers.phase.active() && a.snapshot().speakers.phase.online());
    a.dispatch(Action::AddDirection(Mode::Speakers));
    sleep(Duration::from_millis(100));
    assert_eq!(a.snapshot().pending_add, None);
    assert_eq!(a.snapshot().mic.phase, Phase::Live);
    assert_eq!(a.snapshot().speakers.notice_code, "duplex.not_eligible");
    assert_eq!(b.audio.gate_dir(Mode::Mic), mic_id);
    assert_eq!(b.audio.gate_dir(Mode::Speakers), 0);
    a.dispatch(Action::StopDirection(Mode::Mic));
    wait(&b, |s| s.mic.phase == Phase::Stopping);
    b.resource_closed(mic_id);
    wait(&a, |s| s.mic.phase == Phase::Muted);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn repeated_intent_and_stale_stop_do_not_duplicate_or_cross_streams() {
    let (a, b) = connect_with_route();
    start_speakers_single(&a, &b);
    let spk_id = a.snapshot().speakers.stream;
    a.dispatch(Action::AddDirection(Mode::Mic));
    wait(&b, |s| s.pending_intent == Some(Mode::Mic));
    // Repeated AddDirection does not create a second attempt or open Mic.
    a.dispatch(Action::AddDirection(Mode::Mic));
    sleep(Duration::from_millis(80));
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(b.snapshot().pending_intent, Some(Mode::Mic));
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    phone_start(&b, Mode::Mic, 1);
    wait(&a, |s| s.mic.phase == Phase::Waiting);
    wait(&b, |s| s.mic.phase == Phase::Waiting);
    let mic_id = b.audio.gate_dir(Mode::Mic);
    for _ in 0..20 {
        feed_pcm(&b, Mode::Mic, 7000, 7000);
        sleep(Duration::from_millis(5));
    }
    wait(&a, |s| s.mic.phase == Phase::Live);
    // Mute Mic, release, start a new Mic stream with consent, then a late
    // ResourceClosed for the old generation must not touch the new stream.
    a.dispatch(Action::StopDirection(Mode::Mic));
    wait(&b, |s| s.mic.phase == Phase::Stopping);
    b.resource_closed(mic_id);
    wait(&a, |s| s.mic.phase == Phase::Muted);
    phone_start(&b, Mode::Mic, 1);
    wait(&a, |s| s.mic.phase == Phase::Waiting);
    wait(&b, |s| s.mic.phase == Phase::Waiting);
    let mic2 = b.audio.gate_dir(Mode::Mic);
    assert_ne!(mic2, mic_id);
    b.resource_closed(mic_id); // late callback for old stream
    sleep(Duration::from_millis(80));
    assert_eq!(b.snapshot().mic.phase, Phase::Waiting);
    assert_eq!(b.audio.gate_dir(Mode::Mic), mic2);
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    assert_eq!(a.snapshot().speakers.phase, Phase::Live);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn route_generation_change_cancels_pending_add_and_isolated_test_needs_stop_all() {
    let (a, b) = connect_with_route();
    start_speakers_single(&a, &b);
    let spk_id = a.snapshot().speakers.stream;
    // Isolated test cannot run as a third stream while Speakers is live.
    a.dispatch(Action::Test);
    sleep(Duration::from_millis(80));
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    assert_eq!(a.snapshot().speakers.phase, Phase::Live);
    assert_eq!(a.snapshot().mic.phase, Phase::Muted);
    assert_eq!(a.snapshot().notice_code, "test.stop_all_first");

    // PC requests add; before phone replies the route generation changes.
    a.dispatch(Action::AddDirection(Mode::Mic));
    wait(&b, |s| s.pending_intent == Some(Mode::Mic));
    b.update_route(2, true, 0);
    wait(&a, |s| s.route_generation == 2);
    // Old pending INTENT used route_generation=1. Phone's start reply must be
    // rejected by PC because the generation no longer matches; first stays.
    let s = b.snapshot();
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed);
    let _ = b.start_authorized(attempt, s.session, s.consent_epoch, Mode::Mic, 1);
    sleep(Duration::from_millis(300));
    assert_eq!(a.snapshot().pending_add, None);
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);
    assert_eq!(a.snapshot().speakers.stream, spk_id);
    assert_eq!(a.snapshot().speakers.phase, Phase::Live);
    assert_eq!(b.snapshot().speakers.phase, Phase::Live);
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

#[test]
fn stop_confirmation_timeout_and_negative_close_the_link() {
    let (a, b) = connect_with_route();
    start_speakers_single(&a, &b);
    a.dispatch(Action::AddDirection(Mode::Mic));
    wait(&b, |s| s.pending_intent == Some(Mode::Mic));
    phone_start(&b, Mode::Mic, 1);
    wait(&a, |s| s.mic.phase == Phase::Waiting);
    wait(&b, |s| s.mic.phase == Phase::Waiting);
    let mic_id = b.audio.gate_dir(Mode::Mic);
    // Negative closure report -> silence and link terminates.
    a.dispatch(Action::StopDirection(Mode::Mic));
    wait(&b, |s| s.mic.phase == Phase::Stopping);
    b.resource_closed(0);
    wait(&a, |s| !s.mic.phase.active() && s.phase != Phase::Live);
    sleep(Duration::from_millis(200));
    assert_eq!(b.audio.gate_dir(Mode::Mic), 0);
    assert_ne!(mic_id, 0);
    // Timeout path on a fresh connection.
    let (a2, b2) = connect_with_route();
    start_speakers_single(&a2, &b2);
    a2.dispatch(Action::AddDirection(Mode::Mic));
    wait(&b2, |s| s.pending_intent == Some(Mode::Mic));
    phone_start(&b2, Mode::Mic, 1);
    wait(&a2, |s| s.mic.phase == Phase::Waiting);
    wait(&b2, |s| s.mic.phase == Phase::Waiting);
    a2.dispatch(Action::StopDirection(Mode::Mic));
    wait(&b2, |s| s.mic.phase == Phase::Stopping);
    // Do not report ResourceClosed: after 1s the link must close and stay silent.
    let t = Instant::now();
    while b2.snapshot().phase != Phase::Stopping && t.elapsed() < Duration::from_millis(2500) {
        sleep(Duration::from_millis(20));
    }
    sleep(Duration::from_millis(1300));
    assert_eq!(b2.audio.gate_dir(Mode::Mic), 0);
    assert!(!b2.snapshot().any_active());
    a.dispatch(Action::Disconnect);
    b.dispatch(Action::Disconnect);
    wait(&a, |s| s.phase == Phase::Idle);
    wait(&b, |s| s.phase == Phase::Idle);
}

//! Device-side fixture. No JNI, microphone, speaker or filesystem access.
use anyhow::{Result, ensure};
use bm_session::*;
use std::{
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};
struct Synthetic;
impl Platform for Synthetic {}
fn wait(e: &Engine, check: impl Fn(&Snapshot) -> bool) -> Result<()> {
    let t = Instant::now();
    while !check(&e.snapshot()) {
        let s = e.snapshot();
        ensure!(
            t.elapsed() < Duration::from_secs(10) && s.phase != Phase::Failed,
            "{:?} {}",
            s.phase,
            s.notice_code
        );
        sleep(Duration::from_millis(5));
    }
    Ok(())
}
fn phone_start(e: &Engine, attempt: u64, purpose: i64) -> Result<()> {
    let s = e.snapshot();
    e.start_authorized(attempt, s.session, s.consent_epoch, s.mode, purpose)
}
fn main() -> Result<()> {
    let e = Engine::new(Arc::new(Synthetic));
    let mut code = String::new();
    std::io::stdin().read_line(&mut code)?;
    e.begin(Target::PhoneUsbAdb, code.trim().to_owned())?;
    wait(&e, |s| s.phase == Phase::Ready)?;
    ensure!(
        e.trust().is_some_and(|k| k.len() > 16),
        "Unexpected trust bundle length"
    );
    phone_start(&e, 1, 1)?;
    wait(&e, |s| s.phase == Phase::Waiting)?;
    let mut mono = [5000; 240];
    for x in mono.as_chunks_mut::<48>().0 {
        x[24..].fill(-5000)
    }
    let now = Instant::now();
    for n in 1..1600 {
        let id = e.audio.gate();
        if id == 0 {
            break;
        }
        e.audio.capture(id, &mono, 1);
        sleep((Duration::from_millis(5 * n)).saturating_sub(now.elapsed()));
    }
    wait(&e, |s| s.mode == Mode::Speakers && s.requested)?;
    phone_start(&e, 2, 1)?;
    wait(&e, |s| s.phase == Phase::Waiting || s.phase == Phase::Live)?;
    let mut count = 0;
    let mut pairs = [0; 480];
    for _ in 0..400 {
        e.audio.play(e.audio.gate(), &mut pairs, 2);
        count += pairs
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|lr| lr[0] > 3000 && lr[1] < -3000)
            .count();
        sleep(Duration::from_millis(5));
        if count >= 4800 {
            break;
        }
    }
    ensure!(count >= 4800, "Wrong L/R or no signal");
    println!("PASS · USB to Android · {count} stereo pairs");
    e.dispatch(Action::Stop);
    wait(&e, |s| s.phase == Phase::Paused)?;
    e.dispatch(Action::Disconnect);
    Ok(())
}

//! Host for scripts/check-usb.sh. The peer generates and consumes artificial samples.
use anyhow::{Context, Result, ensure};
use bm_linux::Linux;
use bm_session::*;
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::Arc,
    thread::{self, sleep},
    time::{Duration, Instant},
};
fn wait(e: &Engine, check: impl Fn(&Snapshot) -> bool) -> Result<()> {
    let t = Instant::now();
    while !check(&e.snapshot()) {
        let s = e.snapshot();
        ensure!(
            t.elapsed() < Duration::from_secs(8) && s.phase != Phase::Failed,
            "{:?} {}",
            s.phase,
            s.notice_code
        );
        sleep(Duration::from_millis(5));
    }
    Ok(())
}
fn main() -> Result<()> {
    let serial = std::env::var("BRISKMIC_TEST_SERIAL")?;
    let platform = Arc::new(Linux::default());
    platform.usb.lock().unwrap().1 = serial.clone();
    let e = Engine::new(platform);
    e.begin(Target::ServeUsbAdb, String::new())?;
    let result = run(&serial, &e);
    e.dispatch(Action::Disconnect);
    let t = Instant::now();
    while e.active() && t.elapsed() < Duration::from_secs(6) {
        sleep(Duration::from_millis(20))
    }
    ensure!(!e.active(), "Reverse cleanup timed out");
    result
}
fn run(serial: &str, e: &Engine) -> Result<()> {
    wait(e, |s| s.phase == Phase::Listening)?;
    let path = std::env::args()
        .nth(1)
        .context("Run scripts/check-usb.sh")?;
    ensure!(
        path.starts_with("/data/local/tmp/briskmic-")
            && path
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"/-.".contains(&c))
    );
    let mut peer = Command::new("adb")
        .args(["-s", serial, "shell", "-T", &path])
        .stdin(Stdio::piped())
        .spawn()?;
    writeln!(peer.stdin.take().unwrap(), "{}", e.snapshot().code)?;
    wait(e, |s| s.phase == Phase::Confirm)?;
    e.dispatch(Action::Allow);
    wait(e, |s| s.phase == Phase::Live)?;
    let safe = "{ node.dont-fallback = true node.dont-reconnect = true }";
    let mut reader = Command::new("pw-record")
        .args([
            "--target",
            "briskmic.microphone",
            "-P",
            safe,
            "--raw",
            "--rate",
            "48000",
            "--channels",
            "1",
            "--format",
            "s16",
            "-",
        ])
        .stdout(Stdio::piped())
        .spawn()?;
    let output = reader.stdout.take().unwrap();
    let job = thread::spawn(move || {
        let mut data = Vec::new();
        output.take(480000).read_to_end(&mut data).unwrap();
        data
    });
    sleep(Duration::from_millis(3600));
    let s = e.snapshot();
    e.dispatch(Action::Stop);
    ensure!(s.rtt.is_some_and(|x| x <= 2000.), "Incorrect RTT units");
    sleep(Duration::from_millis(250));
    let _ = reader.kill();
    reader.wait()?;
    let recorded = job.join().unwrap();
    let samples = recorded
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    let count = samples.iter().filter(|v| v.unsigned_abs() > 4000).count();
    ensure!(count > 4800, "No microphone signal");
    ensure!(
        samples.iter().rev().take(2400).all(|x| *x == 0),
        "Not silent after mute"
    );
    println!(
        "PASS · Android to USB · {count} non-zero samples · mute · delay {:?} ms, RTT {:?} ms, missing {} of {}",
        s.delay, s.rtt, s.missing, s.expected
    );
    wait(e, |s| s.phase == Phase::Muted)?;
    e.dispatch(Action::Change(Mode::Speakers));
    wait(e, |s| s.mode == Mode::Speakers)?;
    e.dispatch(Action::Start);
    wait(e, |s| s.phase == Phase::Waiting)?;
    let mut writer = Command::new("pw-play")
        .args([
            "--target",
            "briskmic.speakers",
            "-P",
            safe,
            "--raw",
            "--rate",
            "48000",
            "--channels",
            "2",
            "--format",
            "s16",
            "-",
        ])
        .stdin(Stdio::piped())
        .spawn()?;
    let mut stdin = writer.stdin.take().unwrap();
    let job = thread::spawn(move || {
        let _ = stdin.write_all(&[0x88, 0x13, 0x78, 0xec].repeat(24000));
    });
    let status = peer.wait()?;
    let _ = writer.kill();
    writer.wait()?;
    job.join().unwrap();
    ensure!(status.success(), "Device fixture failed");
    Ok(())
}

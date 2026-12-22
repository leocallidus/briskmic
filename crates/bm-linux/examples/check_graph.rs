//! Synthetic, explicitly targeted PipeWire smoke test. Never opens a physical input.
use anyhow::{Result, ensure};
use bm_audio::Audio;
use bm_linux::pipewire::Device;
use bm_wire::Frame;
use std::{
    io::Write,
    process::{Command, Stdio},
    sync::Arc,
    thread::sleep,
    time::Duration,
};
fn main() -> Result<()> {
    let q = Arc::new(Audio::default());
    let safe = "{ node.dont-fallback = true node.dont-reconnect = true }";
    let source = Device::open(q.clone(), bm_session::Mode::Mic)?;
    q.start(1, false, false);
    sleep(Duration::from_millis(300));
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
    let job = std::thread::spawn(move || {
        use std::io::Read;
        let mut data = Vec::new();
        output.take(96000).read_to_end(&mut data).unwrap();
        data
    });
    for n in 0..120 {
        let mut f = Frame::empty(1, n, false, 0);
        for (i, x) in f.samples.iter_mut().enumerate() {
            *x = if i % 48 < 24 { 5000 } else { -5000 };
        }
        q.enqueue(&f, 240);
        sleep(Duration::from_millis(5))
    }
    q.shut();
    sleep(Duration::from_millis(180));
    let _ = reader.kill();
    reader.wait()?;
    let recorded = job.join().unwrap();
    let samples = recorded
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| i16::from_le_bytes([p[0], p[1]]))
        .collect::<Vec<_>>();
    ensure!(
        samples.iter().filter(|v| v.unsigned_abs() > 4000).count() > 4800,
        "Нет синтетического сигнала"
    );
    ensure!(
        samples.iter().rev().take(2400).all(|x| *x == 0),
        "После mute ожидалась тишина"
    );
    println!("PASS · source · {} samples · mute", samples.len());
    drop(source);
    let _sink = Device::open(q.clone(), bm_session::Mode::Speakers)?;
    q.start(2, true, true);
    sleep(Duration::from_millis(300));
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
    let job = std::thread::spawn(move || {
        for _ in 0..32 {
            let _ = stdin.write_all(&[0x88, 0x13, 0x78, 0xec].repeat(480));
        }
    });
    let mut good = 0;
    for _ in 0..180 {
        while let Some(f) = q.take_frame(2, 0, 0) {
            good += f
                .samples
                .as_chunks::<2>()
                .0
                .iter()
                .filter(|lr| lr[0] > 4000 && lr[1] < -4000)
                .count();
        }
        sleep(Duration::from_millis(5));
    }
    let _ = writer.kill();
    writer.wait()?;
    job.join().unwrap();
    ensure!(good > 2400, "Неверный порядок каналов");
    println!("PASS · sink · {good} stereo pairs");
    Ok(())
}

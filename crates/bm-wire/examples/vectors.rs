//! Regenerates protocol/bm1 reference control vectors. Deterministic output.
use bm_wire::{EXT_P1, EXT_P2_MASK, EXT_VERSION, Message, ModeCode, WireSessionStats, kind};
use std::{fs, path::PathBuf};

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}
fn main() -> anyhow::Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/bm1");
    fs::create_dir_all(&root)?;
    let mut hello_p0 = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1]);
    hello_p0.id = 1;
    hello_p0.session = [0; 16];
    let mut hello_p1 = hello_p0.clone();
    hello_p1.body.push(bm_wire::Field::Number(EXT_P1));
    let mut hello_p2 = hello_p0.clone();
    hello_p2.body.push(bm_wire::Field::Number(EXT_P2_MASK));
    let mut caps = Message::caps(EXT_VERSION, 1, 2);
    caps.id = 1;
    let mut caps_p2 = Message::caps(EXT_VERSION, EXT_P2_MASK, 2);
    caps_p2.id = 1;
    let mut intent = Message::intent(1, ModeCode::Mic, 1, 2, 1);
    intent.id = 1;
    let mut route = Message::route(1, true, 0);
    route.id = 1;
    let mut state = Message::dir_state(ModeCode::Mic, 8, 1, 1, 1, 0);
    state.id = 1;
    let mut stats = Message::dir_stats(
        7,
        ModeCode::Mic,
        2,
        Some(35_000),
        None,
        Some(8_000),
        6000,
        6,
        12_000,
        15_000,
        900,
        0,
        1,
        30_000,
        Some(-1200),
        None,
        true,
        false,
        Some(52_000),
    );
    stats.id = 1;
    stats.session = [0x11; 16];
    let session = [0x11u8; 16];
    hello_p0.session = session;
    hello_p1.session = session;
    hello_p2.session = session;
    let sstats = WireSessionStats {
        schema: 1,
        direction: ModeCode::Mic,
        final_stream: true,
        active_us: 30_000_000,
        expected: 6000,
        missing: 6,
        underruns: Some(1),
        overruns: Some(0),
        fill_us: Some(12_000),
        target_us: Some(15_000),
        jitter_n: 10,
        jitter_p95_us: Some(750),
        target_changes: 1,
        preset_mask: 1,
        flags: 0,
        stream_count: 1,
        app_n: 5994,
        app_sum_us: 203_796_000,
        app_p50_us: Some(34_000),
        app_p95_us: Some(52_000),
        app_max_us: Some(60_000),
        system_n: 0,
        system_sum_us: 0,
        system_p50_us: None,
        system_p95_us: None,
        system_max_us: None,
        rtt_n: 10,
        rtt_sum_us: 80_000,
        method: 1,
    };
    let mut session_stats = sstats.encode_body(7)?;
    session_stats.id = 1;
    session_stats.session = session;
    session_stats.revision = 3;
    for (name, msg) in [
        ("hello-p0.hex", hello_p0),
        ("hello-p1.hex", hello_p1),
        ("caps.hex", caps),
        ("intent-add-mic.hex", intent),
        ("route-eligible.hex", route),
        ("dir-state-live.hex", state),
        ("dir-stats-example.hex", stats),
        ("hello-p2.hex", hello_p2),
        ("caps-p2.hex", caps_p2),
        ("session-stats-example.hex", session_stats),
    ] {
        let bytes = msg.encode()?;
        fs::write(root.join(name), format!("{}\n", hex(&bytes)))?;
    }
    println!("vectors written to {}", root.display());
    Ok(())
}

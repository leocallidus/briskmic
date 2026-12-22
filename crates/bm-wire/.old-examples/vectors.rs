//! Regenerates protocol/bm1 reference control vectors. Deterministic output.
use bm_wire::{EXT_P1, EXT_VERSION, Message, ModeCode, kind};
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
    let mut caps = Message::caps(EXT_VERSION, 1, 2);
    caps.id = 1;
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
    for (name, msg) in [
        ("hello-p0.hex", hello_p0),
        ("hello-p1.hex", hello_p1),
        ("caps.hex", caps),
        ("intent-add-mic.hex", intent),
        ("route-eligible.hex", route),
        ("dir-state-live.hex", state),
        ("dir-stats-example.hex", stats),
    ] {
        let bytes = msg.encode()?;
        fs::write(root.join(name), format!("{}\n", hex(&bytes)))?;
    }
    println!("vectors written to {}", root.display());
    Ok(())
}

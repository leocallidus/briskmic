//! Addressable Linux Secret Service slots via `secret-tool`. Secrets are
//! passed on stdin, never in process arguments, and text payloads are bounded
//! before decoding.
use bm_desktop_common::migration::{SecretSlots, SlotError};
use bm_profiles::{MAX_SLOT_CONTAINER, MAX_SLOT_HEX, decode_slot_hex, encode_slot_hex};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use zeroize::Zeroizing;

fn valid_slot(slot: &str) -> bool {
    (1..=64).contains(&slot.len())
        && slot
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn lookup(slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError> {
    if !valid_slot(slot) {
        return Err(SlotError::Corrupt);
    }
    let out = Command::new("secret-tool")
        .args(["lookup", "application", "briskmic", "slot", slot])
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| SlotError::Unavailable)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
        if err.contains("not found") || err.contains("no such") || err.contains("не найден")
        {
            return Ok(None);
        }
        return Err(SlotError::Unavailable);
    }
    if out.stdout.len() > MAX_SLOT_HEX + 2 {
        return Err(SlotError::TooLarge);
    }
    let text = std::str::from_utf8(&out.stdout).map_err(|_| SlotError::Corrupt)?;
    decode_slot_hex(text)
        .map(Some)
        .map_err(|_| SlotError::Corrupt)
}

fn store(slot: &str, data: &[u8]) -> Result<(), SlotError> {
    if !valid_slot(slot) {
        return Err(SlotError::Corrupt);
    }
    if data.len() > MAX_SLOT_CONTAINER {
        return Err(SlotError::TooLarge);
    }
    let hex = encode_slot_hex(data).map_err(|_| SlotError::TooLarge)?;
    let mut child = Command::new("secret-tool")
        .args([
            "store",
            "--label=briskmic",
            "application",
            "briskmic",
            "slot",
            slot,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| SlotError::Unavailable)?;
    let mut input = child.stdin.take().ok_or(SlotError::Unavailable)?;
    input
        .write_all(hex.as_bytes())
        .map_err(|_| SlotError::Unavailable)?;
    drop(input);
    if !child.wait().map_err(|_| SlotError::Unavailable)?.success() {
        return Err(SlotError::Unavailable);
    }
    Ok(())
}

fn clear(slot: &str) -> Result<(), SlotError> {
    if !valid_slot(slot) {
        return Err(SlotError::Corrupt);
    }
    let out = Command::new("secret-tool")
        .args(["clear", "application", "briskmic", "slot", slot])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| SlotError::Unavailable)?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
    if err.contains("not found") || err.contains("no such") {
        return Ok(());
    }
    Err(SlotError::Unavailable)
}

pub struct LinuxSlots;
impl SecretSlots for LinuxSlots {
    fn load_slot(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError> {
        lookup(slot)
    }
    fn save_slot(&self, slot: &str, data: &[u8]) -> Result<(), SlotError> {
        store(slot, data)
    }
    fn delete_slot(&self, slot: &str) -> Result<(), SlotError> {
        clear(slot)
    }
    fn load_legacy(&self) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError> {
        lookup("pair-v1")
    }
    fn delete_legacy(&self) -> Result<(), SlotError> {
        clear("pair-v1")
    }
}

/// Legacy helpers kept for P0/P1 examples and migration compatibility.
pub fn load_key() -> Option<Zeroizing<Vec<u8>>> {
    lookup("pair-v1").ok().flatten()
}
pub fn save_key(key: Option<&[u8]>) -> anyhow::Result<()> {
    match key {
        Some(k) => store("pair-v1", k).map_err(|_| anyhow::anyhow!("storage.unavailable")),
        None => clear("pair-v1").map_err(|_| anyhow::anyhow!("storage.unavailable")),
    }
}

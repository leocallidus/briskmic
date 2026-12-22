#![cfg(target_os = "linux")]
pub mod pipewire;
pub mod slots;
pub mod usbpath;
use anyhow::{Context, Result, ensure};
use bm_audio::Audio;
use bm_desktop_common::adb::{AdbPathVerifier, AdbRunner, Phone, ProcessRunner, ReverseOwner};
use bm_session::{Mode, Platform, RouteError};
use std::{
    io::Write,
    net::SocketAddr,
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;

pub use bm_desktop_common::adb::parse_device_lines as parse_devices;
pub use bm_desktop_common::net::interfaces;

pub fn devices(adb: &str) -> Result<Vec<Phone>> {
    bm_desktop_common::adb::devices(adb, &AdbPathVerifier)
}

pub struct Linux {
    pub usb: Mutex<(String, String)>,
    player: Mutex<Option<Child>>,
}
impl Default for Linux {
    fn default() -> Self {
        Self {
            usb: Mutex::new(("adb".into(), String::new())),
            player: Mutex::default(),
        }
    }
}
impl Platform for Linux {
    fn device_name(&self) -> String {
        bm_desktop_common::net::hostname()
    }
    fn has_consumer(&self, direction: Mode, q: &Audio) -> bool {
        q.consumer_dir(direction)
    }
    fn has_producer(&self, direction: Mode, q: &Audio) -> bool {
        q.producer_dir(direction)
    }
    fn publish(&self, addr: SocketAddr) -> Result<Box<dyn Send>> {
        bm_desktop_common::net::publish(addr)
    }
    fn announce_usb(&self, addr: SocketAddr) -> Result<Box<dyn Send>> {
        bm_desktop_common::net::announce_usb(addr)
    }
    fn verify_usb_network(
        &self,
        local: SocketAddr,
        peer: Option<SocketAddr>,
    ) -> std::result::Result<(), String> {
        usbpath::verify_usb_path(local, peer).map_err(|e| e.key().to_string())
    }
    fn reverse(&self, ports: [u16; 2]) -> Result<Box<dyn Send>> {
        let (adb, serial) = self.usb.lock().unwrap().clone();
        let runner: Arc<dyn AdbRunner> = Arc::new(ProcessRunner);
        let owner = ReverseOwner::create(adb, serial, ports, runner, Arc::new(AdbPathVerifier))?;
        Ok(Box::new(owner))
    }
    fn route(
        &self,
        direction: Mode,
        audio: Arc<Audio>,
    ) -> std::result::Result<Box<dyn Send>, RouteError> {
        pipewire::Device::open(audio, direction)
            .map(|d| Box::new(d) as Box<dyn Send>)
            .map_err(|_| RouteError::ServiceStopped)
    }
    fn listen_probe(&self, pcm: Zeroizing<Vec<u8>>) -> std::result::Result<(), RouteError> {
        self.cancel_probe();
        let out = Command::new("pactl")
            .arg("get-default-sink")
            .output()
            .map_err(|_| RouteError::ServiceStopped)?;
        let device =
            std::str::from_utf8(&out.stdout).map_err(|_| RouteError::Other("utf8".into()))?;
        let device = device.trim();
        if !out.status.success() {
            return Err(RouteError::ServiceStopped);
        }
        if !(device.starts_with("alsa_output.") || device.starts_with("bluez_output.")) {
            return Err(RouteError::Missing);
        }
        if device.contains("briskmic") {
            return Err(RouteError::Missing);
        }
        let mut child = Command::new("pw-play")
            .args([
                "--target",
                device,
                "-P",
                "{ node.dont-fallback = true node.dont-reconnect = true }",
                "--raw",
                "--format",
                "s16",
                "--rate",
                "48000",
                "--channels",
                "1",
                "-",
            ])
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| RouteError::Other("pw-play".into()))?;
        let mut sink = child.stdin.take().unwrap();
        std::thread::spawn(move || {
            let _ = sink.write_all(&pcm);
        });
        *self.player.lock().unwrap() = Some(child);
        Ok(())
    }
    fn cancel_probe(&self) {
        if let Some(mut c) = self.player.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
impl Drop for Linux {
    fn drop(&mut self) {
        self.cancel_probe()
    }
}
pub fn load_key() -> Option<Zeroizing<Vec<u8>>> {
    let out = Command::new("secret-tool")
        .args(["lookup", "application", "briskmic", "slot", "pair-v1"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let bytes = Zeroizing::new(out.stdout);
    let hex = std::str::from_utf8(&bytes).ok()?.trim();
    if hex.len() < 32 || hex.len() > 4096 || hex.len() % 2 != 0 || !hex.is_ascii() {
        return None;
    }
    Some(Zeroizing::new(
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
            .collect::<Result<Vec<_>, _>>()
            .ok()?,
    ))
}
pub fn save_key(key: Option<&[u8]>) -> Result<()> {
    let mut cmd = Command::new("secret-tool");
    if key.is_some() {
        cmd.args(["store", "--label=briskmic"]);
    } else {
        cmd.arg("clear");
    }
    let mut child = cmd
        .args(["application", "briskmic", "slot", "pair-v1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("storage.unavailable")?;
    if let Some(key) = key {
        let mut input = child.stdin.take().unwrap();
        for b in key {
            write!(input, "{b:02x}")?
        }
    }
    ensure!(child.wait()?.success(), "storage.unavailable");
    Ok(())
}

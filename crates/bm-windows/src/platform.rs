//! Windows platform adapter: shared ADB/DNS-SD + DPAPI-backed trust is wired
//! by the desktop; system audio endpoints are verified by their exact role
//! names and component contract version. No physical loopback is captured.
use crate::audio_contract::{
    CONTRACT_VERSION, EndpointDirection, MIC_ENDPOINT_NAME, SPEAKERS_ENDPOINT_NAME,
};
use anyhow::Result;
use bm_audio::Audio;
use bm_desktop_common::adb::{AdbRunner, Phone, ProcessRunner, ReverseOwner, UsbVerifier};
use bm_session::{Mode, Platform, RouteError};
use std::{
    net::SocketAddr,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::{
    Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
    Media::Audio::{
        CALLBACK_NULL, DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator,
        WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, eAll, eConsole, eRender, waveOutClose,
        waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
    },
    System::Com::StructuredStorage::PropVariantToStringAlloc,
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
        CoUninitialize, STGM_READ,
    },
};
use zeroize::Zeroizing;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// First user UI locale for language resolution ("ru-RU", "en-US", ...).
pub fn system_locale() -> String {
    unsafe {
        let mut buf = [0u16; 85];
        let len = windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) as usize;
        if len > 1 {
            String::from_utf16_lossy(&buf[..len - 1])
        } else {
            "ru-RU".into()
        }
    }
}

pub fn endpoint_names() -> Vec<String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let initialized = hr.is_ok();
        let result = (|| -> windows::core::Result<Vec<String>> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let collection = enumerator.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE)?;
            let count = collection.GetCount()?;
            let mut names = Vec::new();
            for i in 0..count {
                let device = collection.Item(i)?;
                let store = device.OpenPropertyStore(STGM_READ)?;
                let value = store.GetValue(&PKEY_Device_FriendlyName)?;
                let psz = PropVariantToStringAlloc(&value)?;
                if let Ok(s) = psz.to_string() {
                    names.push(s);
                }
                CoTaskMemFree(Some(psz.0 as _));
            }
            Ok(names)
        })()
        .unwrap_or_default();
        if initialized {
            CoUninitialize();
        }
        result
    }
}

pub fn default_render_name() -> Option<String> {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let initialized = hr.is_ok();
        let result = (|| -> windows::core::Result<String> {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let store = device.OpenPropertyStore(STGM_READ)?;
            let value = store.GetValue(&PKEY_Device_FriendlyName)?;
            let psz = PropVariantToStringAlloc(&value)?;
            let s = psz.to_string().unwrap_or_default();
            CoTaskMemFree(Some(psz.0 as _));
            Ok(s)
        })()
        .unwrap_or_default();
        if initialized {
            CoUninitialize();
        }
        (!result.is_empty()).then_some(result)
    }
}

pub fn endpoint_present(name: &str) -> bool {
    endpoint_names()
        .iter()
        .any(|n| n.trim().eq_ignore_ascii_case(name))
}

/// The default physical output must not be our own or a known virtual device.
pub fn verified_physical_output(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const BLOCKED: [&str; 10] = [
        "briskmic",
        "virtual",
        "audio relay",
        "audiorelay",
        "wo mic",
        "steam streaming",
        "cable",
        "vb-audio",
        "voicemeeter",
        "wo mic device",
    ];
    !name.trim().is_empty() && !BLOCKED.iter().any(|b| lower.contains(b))
}

#[derive(Clone, Debug)]
pub struct WindowsDiagnostics {
    pub endpoints: Vec<String>,
    pub mic_present: bool,
    pub speakers_present: bool,
    pub default_render_physical: bool,
}
pub fn diagnose() -> WindowsDiagnostics {
    let endpoints = endpoint_names();
    let mic_present = endpoints
        .iter()
        .any(|n| n.trim().eq_ignore_ascii_case(MIC_ENDPOINT_NAME));
    let speakers_present = endpoints
        .iter()
        .any(|n| n.trim().eq_ignore_ascii_case(SPEAKERS_ENDPOINT_NAME));
    let default_render_physical = default_render_name()
        .map(|n| verified_physical_output(&n))
        .unwrap_or(false);
    WindowsDiagnostics {
        endpoints,
        mic_present,
        speakers_present,
        default_render_physical,
    }
}

/// Physical USB verification on Windows. `adb get-devpath` returns "unknown"
/// with standard Windows Platform Tools, so the device serial is matched
/// against the PnP USB instance list via PowerShell with the serial passed in
/// an environment variable (never interpolated into the script).
pub struct WindowsUsbVerifier;
impl UsbVerifier for WindowsUsbVerifier {
    fn is_physical_usb(&self, adb: &str, serial: &str) -> Result<bool> {
        if serial.is_empty() {
            return Ok(false);
        }
        if let Ok(path) = bm_desktop_common::adb::run_adb(adb, &["-s", serial, "get-devpath"])
            && path.starts_with("usb:")
        {
            return Ok(true);
        }
        const SCRIPT: &str = "Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.InstanceId -like ('USB\\*') -and $_.InstanceId -like ('*' + $env:BRISKMIC_SERIAL + '*') } | Select-Object -First 1 -ExpandProperty InstanceId";
        let mut child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                SCRIPT,
            ])
            .env("BRISKMIC_SERIAL", serial)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            if child.try_wait()?.is_some() {
                break;
            }
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(false);
            }
            thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output()?;
        let text = String::from_utf8_lossy(&out.stdout);
        Ok(out.status.success() && text.to_ascii_uppercase().contains("USB\\"))
    }
}

pub fn devices(adb: &str) -> Result<Vec<Phone>> {
    bm_desktop_common::adb::devices(adb, &WindowsUsbVerifier)
}

struct ProbePlayback {
    cancel: Arc<AtomicBool>,
    handle: Arc<Mutex<Option<isize>>>,
    join: Option<JoinHandle<()>>,
}
impl ProbePlayback {
    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        if let Some(h) = *self.handle.lock().unwrap() {
            unsafe {
                let _ = waveOutReset(windows::Win32::Media::Audio::HWAVEOUT(
                    h as *mut std::ffi::c_void,
                ));
            }
        }
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}
impl Drop for ProbePlayback {
    fn drop(&mut self) {
        self.stop();
    }
}

pub struct Windows {
    pub usb: Mutex<(String, String)>,
    player: Mutex<Option<ProbePlayback>>,
}
impl Default for Windows {
    fn default() -> Self {
        Self {
            usb: Mutex::new(("adb".into(), String::new())),
            player: Mutex::default(),
        }
    }
}
impl Platform for Windows {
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
        crate::usbpath::verify_usb_path(local, peer).map_err(|e| e.key().to_string())
    }
    fn reverse(&self, ports: [u16; 2]) -> Result<Box<dyn Send>> {
        let (adb, serial) = self.usb.lock().unwrap().clone();
        let runner: Arc<dyn AdbRunner> = Arc::new(ProcessRunner);
        let owner = ReverseOwner::create(adb, serial, ports, runner, Arc::new(WindowsUsbVerifier))?;
        Ok(Box::new(owner))
    }
    fn route(
        &self,
        direction: Mode,
        _audio: Arc<Audio>,
    ) -> std::result::Result<Box<dyn Send>, RouteError> {
        let ep = match direction {
            Mode::Mic => EndpointDirection::Capture,
            Mode::Speakers => EndpointDirection::Render,
        };
        let present = endpoint_present(ep.endpoint_name());
        // A system component with the right name but without our verifiable
        // contract version must not be opened; the signed driver package is
        // installed and versioned separately by packaging/windows.
        match crate::audio_contract::verify_component(None, present, ep) {
            Err(RouteError::Missing) => Err(RouteError::Missing),
            Err(RouteError::ServiceStopped) if present => Err(RouteError::IncompatibleVersion {
                found: "unverified".into(),
                want: format!("briskmic-audio/{CONTRACT_VERSION}"),
            }),
            Err(e) => Err(e),
            Ok(_) => Err(RouteError::IncompatibleVersion {
                found: "unverified".into(),
                want: format!("briskmic-audio/{CONTRACT_VERSION}"),
            }),
        }
    }
    fn listen_probe(&self, pcm: Zeroizing<Vec<u8>>) -> std::result::Result<(), RouteError> {
        self.cancel_probe();
        let default = default_render_name().ok_or(RouteError::Missing)?;
        if !verified_physical_output(&default) {
            return Err(RouteError::Missing);
        }
        if pcm.is_empty() || !pcm.len().is_multiple_of(2) {
            return Err(RouteError::Other("probe.invalid".into()));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let handle = Arc::new(Mutex::new(None::<isize>));
        let cancel2 = cancel.clone();
        let handle2 = handle.clone();
        let data = pcm.to_vec();
        let join = thread::spawn(move || unsafe {
            let wf = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: 48_000,
                nAvgBytesPerSec: 96_000,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let mut raw = windows::Win32::Media::Audio::HWAVEOUT::default();
            if waveOutOpen(Some(&mut raw), WAVE_MAPPER, &wf, None, None, CALLBACK_NULL) != 0 {
                return;
            }
            *handle2.lock().unwrap() = Some(raw.0 as isize);
            let mut buffer = data;
            let mut hdr = windows::Win32::Media::Audio::WAVEHDR {
                lpData: windows::core::PSTR(buffer.as_mut_ptr()),
                dwBufferLength: buffer.len() as u32,
                dwBytesRecorded: 0,
                dwUser: 0,
                dwFlags: 0,
                dwLoops: 0,
                lpNext: std::ptr::null_mut(),
                reserved: 0,
            };
            if waveOutPrepareHeader(
                raw,
                &mut hdr,
                std::mem::size_of::<windows::Win32::Media::Audio::WAVEHDR>() as u32,
            ) == 0
            {
                if waveOutWrite(
                    raw,
                    &mut hdr,
                    std::mem::size_of::<windows::Win32::Media::Audio::WAVEHDR>() as u32,
                ) == 0
                {
                    let until = Instant::now() + Duration::from_millis(420);
                    while Instant::now() < until && !cancel2.load(Ordering::Acquire) {
                        thread::sleep(Duration::from_millis(10));
                    }
                }
                while waveOutUnprepareHeader(
                    raw,
                    &mut hdr,
                    std::mem::size_of::<windows::Win32::Media::Audio::WAVEHDR>() as u32,
                ) == 32
                {
                    thread::sleep(Duration::from_millis(5));
                }
            }
            let _ = waveOutClose(raw);
            *handle2.lock().unwrap() = None;
            drop(buffer);
        });
        *self.player.lock().unwrap() = Some(ProbePlayback {
            cancel,
            handle,
            join: Some(join),
        });
        Ok(())
    }
    fn cancel_probe(&self) {
        if let Some(mut p) = self.player.lock().unwrap().take() {
            p.stop();
        }
    }
}
impl Drop for Windows {
    fn drop(&mut self) {
        self.cancel_probe();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_output_filter_rejects_virtual_and_own_devices() {
        assert!(verified_physical_output("Realtek High Definition Audio"));
        assert!(verified_physical_output("Speakers (Realtek(R) Audio)"));
        assert!(!verified_physical_output("briskmic Speakers"));
        assert!(!verified_physical_output("Virtual Speakers for AudioRelay"));
        assert!(!verified_physical_output("Steam Streaming Speakers"));
        assert!(!verified_physical_output("WO Mic Device"));
        assert!(!verified_physical_output(""));
    }

    #[test]
    fn missing_component_is_reported_without_opening_pcm() {
        let w = Windows::default();
        // Host has no briskmic endpoints; route must fail closed.
        if !endpoint_present(MIC_ENDPOINT_NAME) {
            let err = w
                .route(Mode::Mic, Arc::new(Audio::default()))
                .err()
                .unwrap();
            assert_eq!(err, RouteError::Missing);
            assert_eq!(err.code(), "route.missing");
        }
    }

    #[test]
    fn endpoint_enumeration_and_pnp_do_not_panic() {
        let _ = endpoint_names();
        let d = diagnose();
        assert!(!d.endpoints.iter().any(|n| n.contains("secret")));
        let _ = WindowsUsbVerifier.is_physical_usb("adb", "nonexistent-serial");
    }
}

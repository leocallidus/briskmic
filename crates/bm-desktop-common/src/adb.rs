//! ADB helpers shared without duplicating logic between Linux and Windows.
//! Commands are always launched as argument arrays, never through a shell.
use anyhow::{Context, Result, bail, ensure};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant},
};

pub const PORTS: [u16; 4] = [47620, 47622, 47624, 47626];
pub const ADB_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phone {
    pub serial: String,
    pub name: String,
    pub state: String,
}

/// A physical-USB verifier provided by the OS adapter. Windows cannot use
/// `adb get-devpath` (it returns "unknown"), so it verifies the device through
/// PnP while Linux uses `usb:` path output.
pub trait UsbVerifier: Send + Sync {
    fn is_physical_usb(&self, adb: &str, serial: &str) -> Result<bool>;
}

pub struct AdbPathVerifier;
impl UsbVerifier for AdbPathVerifier {
    fn is_physical_usb(&self, adb: &str, serial: &str) -> Result<bool> {
        let path = run_adb(adb, &["-s", serial, "get-devpath"])?;
        Ok(path.starts_with("usb:"))
    }
}

/// Injecting a runner keeps tunnel/device tests deterministic without any
/// attached device or ADB server.
pub trait AdbRunner: Send + Sync {
    fn run(&self, adb: &str, args: &[&str]) -> Result<String>;
}
pub struct ProcessRunner;
impl AdbRunner for ProcessRunner {
    fn run(&self, adb: &str, args: &[&str]) -> Result<String> {
        run_adb(adb, args)
    }
}

pub fn run_adb(adb: &str, args: &[&str]) -> Result<String> {
    ensure!(!adb.trim().is_empty(), "adb path is empty");
    let mut child: Child = Command::new(adb)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("ADB not found: {adb}"))?;
    let until = Instant::now() + ADB_TIMEOUT;
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            bail!("ADB did not answer within 3 s");
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    let out = child.wait_with_output()?;
    ensure!(out.status.success(), "ADB rejected the command");
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Parse `adb devices -l` across Linux and Windows outputs. Wireless serials
/// (`host:port`), emulators and non-device states without a physical marker
/// are excluded from the USB selector.
pub fn parse_device_lines(s: &str) -> Vec<Phone> {
    s.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with("List of devices") || line.starts_with('*') {
                return None;
            }
            let mut fields = line.split_whitespace();
            let serial = fields.next()?;
            let state = fields.next()?;
            if serial.contains(':')
                || serial.starts_with("emulator-")
                || serial.starts_with("localhost")
            {
                return None;
            }
            let rest: Vec<_> = fields.collect();
            let has_marker = rest.iter().any(|v| v.starts_with("usb:"))
                || line.contains("usb:")
                || rest.iter().any(|v| v.starts_with("transport_id:"));
            if !has_marker {
                return None;
            }
            let name = rest
                .iter()
                .find_map(|x| x.strip_prefix("model:"))
                .unwrap_or("Android")
                .replace('_', " ");
            Some(Phone {
                serial: serial.into(),
                name,
                state: state.into(),
            })
        })
        .collect()
}

pub fn devices(adb: &str, verifier: &dyn UsbVerifier) -> Result<Vec<Phone>> {
    let raw = run_adb(adb, &["devices", "-l"])?;
    let candidates = parse_device_lines(&raw);
    let mut out = Vec::new();
    for phone in candidates {
        // Only `device` and `unauthorized` are actionable USB candidates; an
        // offline device is shown only if the OS confirms it is on USB.
        let physical = verifier
            .is_physical_usb(adb, &phone.serial)
            .unwrap_or(false);
        if physical {
            out.push(phone);
        }
    }
    Ok(out)
}

/// Patchable command wrapper for tunnel ownership. Created bindings are
/// recorded only after a successful `--no-rebind`; removal verifies device
/// path, reverse list and exact remote/local pair before touching anything.
pub struct ReverseOwner {
    adb: String,
    serial: String,
    devpath: String,
    runner: Arc<dyn AdbRunner>,
    owned: Vec<(String, String)>,
    verifier: Arc<dyn UsbVerifier>,
}
impl ReverseOwner {
    pub fn create(
        adb: impl Into<String>,
        serial: impl Into<String>,
        ports: [u16; 2],
        runner: Arc<dyn AdbRunner>,
        verifier: Arc<dyn UsbVerifier>,
    ) -> Result<Self> {
        let adb = adb.into();
        let serial = serial.into();
        ensure!(!serial.is_empty(), "Выберите телефон");
        let devpath = runner
            .run(&adb, &["-s", &serial, "get-devpath"])
            .unwrap_or_default();
        if !devpath.starts_with("usb:") && !verifier.is_physical_usb(&adb, &serial)? {
            bail!("Нужно подключение кабелем");
        }
        ensure!(
            runner.run(&adb, &["-s", &serial, "get-state"])? == "device",
            "Подтвердите отладку на телефоне"
        );
        let mut owner = Self {
            adb,
            serial,
            devpath,
            runner,
            owned: Vec::new(),
            verifier,
        };
        let list = owner.cmd(&["reverse", "--list"])?;
        for p in PORTS {
            if list.lines().any(|l| {
                l.split_whitespace()
                    .any(|v| v == format!("tcp:{p}") || v == format!("tcp:{}", p + 1))
            }) {
                continue;
            }
            for (i, port) in ports.iter().enumerate() {
                let remote = format!("tcp:{}", p + i as u16);
                let local = format!("tcp:{port}");
                if owner
                    .cmd(&["reverse", "--no-rebind", &remote, &local])
                    .is_err()
                {
                    break;
                }
                owner.owned.push((remote, local));
            }
            if owner.owned.len() == 2 {
                return Ok(owner);
            }
            owner.remove_owned();
        }
        bail!("Порты USB заняты. Проверьте другие приложения")
    }
    fn cmd(&self, args: &[&str]) -> Result<String> {
        let mut full = vec!["-s", self.serial.as_str()];
        full.extend_from_slice(args);
        self.runner.run(&self.adb, &full)
    }
    pub fn owned(&self) -> &[(String, String)] {
        &self.owned
    }
    fn same_device(&self) -> bool {
        let path = self.cmd(&["get-devpath"]).unwrap_or_default();
        if self.devpath.starts_with("usb:") {
            return path == self.devpath;
        }
        self.verifier
            .is_physical_usb(&self.adb, &self.serial)
            .unwrap_or(false)
    }
    pub fn remove_owned(&mut self) {
        if !self.same_device() {
            return;
        }
        while let Some((phone, host)) = self.owned.pop() {
            if let Ok(lines) = self.cmd(&["reverse", "--list"])
                && lines.lines().any(|line| {
                    line.split_whitespace()
                        .collect::<Vec<_>>()
                        .ends_with(&[phone.as_str(), host.as_str()])
                })
            {
                let _ = self.cmd(&["reverse", "--remove", &phone]);
            }
        }
    }
}
impl Drop for ReverseOwner {
    fn drop(&mut self) {
        self.remove_owned()
    }
}

/// Validate explicit/simple ADB path per platform. On Windows spaces and
/// Cyrillic are valid; on Linux an explicit path is absolute.
pub fn valid_adb_path(path: &str) -> bool {
    let p = path.trim();
    if p.is_empty() {
        return false;
    }
    if p == "adb" {
        return true;
    }
    if cfg!(windows) {
        let bytes = p.as_bytes();
        (bytes.len() >= 4 && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/'))
            || p.starts_with("\\\\")
    } else {
        p.starts_with('/')
    }
}

fn executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_adb_in(dirs: &[PathBuf]) -> Option<PathBuf> {
    let name = if cfg!(windows) { "adb.exe" } else { "adb" };
    dirs.iter()
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| executable_file(path))
}

/// Locate an installed `adb` automatically without running a shell: explicit
/// Android SDK roots, PATH, platform defaults and the usual per-user SDK
/// folders. Returns the absolute executable path, or `None` when not found.
pub fn locate_adb() -> Option<String> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |dir: PathBuf| {
        if dir.is_absolute() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(root) = std::env::var_os(var).filter(|v| !v.is_empty()) {
            push(PathBuf::from(root).join("platform-tools"));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            push(dir);
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            push(PathBuf::from(&local).join("Android/Sdk/platform-tools"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            push(PathBuf::from(&profile).join("AppData/Local/Android/Sdk/platform-tools"));
            push(PathBuf::from(&profile).join("Android/Sdk/platform-tools"));
        }
        if let Some(program_files) = std::env::var_os("ProgramFiles") {
            push(PathBuf::from(program_files).join("Android/platform-tools"));
        }
        for fixed in [
            r"C:\Android\platform-tools",
            r"C:\platform-tools",
            r"C:\Program Files\Android\platform-tools",
        ] {
            push(PathBuf::from(fixed));
        }
    }
    #[cfg(not(windows))]
    {
        for fixed in [
            "/usr/bin",
            "/usr/local/bin",
            "/opt/android-sdk/platform-tools",
            "/opt/android/platform-tools",
            "/opt/platform-tools",
        ] {
            push(PathBuf::from(fixed));
        }
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            for rel in [
                "Android/Sdk/platform-tools",
                "Android/sdk/platform-tools",
                ".local/share/android-sdk/platform-tools",
                "platform-tools",
            ] {
                push(home.join(rel));
            }
        }
    }
    find_adb_in(&dirs).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque, sync::Mutex};

    #[test]
    fn parses_windows_and_linux_outputs_and_filters_wireless() {
        let win = "List of devices attached\r\n43291FDJG000BE         device product:husky model:Pixel_8_Pro device:husky transport_id:2\r\n192.168.1.5:5555      device product:x model:Net device:x transport_id:9\r\nemulator-5554          device product:sdk model:Emu transport_id:3\r\n";
        let v = parse_device_lines(win);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Pixel 8 Pro");
        assert_eq!(v[0].state, "device");
        let linux = "List of devices attached\nabcd device usb:1-1 model:Test_Phone\n127.0.0.1:7777 device model:X\nemulator-1 device usb:1-2 model:E\n";
        let v = parse_device_lines(linux);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Test Phone");
        let unauth = "List of devices attached\nabc unauthorized usb:1-2 transport_id:4\n";
        assert_eq!(parse_device_lines(unauth)[0].state, "unauthorized");
    }

    type Script = (&'static str, Result<String>);
    struct FakeRunner {
        log: Mutex<Vec<Vec<String>>>,
        default_devpath: Mutex<String>,
        lists: Mutex<VecDeque<String>>,
        once: Mutex<Vec<Script>>,
    }
    impl AdbRunner for FakeRunner {
        fn run(&self, _adb: &str, args: &[&str]) -> Result<String> {
            self.log
                .lock()
                .unwrap()
                .push(args.iter().map(|s| s.to_string()).collect());
            let key = args.join(" ");
            if key.contains("reverse --list") {
                let mut lists = self.lists.lock().unwrap();
                return Ok(if lists.len() > 1 {
                    lists.pop_front().unwrap()
                } else {
                    lists.front().cloned().unwrap_or_default()
                });
            }
            {
                let mut once = self.once.lock().unwrap();
                if let Some(pos) = once.iter().position(|(pattern, _)| key.contains(pattern)) {
                    return once.remove(pos).1;
                }
            }
            if key.contains("get-state") {
                return Ok("device".into());
            }
            if key.contains("get-devpath") {
                return Ok(self.default_devpath.lock().unwrap().clone());
            }
            Ok(String::new())
        }
    }
    struct YesVerifier;
    impl UsbVerifier for YesVerifier {
        fn is_physical_usb(&self, _: &str, _: &str) -> Result<bool> {
            Ok(true)
        }
    }
    fn fake(devpath: &str, list: &str, once: Vec<Script>) -> Arc<FakeRunner> {
        Arc::new(FakeRunner {
            log: Mutex::new(vec![]),
            default_devpath: Mutex::new(devpath.into()),
            lists: Mutex::new(VecDeque::from([list.to_string()])),
            once: Mutex::new(once),
        })
    }
    fn ok(s: &str) -> Result<String> {
        Ok(s.into())
    }

    #[test]
    fn reverse_cleans_partial_binding_and_keeps_foreign_tunnels() {
        // Initial list has foreign tcp:47620 -> pair skipped. Pair 47622/47623
        // fails on second binding, first own binding is removed. Pair 47624/47625
        // succeeds.
        let r = fake(
            "usb:1-1",
            "tcp:47620 tcp:9999",
            vec![
                ("--no-rebind tcp:47622 tcp:2000", ok("")),
                (
                    "--no-rebind tcp:47623 tcp:2001",
                    Err(anyhow::anyhow!("busy")),
                ),
                ("--no-rebind tcp:47624 tcp:2000", ok("")),
                ("--no-rebind tcp:47625 tcp:2001", ok("")),
            ],
        );
        r.lists
            .lock()
            .unwrap()
            .push_back("tcp:47620 tcp:9999\ntcp:47622 tcp:2000".into());
        let mut owner =
            ReverseOwner::create("adb", "abc", [2000, 2001], r.clone(), Arc::new(YesVerifier))
                .unwrap();
        assert_eq!(owner.owned().len(), 2);
        assert_eq!(owner.owned()[0].0, "tcp:47624");
        let log = r.log.lock().unwrap().clone();
        let joined: Vec<String> = log.iter().map(|v| v.join(" ")).collect();
        assert!(
            joined
                .iter()
                .all(|s| !s.contains("remove-all") && !s.contains("kill-server"))
        );
        assert!(
            joined
                .iter()
                .any(|s| s == "-s abc reverse --remove tcp:47622")
        );
        assert!(
            joined
                .iter()
                .filter(|s| s.contains("--no-rebind"))
                .all(|s| !s.contains("tcp:47620") && !s.contains("tcp:47621"))
        );
        owner.owned.clear();
    }

    #[test]
    fn reverse_does_not_remove_when_device_replaced_or_tunnel_changed() {
        let r = fake(
            "usb:1-1",
            "",
            vec![
                ("--no-rebind tcp:47620 tcp:2000", ok("")),
                ("--no-rebind tcp:47621 tcp:2001", ok("")),
            ],
        );
        let mut owner =
            ReverseOwner::create("adb", "abc", [2000, 2001], r.clone(), Arc::new(YesVerifier))
                .unwrap();
        let before = r.log.lock().unwrap().len();
        // Device replaced: different devpath => only get-devpath is queried.
        *r.default_devpath.lock().unwrap() = "usb:9-9".into();
        owner.remove_owned();
        let after = r.log.lock().unwrap().clone();
        assert_eq!(after.len(), before + 1);
        assert!(after.last().unwrap().join(" ").contains("get-devpath"));

        // Same device, but the tunnel now points elsewhere => --remove is not issued.
        *r.default_devpath.lock().unwrap() = "usb:1-1".into();
        *r.lists.lock().unwrap() = VecDeque::from(["tcp:47620 tcp:7777".to_string()]);
        owner.owned = vec![("tcp:47620".into(), "tcp:2000".into())];
        let before = r.log.lock().unwrap().len();
        owner.remove_owned();
        let log = r.log.lock().unwrap().clone();
        assert!(
            !log[before..]
                .iter()
                .any(|v| v.iter().any(|s| s == "reverse") && v.iter().any(|s| s == "--remove"))
        );
    }

    #[test]
    fn adb_path_validation_platform_rules() {
        assert!(valid_adb_path("adb"));
        assert!(!valid_adb_path(""));
        if cfg!(windows) {
            assert!(valid_adb_path(r"C:\Program Files\Android SDK\adb.exe"));
            assert!(valid_adb_path(r"C:\Users\Лев\adb.exe"));
        } else {
            assert!(valid_adb_path("/usr/bin/adb"));
            assert!(!valid_adb_path("relative/adb"));
        }
    }
    #[test]
    fn locates_adb_by_absolute_executable_only() {
        let root = std::env::temp_dir().join(format!(
            "briskmic-adb-locate-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let bin = root.join("sdk").join("platform-tools");
        std::fs::create_dir_all(&bin).unwrap();
        let name = if cfg!(windows) { "adb.exe" } else { "adb" };
        let file = bin.join(name);
        std::fs::write(&file, b"test").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let found = find_adb_in(&[PathBuf::from("relative"), bin.clone()]).unwrap();
        assert_eq!(found, file);
        assert!(found.is_absolute());
        assert!(find_adb_in(&[PathBuf::from("relative-only")]).is_none());
        let _ = std::fs::remove_dir_all(&root);
    }
}

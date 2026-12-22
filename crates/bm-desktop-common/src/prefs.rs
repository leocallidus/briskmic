//! Portable global preferences schema 3. Global UI/app fields are separate
//! from per-pair audio settings, which live in the profile catalog and history.
//! Schema 1 (P0) and schema 2 (P1) migrate in memory without overwriting the
//! source until the caller commits the new file.
use crate::adb::valid_adb_path;
use anyhow::{Context, Result, ensure};
use bm_domain::Settings;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub const CURRENT_SCHEMA: u8 = 3;
pub const ACTIONS: [&str; 4] = [
    "mic.mute",
    "speakers.pause",
    "audio.stop_all",
    "window.show",
];
pub const LAYOUTS: [&str; 3] = ["standard", "compact", "diagnostics"];
pub const LANGUAGES: [&str; 3] = ["system", "ru", "en"];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Shortcuts {
    pub enabled: bool,
    pub bindings: BTreeMap<String, String>,
}

/// Audio parameters carried from schema 1/2 during migration into the first
/// local pair profile; they are never global settings in schema 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairAudio {
    pub gain: i32,
    pub volume: i32,
    pub profile: i32,
}
impl Default for PairAudio {
    fn default() -> Self {
        Self {
            gain: 0,
            volume: 80,
            profile: 1,
        }
    }
}
impl PairAudio {
    pub fn validate(&self) -> Result<()> {
        ensure!((-12..=24).contains(&self.gain), "invalid gain");
        ensure!((0..=100).contains(&self.volume), "invalid volume");
        ensure!((1..=3).contains(&self.profile), "invalid profile");
        Ok(())
    }
    pub fn settings(&self) -> Settings {
        Settings {
            gain: self.gain,
            volume: self.volume,
            profile: self.profile,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Preferences {
    pub schema: u8,
    pub adb: String,
    pub theme: u8,
    pub reduced_motion: bool,
    pub size: [f32; 2],
    pub language: String,
    pub layout: String,
    /// Minimize to the system tray on window close; enabled by default.
    #[serde(default = "default_close_to_tray")]
    pub close_to_tray: bool,
    pub shortcuts: Shortcuts,
}
fn default_close_to_tray() -> bool {
    true
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            schema: CURRENT_SCHEMA,
            adb: "adb".into(),
            theme: 0,
            reduced_motion: false,
            size: [820., 560.],
            language: "system".into(),
            layout: "standard".into(),
            close_to_tray: true,
            shortcuts: Shortcuts::default(),
        }
    }
}
impl Preferences {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == CURRENT_SCHEMA, "unsupported settings schema");
        ensure!(self.theme < 3, "invalid theme");
        ensure!(
            self.size[0].is_finite()
                && self.size[1].is_finite()
                && (480.0..=16384.).contains(&self.size[0])
                && (420.0..=16384.).contains(&self.size[1]),
            "invalid window size"
        );
        ensure!(valid_adb_path(&self.adb), "invalid adb path");
        ensure!(
            LANGUAGES.contains(&self.language.as_str()),
            "invalid language"
        );
        ensure!(LAYOUTS.contains(&self.layout.as_str()), "invalid layout");
        for (action, binding) in &self.shortcuts.bindings {
            ensure!(
                ACTIONS.contains(&action.as_str()),
                "unknown shortcut action"
            );
            ensure!(
                !binding.trim().is_empty() && binding.len() <= 96 && !binding.contains('\0'),
                "invalid shortcut binding"
            );
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct LegacyPrefs {
    schema: u8,
    adb: String,
    theme: u8,
    reduced_motion: bool,
    size: [f32; 2],
    #[serde(default = "default_gain")]
    gain: i32,
    #[serde(default = "default_volume")]
    volume: i32,
    #[serde(default = "default_profile")]
    profile: i32,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default = "default_layout")]
    layout: String,
    #[serde(default)]
    shortcuts: Shortcuts,
}
fn default_gain() -> i32 {
    0
}
fn default_volume() -> i32 {
    80
}
fn default_profile() -> i32 {
    1
}
fn default_language() -> String {
    "ru".into()
}
fn default_layout() -> String {
    "standard".into()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    /// Normal schema 3 read.
    Current(Preferences),
    /// Schema 1/2 was converted in memory; the caller has not overwritten it yet.
    Migrated {
        prefs: Preferences,
        legacy_audio: Option<PairAudio>,
        source_schema: u8,
    },
}
impl Loaded {
    pub fn prefs(&self) -> &Preferences {
        match self {
            Self::Current(p) | Self::Migrated { prefs: p, .. } => p,
        }
    }
    pub fn migrated(&self) -> bool {
        matches!(self, Self::Migrated { .. })
    }
    pub fn legacy_audio(&self) -> Option<PairAudio> {
        match self {
            Self::Migrated { legacy_audio, .. } => *legacy_audio,
            Self::Current(_) => None,
        }
    }
    pub fn source_schema(&self) -> u8 {
        match self {
            Self::Current(_) => CURRENT_SCHEMA,
            Self::Migrated { source_schema, .. } => *source_schema,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadProblem {
    Corrupt,
    FutureSchema(u64),
    Invalid(&'static str),
}
impl LoadProblem {
    pub fn code(self) -> &'static str {
        match self {
            Self::Corrupt => "settings.corrupt",
            Self::FutureSchema(_) => "settings.future_schema",
            Self::Invalid(_) => "settings.invalid",
        }
    }
}

/// Convert schema 1 JSON to schema 2. Existing profile keeps Russian because
/// P0 had no language choice. On Windows a schema 1 Unix ADB path is kept only
/// if it is still valid for the current platform; otherwise reset to "adb".
pub fn migrate_schema1(value: &serde_json::Value) -> Result<(Preferences, PairAudio), LoadProblem> {
    let obj = value.as_object().ok_or(LoadProblem::Corrupt)?;
    let schema = obj
        .get("schema")
        .and_then(|v| v.as_u64())
        .ok_or(LoadProblem::Corrupt)?;
    ensure_schema(schema)?;
    let s = |k: &str| obj.get(k).and_then(|v| v.as_str()).map(str::to_owned);
    let b = |k: &str| obj.get(k).and_then(|v| v.as_bool());
    let i = |k: &str| obj.get(k).and_then(|v| v.as_i64());
    let adb_raw = s("adb").unwrap_or_else(|| "adb".into());
    let adb = if valid_adb_path(&adb_raw) {
        adb_raw
    } else {
        "adb".into()
    };
    let size = match obj.get("size").and_then(|v| v.as_array()) {
        Some(a) if a.len() == 2 => [
            a[0].as_f64().unwrap_or(820.) as f32,
            a[1].as_f64().unwrap_or(560.) as f32,
        ],
        _ => [820., 560.],
    };
    let p = Preferences {
        schema: CURRENT_SCHEMA,
        adb,
        theme: i("theme").unwrap_or(0).clamp(0, 2) as u8,
        reduced_motion: b("reduced_motion").unwrap_or(false),
        size,
        language: "ru".into(),
        layout: "standard".into(),
        close_to_tray: true,
        shortcuts: Shortcuts::default(),
    };
    let audio = PairAudio {
        gain: i("gain").unwrap_or(0).clamp(-12, 24) as i32,
        volume: i("volume").unwrap_or(80).clamp(0, 100) as i32,
        profile: i("profile").unwrap_or(1).clamp(1, 3) as i32,
    };
    p.validate()
        .map_err(|_| LoadProblem::Invalid("validation"))?;
    audio
        .validate()
        .map_err(|_| LoadProblem::Invalid("validation"))?;
    Ok((p, audio))
}

fn migrate_schema2(bytes: &[u8]) -> Result<(Preferences, PairAudio), LoadProblem> {
    let old: LegacyPrefs = serde_json::from_slice(bytes).map_err(|_| LoadProblem::Corrupt)?;
    if old.schema != 2 {
        return Err(LoadProblem::Corrupt);
    }
    let p = Preferences {
        schema: CURRENT_SCHEMA,
        adb: old.adb,
        theme: old.theme,
        reduced_motion: old.reduced_motion,
        size: old.size,
        language: old.language,
        layout: old.layout,
        close_to_tray: true,
        shortcuts: old.shortcuts,
    };
    let audio = PairAudio {
        gain: old.gain,
        volume: old.volume,
        profile: old.profile,
    };
    p.validate()
        .map_err(|_| LoadProblem::Invalid("validation"))?;
    audio
        .validate()
        .map_err(|_| LoadProblem::Invalid("validation"))?;
    Ok((p, audio))
}

fn ensure_schema(schema: u64) -> Result<(), LoadProblem> {
    if schema > CURRENT_SCHEMA as u64 {
        return Err(LoadProblem::FutureSchema(schema));
    }
    if schema == 0 {
        return Err(LoadProblem::Corrupt);
    }
    Ok(())
}

/// Parse raw bytes without modifying the source. Never overwrites newer or
/// corrupt files: caller must decide to keep temporary preferences.
pub fn parse_preferences(bytes: &[u8]) -> Result<Loaded, LoadProblem> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| LoadProblem::Corrupt)?;
    let schema = value
        .as_object()
        .and_then(|o| o.get("schema"))
        .and_then(|v| v.as_u64())
        .ok_or(LoadProblem::Corrupt)?;
    ensure_schema(schema)?;
    if schema == 1 {
        return migrate_schema1(&value).map(|(prefs, legacy_audio)| Loaded::Migrated {
            prefs,
            legacy_audio: Some(legacy_audio),
            source_schema: 1,
        });
    }
    if schema == 2 {
        return migrate_schema2(bytes).map(|(prefs, legacy_audio)| Loaded::Migrated {
            prefs,
            legacy_audio: Some(legacy_audio),
            source_schema: 2,
        });
    }
    let prefs: Preferences =
        serde_json::from_value(value).map_err(|_| LoadProblem::Invalid("structure"))?;
    prefs
        .validate()
        .map_err(|_| LoadProblem::Invalid("validation"))?;
    Ok(Loaded::Current(prefs))
}

pub struct Store {
    dir: PathBuf,
    _lock: File,
}
impl Store {
    pub fn open_in(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        let lock = open_private(&dir.join("instance.lock"))?;
        lock.try_lock().context("briskmic уже запущен")?;
        Ok(Self { dir, _lock: lock })
    }
    pub fn open_default() -> Result<Self> {
        Self::open_in(crate::paths::data_dir())
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    /// Load preferences. Corrupt/future files are never rewritten and return a
    /// temporary default plus a problem code.
    pub fn load(&self) -> std::result::Result<Loaded, LoadProblem> {
        let path = self.dir.join("settings.json");
        if !path.try_exists().unwrap_or(false) {
            return Ok(Loaded::Current(Preferences::default()));
        }
        let bytes = fs::read(&path).map_err(|_| LoadProblem::Corrupt)?;
        parse_preferences(&bytes)
    }
    pub fn save(&self, prefs: &Preferences) -> Result<()> {
        prefs.validate()?;
        let tmp = self.dir.join(format!(
            ".settings-{}-{}.tmp",
            std::process::id(),
            now_nonce()
        ));
        let mut f = open_private_new(&tmp)?;
        let result = (|| -> Result<()> {
            f.write_all(&serde_json::to_vec_pretty(prefs)?)?;
            f.sync_all()?;
            drop(f);
            fs::rename(&tmp, self.dir.join("settings.json"))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
    pub fn settings_path(&self) -> PathBuf {
        self.dir.join("settings.json")
    }
}
fn now_nonce() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0)
}
fn open_private(path: &Path) -> Result<File> {
    let mut o = OpenOptions::new();
    o.create(true).truncate(false).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    Ok(o.open(path)?)
}
fn open_private_new(path: &Path) -> Result<File> {
    let mut o = OpenOptions::new();
    o.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    Ok(o.open(path)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "briskmic-test-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn schema1_migrates_deterministically_without_losing_fields() {
        let raw = br#"{
            "schema":1,"adb":"/opt/platform-tools/adb","theme":2,
            "reduced_motion":true,"size":[900.0,640.0],"gain":7,
            "volume":65,"profile":3
        }"#;
        let loaded = parse_preferences(raw).unwrap();
        assert!(loaded.migrated());
        let p = loaded.prefs();
        assert_eq!(p.schema, 3);
        assert_eq!(p.theme, 2);
        assert!(p.reduced_motion);
        assert_eq!(p.size, [900., 640.]);
        assert_eq!(p.language, "ru");
        assert_eq!(p.layout, "standard");
        assert!(!p.shortcuts.enabled);
        assert!(p.shortcuts.bindings.is_empty());
        if cfg!(unix) {
            assert_eq!(p.adb, "/opt/platform-tools/adb");
        } else {
            // Unix path is not a usable Windows path; falls back safely.
            assert_eq!(p.adb, "adb");
        }
        let a = loaded.legacy_audio().unwrap();
        assert_eq!((a.gain, a.volume, a.profile), (7, 65, 3));
        assert_eq!(loaded.source_schema(), 1);
        let again = parse_preferences(raw).unwrap();
        assert_eq!(again, loaded);
    }

    #[test]
    fn new_default_is_system_language_and_standard_layout() {
        let p = Preferences::default();
        assert_eq!(p.schema, 3);
        assert_eq!(p.language, "system");
        assert_eq!(p.layout, "standard");
        assert_eq!(p.adb, "adb");
        assert_eq!(p.theme, 0);
        assert!(p.close_to_tray);
        assert!(p.validate().is_ok());
        // Existing schema 3 files written before this option default to on.
        let old = br#"{"schema":3,"adb":"adb","theme":0,"reduced_motion":false,"size":[820.0,560.0],"language":"system","layout":"standard","shortcuts":{"enabled":false,"bindings":{}}}"#;
        let loaded = parse_preferences(old).unwrap();
        assert!(!loaded.migrated());
        assert!(loaded.prefs().close_to_tray);
    }

    #[test]
    fn corrupt_and_future_files_are_not_overwritten() {
        let dir = temp_dir("corrupt");
        let store = Store::open_in(&dir).unwrap();
        let path = dir.join("settings.json");
        fs::write(&path, b"{not json").unwrap();
        assert_eq!(store.load(), Err(LoadProblem::Corrupt));
        assert_eq!(fs::read(&path).unwrap(), b"{not json");
        let future = br#"{"schema":4,"whatever":true}"#;
        fs::write(&path, future).unwrap();
        assert_eq!(store.load(), Err(LoadProblem::FutureSchema(4)));
        assert_eq!(fs::read(&path).unwrap(), future);
        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_save_keeps_previous_file_on_failure_and_second_instance_fails() {
        let dir = temp_dir("save");
        let store = Store::open_in(&dir).unwrap();
        // Second open fails while lock held.
        assert!(Store::open_in(&dir).is_err());
        let p = Preferences {
            layout: "compact".into(),
            ..Default::default()
        };
        store.save(&p).unwrap();
        assert_eq!(store.load().unwrap(), Loaded::Current(p.clone()));
        // Invalid value is rejected before touching disk.
        let mut bad = p.clone();
        bad.layout = "wide".into();
        assert!(store.save(&bad).is_err());
        assert_eq!(store.load().unwrap().prefs().layout, "compact");
        // No temporary files remain.
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        drop(store);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validation_rejects_bad_shortcuts_and_layouts() {
        let p = Preferences {
            layout: "wide".into(),
            ..Default::default()
        };
        assert!(p.validate().is_err());
        let mut p = Preferences::default();
        p.shortcuts.bindings.insert("evil".into(), "Ctrl+X".into());
        assert!(p.validate().is_err());
        let mut p = Preferences::default();
        p.shortcuts
            .bindings
            .insert("mic.mute".into(), "Ctrl+Alt+M".into());
        assert!(p.validate().is_ok());
    }
    #[test]
    fn schema2_migrates_keeping_global_and_pair_audio_separately() {
        let raw = br#"{
            "schema":2,"adb":"adb","theme":1,"reduced_motion":false,
            "size":[900.0,640.0],"gain":6,"volume":70,"profile":1,
            "language":"en","layout":"diagnostics",
            "shortcuts":{"enabled":true,"bindings":{"mic.mute":"Ctrl+Alt+M"}}
        }"#;
        let loaded = parse_preferences(raw).unwrap();
        assert!(loaded.migrated());
        assert_eq!(loaded.source_schema(), 2);
        let p = loaded.prefs();
        assert_eq!(p.schema, 3);
        assert_eq!(p.language, "en");
        assert_eq!(p.layout, "diagnostics");
        assert!(p.shortcuts.enabled);
        let a = loaded.legacy_audio().unwrap();
        assert_eq!((a.gain, a.volume, a.profile), (6, 70, 1));
        // Invalid legacy audio values fail rather than silently clamping.
        let bad = br#"{"schema":2,"adb":"adb","theme":1,"reduced_motion":false,"size":[900.0,640.0],"gain":99,"volume":70,"profile":1,"language":"en","layout":"diagnostics","shortcuts":{"enabled":false,"bindings":{}}}"#;
        assert!(matches!(
            parse_preferences(bad),
            Err(LoadProblem::Invalid(_))
        ));
    }
}

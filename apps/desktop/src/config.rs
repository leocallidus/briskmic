use anyhow::{Context, Result};
use bm_desktop_common::prefs::{LoadProblem, Loaded, Preferences, Store as InnerStore};
use bm_session::{Mode, Snapshot};
use std::{fs::OpenOptions, io::Write, path::Path};

pub struct Store {
    inner: InnerStore,
}
pub struct LoadedPrefs {
    pub prefs: Preferences,
    pub problem: Option<LoadProblem>,
    pub migrated: bool,
    pub legacy_audio: Option<bm_desktop_common::prefs::PairAudio>,
}
impl Store {
    pub fn open_default() -> Result<Self> {
        Ok(Self {
            inner: InnerStore::open_default()?,
        })
    }
    #[cfg(test)]
    pub fn open_in(dir: impl AsRef<Path>) -> Result<Self> {
        Ok(Self {
            inner: InnerStore::open_in(dir)?,
        })
    }
    pub fn load(&self) -> LoadedPrefs {
        match self.inner.load() {
            Ok(Loaded::Current(prefs)) => LoadedPrefs {
                prefs,
                problem: None,
                migrated: false,
                legacy_audio: None,
            },
            Ok(Loaded::Migrated {
                prefs,
                legacy_audio,
                ..
            }) => LoadedPrefs {
                prefs,
                problem: None,
                migrated: true,
                legacy_audio,
            },
            Err(problem) => LoadedPrefs {
                prefs: Preferences::default(),
                problem: Some(problem),
                migrated: false,
                legacy_audio: None,
            },
        }
    }
    pub fn save(&self, prefs: &Preferences) -> Result<()> {
        self.inner.save(prefs)
    }
}

/// True only for stable catalog-style diagnostic codes. Arbitrary user text,
/// paths and exception strings are never copied into a diagnostics report.
fn safe_code(code: &str) -> bool {
    if code.is_empty() || code.len() > 48 {
        return false;
    }
    let prefixes = [
        "route.",
        "audio.",
        "link.",
        "pair.",
        "usb.",
        "device.",
        "probe.",
        "duplex.",
        "test.",
        "settings.",
        "storage.",
        "shortcut.",
        "mic.",
        "speakers.",
        "control.",
        "resource.",
    ];
    prefixes.iter().any(|p| code.starts_with(p))
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'_')
}
fn opt_f32(v: Option<f32>) -> Option<f32> {
    v.filter(|x| x.is_finite())
}
fn direction_json(s: &Snapshot, mode: Mode) -> serde_json::Value {
    let d = s.direction(mode);
    let clipping = d.clipping;
    serde_json::json!({
        "direction": if mode == Mode::Mic { "mic" } else { "speakers" },
        "stream": d.stream,
        "purpose": d.purpose,
        "delay_ms": opt_f32(d.delay),
        "mean_ms": opt_f32(d.average),
        "max_ms": null,
        "rtt_ms": opt_f32(d.rtt),
        "loss_pct": opt_f32(d.loss),
        "expected": d.expected,
        "missing": d.missing,
        "buffer_ms": d.fill,
        "target_ms": d.target,
        "jitter_ms": if d.jitter.is_finite() { Some(d.jitter) } else { None },
        "underruns": d.underruns,
        "overruns": d.overruns,
        "window_ms": d.elapsed,
        "peak_dbfs": if d.peak > 0.0 { Some(20.0 * d.peak.log10()) } else { None },
        "clipped": clipping,
        "warn": d.warn,
        "error_code": if safe_code(&d.notice_code) { Some(d.notice_code.clone()) } else { None },
    })
}

/// Whitelist-only diagnostics document. Contains no PCM, pair code, keys,
/// device/user names, paths, IP/MAC addresses, ADB serials, shortcut keys or
/// raw platform errors.
pub fn report(s: &Snapshot, points: &[Option<f32>]) -> String {
    let mut d: Vec<_> = points.iter().flatten().copied().collect();
    d.sort_by(f32::total_cmp);
    let p = |pct: usize| {
        d.get((pct * d.len()).div_ceil(100).saturating_sub(1))
            .copied()
    };
    let platform = if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "Unknown"
    };
    // Boundary comes from verified timestamps in the selected direction, not
    // from the mere fact that the direction is Mic or Speakers.
    let boundary = match s.direction(s.mode).boundary {
        1 if s.mode == Mode::Mic => "from_capture_to_virtual_input_system",
        1 => "from_virtual_output_to_android_output_system",
        2 if s.mode == Mode::Mic => "between_apps_capture_to_virtual_input",
        2 => "between_apps_virtual_output_to_android_output",
        _ => "none",
    };
    let profile = match s.settings.profile {
        2 => "low_latency",
        3 => "stable",
        _ => "auto",
    };
    let json = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "protocol": "BM1",
        "platform": platform,
        "transport": s.transport.key(),
        "format": "PCM16 LE 48 kHz 5 ms",
        "profile": profile,
        "mode": if s.mode == Mode::Mic { "mic" } else { "speakers" },
        "selected_direction": if s.mode == Mode::Mic { "mic" } else { "speakers" },
        "window_ms": s.elapsed,
        "mean_ms": opt_f32(s.average),
        "rtt_ms": opt_f32(s.rtt),
        "delay_samples_4hz": {"count": d.len(), "p50_ms": p(50), "p95_ms": p(95)},
        "loss_pct": opt_f32(s.loss),
        "missing": s.missing,
        "expected": s.expected,
        "underruns": s.underruns,
        "overruns": s.overruns,
        "buffer_ms": s.fill,
        "target_ms": s.target,
        "boundary": boundary,
        "duplex_capable": s.duplex_capable,
        "duplex_active": s.duplex_active,
        "route_eligible": s.route_eligible,
        "directions": {
            "mic": direction_json(s, Mode::Mic),
            "speakers": direction_json(s, Mode::Speakers),
        },
        "session_summary": s.direction(s.mode).summary,
        "error_codes": if safe_code(&s.notice_code) { vec![s.notice_code.clone()] } else { vec![] },
    });
    serde_json::to_string_pretty(&json).unwrap_or_else(|_| "{}".into())
}
pub fn export(path: &str, text: &str) -> Result<()> {
    let path = Path::new(path.trim());
    anyhow::ensure!(!path.as_os_str().is_empty(), "export.path");
    let mut o = OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut file = o.open(path).context("export.failed")?;
    let result = (|| -> Result<()> {
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        drop(file);
        let _ = std::fs::remove_file(path);
    }
    result
}

pub fn problem_code(p: LoadProblem) -> &'static str {
    match p {
        LoadProblem::Corrupt => "settings.corrupt",
        LoadProblem::FutureSchema(_) => "settings.future_schema",
        LoadProblem::Invalid(_) => "settings.invalid",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_secret_fields_or_markers() {
        let mut s = Snapshot {
            code: "12345678".into(),
            notice_code: "route.missing".into(),
            notice_arg: "SECRET-ARG".into(),
            ..Default::default()
        };
        s.mic.notice_code = "SECRET-MARKER".into();
        let r = report(&s, &[Some(42.), None, Some(12.)]);
        for forbidden in ["12345678", "SECRET-ARG", "SECRET-MARKER"] {
            assert!(!r.contains(forbidden), "report leaked {forbidden}: {r}");
        }
        assert!(r.contains("route.missing"));
        assert!(r.contains("\"p95_ms\": 42.0"));
        assert!(r.contains("\"boundary\""));
        assert!(r.contains("\"directions\""));
    }

    #[test]
    fn preview_equals_saved_and_cancel_or_overwrite_leaves_file_untouched() {
        let dir = std::env::temp_dir().join(format!(
            "briskmic-report-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Snapshot::default();
        let preview = report(&s, &[Some(10.0)]);
        let path = dir.join("report.json");
        export(path.to_str().unwrap(), &preview).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), preview);
        // Existing file is never overwritten.
        assert!(export(path.to_str().unwrap(), "different").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), preview);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_migrates_schema1_and_keeps_source_until_saved() {
        let dir = std::env::temp_dir().join(format!(
            "briskmic-store-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = br#"{"schema":1,"adb":"adb","theme":1,"reduced_motion":false,"size":[820.0,560.0],"gain":5,"volume":80,"profile":1}"#;
        std::fs::write(dir.join("settings.json"), raw).unwrap();
        {
            let store = Store::open_in(&dir).unwrap();
            let loaded = store.load();
            assert!(loaded.migrated);
            assert_eq!(loaded.prefs.schema, 3);
            assert_eq!(loaded.prefs.language, "ru");
            assert_eq!(loaded.legacy_audio.unwrap().gain, 5);
            // Loading alone does not rewrite the P0 file.
            assert_eq!(std::fs::read(dir.join("settings.json")).unwrap(), raw);
        }
        let store = Store::open_in(&dir).unwrap();
        let loaded = store.load();
        store.save(&loaded.prefs).unwrap();
        let saved = bm_desktop_common::prefs::parse_preferences(
            &std::fs::read(dir.join("settings.json")).unwrap(),
        )
        .unwrap();
        assert!(!saved.migrated());
        assert_eq!(saved.prefs(), &loaded.prefs);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

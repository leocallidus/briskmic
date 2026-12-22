//! Per-OS data locations without Unix-only APIs in the common layer.
use std::{path::PathBuf, sync::OnceLock};

fn base_dir(env_names: &[&str], fallback: &str) -> PathBuf {
    for name in env_names {
        if let Some(value) = std::env::var_os(name) {
            let p = PathBuf::from(value);
            if p.is_absolute() {
                return p;
            }
        }
    }
    PathBuf::from(fallback)
}

/// Writable user data (preferences, lock, DPAPI blob on Windows, XDG config on Unix).
pub fn config_dir() -> PathBuf {
    let dir = if cfg!(windows) {
        base_dir(&["APPDATA", "LOCALAPPDATA"], ".").join("briskmic")
    } else {
        base_dir(&["XDG_CONFIG_HOME"], ".config").join("briskmic")
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Test override used by deterministic storage tests. Never set in production.
static OVERRIDE: OnceLock<PathBuf> = OnceLock::new();
pub fn set_test_root(dir: PathBuf) -> bool {
    OVERRIDE.set(dir).is_ok()
}
pub fn data_dir() -> PathBuf {
    if let Some(root) = OVERRIDE.get() {
        let dir = root.clone();
        let _ = std::fs::create_dir_all(&dir);
        return dir;
    }
    config_dir()
}

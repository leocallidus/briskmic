//! DPAPI (current-user scope) trust storage. The encrypted blob lives in the
//! per-user briskmic data directory; plaintext identity keys never touch disk.
use anyhow::{Context, Result, bail};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use windows::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::Zeroizing;

pub struct DpapiStore {
    path: PathBuf,
    max_len: usize,
}
impl DpapiStore {
    pub fn open_default() -> Self {
        Self {
            path: bm_desktop_common::paths::data_dir().join("trust.dat"),
            max_len: 8192,
        }
    }
    pub fn open_in(dir: impl AsRef<Path>) -> Self {
        let _ = fs::create_dir_all(dir.as_ref());
        Self {
            path: dir.as_ref().join("trust.dat"),
            max_len: 8192,
        }
    }
    pub fn open_slot(dir: impl AsRef<Path>, slot: &str) -> Result<Self> {
        ensure_slot_name(slot)?;
        let dir = dir.as_ref().join("profiles");
        fs::create_dir_all(&dir)?;
        Ok(Self {
            path: dir.join(format!("{slot}.dat")),
            max_len: bm_profiles::MAX_SLOT_CONTAINER,
        })
    }
    pub fn slot_exists(&self) -> bool {
        self.path.exists()
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        // Recover a publication interrupted between backup rename and publish.
        let backup = self.path.with_extension("dat.bak");
        if !self.path.exists() && backup.exists() {
            let _ = fs::rename(&backup, &self.path);
        }
        let blob = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if blob.is_empty() || blob.len() > self.max_len + 256 {
            bail!("storage.corrupt");
        }
        let plain = unprotect(&blob).context("storage.unavailable")?;
        if plain.is_empty() || plain.len() > self.max_len {
            bail!("storage.corrupt");
        }
        Ok(Some(Zeroizing::new(plain)))
    }
    pub fn save(&self, data: Option<&[u8]>) -> Result<()> {
        match data {
            None => self.clear(),
            Some(bytes) => {
                if bytes.is_empty() || bytes.len() > self.max_len {
                    bail!("storage.invalid");
                }
                let protected = protect(bytes).context("storage.unavailable")?;
                let tmp = self
                    .path
                    .with_extension(format!("dat.{}.tmp", std::process::id()));
                let backup = self.path.with_extension("dat.bak");
                // Private temporary file in the same directory.
                let _ = fs::create_dir_all(self.path.parent().unwrap_or_else(|| Path::new(".")));
                let mut f = fs::File::create(&tmp)?;
                // DPAPI binds the ciphertext to the current Windows user; no
                // plaintext bytes are written. Publish with a recoverable
                // backup so a crash never leaves only a missing target file.
                let result = (|| -> Result<()> {
                    f.write_all(&protected)?;
                    f.sync_all()?;
                    drop(f);
                    if backup.exists() {
                        let _ = fs::remove_file(&backup);
                    }
                    if self.path.exists() {
                        fs::rename(&self.path, &backup)?;
                    }
                    match fs::rename(&tmp, &self.path) {
                        Ok(()) => {
                            let _ = fs::remove_file(&backup);
                            Ok(())
                        }
                        Err(e) => {
                            if backup.exists() {
                                let _ = fs::rename(&backup, &self.path);
                            }
                            Err(e.into())
                        }
                    }
                })();
                if result.is_err() {
                    let _ = fs::remove_file(&tmp);
                }
                result
            }
        }
    }
    pub fn clear(&self) -> Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let backup = self.path.with_extension("dat.bak");
        let _ = fs::remove_file(backup);
        Ok(())
    }
}

fn ensure_slot_name(slot: &str) -> Result<()> {
    if !(1..=64).contains(&slot.len())
        || !slot
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    {
        bail!("storage.corrupt");
    }
    Ok(())
}

/// Addressable DPAPI slot adapter for profile migration and revocation.
pub struct DpapiSlots {
    dir: PathBuf,
}
impl DpapiSlots {
    pub fn open_default() -> Self {
        Self {
            dir: bm_desktop_common::paths::data_dir(),
        }
    }
    pub fn open_in(dir: impl AsRef<Path>) -> Self {
        Self {
            dir: dir.as_ref().to_path_buf(),
        }
    }
    fn slot_store(&self, slot: &str) -> Result<DpapiStore> {
        DpapiStore::open_slot(&self.dir, slot)
    }
}
impl bm_desktop_common::migration::SecretSlots for DpapiSlots {
    fn load_slot(
        &self,
        slot: &str,
    ) -> std::result::Result<Option<Zeroizing<Vec<u8>>>, bm_desktop_common::migration::SlotError>
    {
        use bm_desktop_common::migration::SlotError;
        let store = self.slot_store(slot).map_err(|_| SlotError::Corrupt)?;
        store.load().map_err(|e| {
            let s = e.to_string();
            if s.contains("storage.corrupt") {
                SlotError::Corrupt
            } else if s.contains("storage.unavailable") {
                SlotError::Unavailable
            } else {
                SlotError::Io
            }
        })
    }
    fn save_slot(
        &self,
        slot: &str,
        data: &[u8],
    ) -> std::result::Result<(), bm_desktop_common::migration::SlotError> {
        use bm_desktop_common::migration::SlotError;
        let store = self.slot_store(slot).map_err(|_| SlotError::Corrupt)?;
        store.save(Some(data)).map_err(|e| {
            if e.to_string().contains("storage.invalid") {
                SlotError::TooLarge
            } else if e.to_string().contains("storage.unavailable") {
                SlotError::Unavailable
            } else {
                SlotError::Io
            }
        })
    }
    fn delete_slot(
        &self,
        slot: &str,
    ) -> std::result::Result<(), bm_desktop_common::migration::SlotError> {
        use bm_desktop_common::migration::SlotError;
        let store = self.slot_store(slot).map_err(|_| SlotError::Corrupt)?;
        store.clear().map_err(|_| SlotError::Unavailable)
    }
    fn load_legacy(
        &self,
    ) -> std::result::Result<Option<Zeroizing<Vec<u8>>>, bm_desktop_common::migration::SlotError>
    {
        use bm_desktop_common::migration::SlotError;
        DpapiStore::open_in(&self.dir).load().map_err(|e| {
            let s = e.to_string();
            if s.contains("storage.corrupt") {
                SlotError::Corrupt
            } else {
                SlotError::Unavailable
            }
        })
    }
    fn delete_legacy(&self) -> std::result::Result<(), bm_desktop_common::migration::SlotError> {
        use bm_desktop_common::migration::SlotError;
        DpapiStore::open_in(&self.dir)
            .clear()
            .map_err(|_| SlotError::Unavailable)
    }
}

fn protect(data: &[u8]) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?;
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            output.pbData as *mut _,
        )));
        Ok(out)
    }
}
fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?;
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        let _ = LocalFree(Some(windows::Win32::Foundation::HLOCAL(
            output.pbData as *mut _,
        )));
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "briskmic-dpapi-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn dpapi_roundtrip_writes_only_ciphertext_and_clear_is_idempotent() {
        let dir = temp_dir("roundtrip");
        let store = DpapiStore::open_in(&dir);
        assert_eq!(store.load().unwrap(), None);
        assert_eq!(store.load().unwrap(), None);
        let secret = b"BMTRST1\0 test trust marker";
        store.save(Some(secret)).unwrap();
        let raw = fs::read(store.path()).unwrap();
        assert!(!raw.windows(secret.len()).any(|w| w == secret));
        let loaded = store.load().unwrap().unwrap();
        assert_eq!(&loaded[..], secret);
        store.clear().unwrap();
        store.clear().unwrap();
        assert_eq!(store.load().unwrap(), None);
        // Corrupt blob must fail, not silently fall back to plaintext.
        fs::write(store.path(), b"not dpapi").unwrap();
        assert!(store.load().is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}

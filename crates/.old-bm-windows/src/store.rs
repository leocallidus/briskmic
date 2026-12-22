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
}
impl DpapiStore {
    pub fn open_default() -> Self {
        Self {
            path: bm_desktop_common::paths::data_dir().join("trust.dat"),
        }
    }
    pub fn open_in(dir: impl AsRef<Path>) -> Self {
        let _ = fs::create_dir_all(dir.as_ref());
        Self {
            path: dir.as_ref().join("trust.dat"),
        }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let blob = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if blob.is_empty() || blob.len() > 64 * 1024 {
            bail!("storage.corrupt");
        }
        let plain = unprotect(&blob).context("storage.unavailable")?;
        Ok(Some(Zeroizing::new(plain)))
    }
    pub fn save(&self, data: Option<&[u8]>) -> Result<()> {
        match data {
            None => self.clear(),
            Some(bytes) => {
                if bytes.is_empty() || bytes.len() > 8192 {
                    bail!("storage.invalid");
                }
                let protected = protect(bytes).context("storage.unavailable")?;
                let tmp = self
                    .path
                    .with_extension(format!("{}.tmp", std::process::id()));
                let mut f = fs::File::create(&tmp)?;
                // Best effort: restrict to the current user; DPAPI already
                // binds the blob to this Windows user profile.
                let result = (|| -> Result<()> {
                    f.write_all(&protected)?;
                    f.sync_all()?;
                    drop(f);
                    if self.path.exists() {
                        let _ = fs::remove_file(&self.path);
                    }
                    fs::rename(&tmp, &self.path)?;
                    Ok(())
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
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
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

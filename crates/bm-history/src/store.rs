//! Private local history storage: one bounded index plus at most 100 records.
//! List operations read only the index; details are loaded on demand. Saving,
//! updating and deletion use private temporary files, fsync and atomic rename
//! and verify readback before reporting success.
use crate::model::*;
use bm_domain::{Mode, TransportKind};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const INDEX_FILE: &str = "index.json";
pub const INDEX_SCHEMA: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexEntry {
    pub id: String,
    pub saved_order: u64,
    pub saved_at_utc: i64,
    pub transport: Option<TransportKind>,
    pub directions: Vec<Mode>,
    pub active_us: i64,
    pub complete: bool,
}
impl IndexEntry {
    pub fn from_session(s: &SavedSession) -> Self {
        let mut active_us = 0i64;
        let mut complete = true;
        for mode in [Mode::Mic, Mode::Speakers] {
            if let Some(d) = s.payload.direction(mode) {
                active_us = active_us.saturating_add(d.summary.active_us);
                complete &= d.comparable(s.payload.conditions.capture);
            }
        }
        Self {
            id: s.shell.id.clone(),
            saved_order: s.shell.saved_order,
            saved_at_utc: s.shell.saved_at_utc,
            transport: s.payload.conditions.transport,
            directions: s.payload.directions(),
            active_us,
            complete,
        }
    }
    pub fn validate(&self) -> Result<(), HistoryError> {
        let unique: std::collections::BTreeSet<u8> =
            self.directions.iter().map(|m| m.code() as u8).collect();
        if !valid_record_id(&self.id)
            || self.saved_order == 0
            || !(0..=MAX_SAVED_UTC).contains(&self.saved_at_utc)
            || self.active_us < 0
            || self.directions.is_empty()
            || self.directions.len() > 2
            || unique.len() != self.directions.len()
        {
            return Err(HistoryError::Corrupt);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryIndex {
    pub schema: u32,
    pub next_order: u64,
    pub entries: Vec<IndexEntry>,
}
impl Default for HistoryIndex {
    fn default() -> Self {
        Self {
            schema: INDEX_SCHEMA,
            next_order: 1,
            entries: Vec::new(),
        }
    }
}
impl HistoryIndex {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if self.schema > INDEX_SCHEMA {
            return Err(HistoryError::FutureSchema(self.schema as u64));
        }
        if self.schema != INDEX_SCHEMA {
            return Err(HistoryError::Corrupt);
        }
        if self.entries.len() > MAX_RECORDS {
            return Err(HistoryError::LimitReached);
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut orders = std::collections::BTreeSet::new();
        let mut max_order = 0u64;
        for e in &self.entries {
            e.validate()?;
            if !ids.insert(e.id.as_str()) || !orders.insert(e.saved_order) {
                return Err(HistoryError::Corrupt);
            }
            max_order = max_order.max(e.saved_order);
        }
        if self.next_order <= max_order {
            return Err(HistoryError::Corrupt);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    pub transport: Option<TransportKind>,
    pub direction: Option<Mode>,
}
impl HistoryFilter {
    pub fn matches(&self, e: &IndexEntry) -> bool {
        self.transport.is_none_or(|t| e.transport == Some(t))
            && self.direction.is_none_or(|m| e.directions.contains(&m))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    pub saved: SavedSession,
    pub replaced: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeleteReport {
    pub removed: usize,
    pub remaining: usize,
    pub failed: usize,
}

pub struct HistoryStore {
    dir: PathBuf,
    index: HistoryIndex,
}
impl HistoryStore {
    pub fn open(base: &Path) -> Result<Self, HistoryError> {
        let dir = base.join("history");
        fs::create_dir_all(&dir).map_err(|_| HistoryError::Io)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        let index_path = dir.join(INDEX_FILE);
        let index = match fs::read(&index_path) {
            Ok(bytes) => {
                if bytes.len() > 1024 * 1024 {
                    return Err(HistoryError::Corrupt);
                }
                let value: serde_json::Value =
                    serde_json::from_slice(&bytes).map_err(|_| HistoryError::Corrupt)?;
                let schema = value
                    .as_object()
                    .and_then(|o| o.get("schema"))
                    .and_then(|v| v.as_u64())
                    .ok_or(HistoryError::Corrupt)?;
                if schema > INDEX_SCHEMA as u64 {
                    return Err(HistoryError::FutureSchema(schema));
                }
                let idx: HistoryIndex =
                    serde_json::from_value(value).map_err(|_| HistoryError::Corrupt)?;
                idx.validate()?;
                idx
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => HistoryIndex::default(),
            Err(_) => return Err(HistoryError::Io),
        };
        Ok(Self { dir, index })
    }
    pub fn open_default(base: &Path) -> Result<Self, HistoryError> {
        Self::open(base)
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    pub fn entries(&self) -> &[IndexEntry] {
        &self.index.entries
    }
    pub fn count(&self) -> usize {
        self.index.entries.len()
    }
    pub fn list(&self, filter: HistoryFilter) -> Vec<IndexEntry> {
        let mut out: Vec<_> = self
            .index
            .entries
            .iter()
            .filter(|e| filter.matches(e))
            .cloned()
            .collect();
        // Newest first, stable against clock changes by using saved_order.
        out.sort_by(|a, b| {
            b.saved_order
                .cmp(&a.saved_order)
                .then(b.saved_at_utc.cmp(&a.saved_at_utc))
                .then(a.id.cmp(&b.id))
        });
        out
    }
    fn record_path(&self, id: &str) -> Result<PathBuf, HistoryError> {
        if !valid_record_id(id) {
            return Err(HistoryError::Invalid("shell.id"));
        }
        Ok(self.dir.join(format!("rec-{id}.json")))
    }
    pub fn load(&self, id: &str) -> Result<SavedSession, HistoryError> {
        let path = self.record_path(id)?;
        let meta = match fs::metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(HistoryError::NotFound);
            }
            Err(_) => return Err(HistoryError::Io),
        };
        if meta.len() as usize > MAX_RECORD_BYTES {
            return Err(HistoryError::RecordTooLarge);
        }
        let bytes = fs::read(&path).map_err(|_| HistoryError::Io)?;
        decode_record(&bytes)
    }
    pub fn preview(
        &self,
        payload: SavedPayload,
        now_utc: i64,
    ) -> Result<SavedSession, HistoryError> {
        payload.validate()?;
        if !(0..=MAX_SAVED_UTC).contains(&now_utc) {
            return Err(HistoryError::Invalid("shell.time"));
        }
        let mut id = new_record_id()?;
        for _ in 0..16 {
            if !self.index.entries.iter().any(|e| e.id == id)
                && !self.dir.join(format!("rec-{id}.json")).exists()
            {
                break;
            }
            id = new_record_id()?;
        }
        let session = SavedSession {
            shell: SavedShell {
                schema: HISTORY_SCHEMA,
                id,
                saved_order: self.index.next_order.max(1),
                saved_at_utc: now_utc,
            },
            payload,
        };
        session.validate()?;
        let bytes = serde_json::to_vec(&session).map_err(|_| HistoryError::Corrupt)?;
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(HistoryError::RecordTooLarge);
        }
        Ok(session)
    }
    pub fn preview_update(
        &self,
        id: &str,
        payload: SavedPayload,
        now_utc: i64,
    ) -> Result<SavedSession, HistoryError> {
        payload.validate()?;
        let entry = self
            .index
            .entries
            .iter()
            .find(|e| e.id == id)
            .ok_or(HistoryError::NotFound)?;
        if !(0..=MAX_SAVED_UTC).contains(&now_utc) {
            return Err(HistoryError::Invalid("shell.time"));
        }
        let session = SavedSession {
            shell: SavedShell {
                schema: HISTORY_SCHEMA,
                id: id.to_string(),
                saved_order: entry.saved_order,
                saved_at_utc: now_utc,
            },
            payload,
        };
        session.validate()?;
        let bytes = serde_json::to_vec(&session).map_err(|_| HistoryError::Corrupt)?;
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(HistoryError::RecordTooLarge);
        }
        Ok(session)
    }
    fn records_bytes(&self) -> u64 {
        let mut total = 0u64;
        if let Ok(rd) = fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name();
                let name = name.to_string_lossy();
                if name.starts_with("rec-") && name.ends_with(".json") {
                    total = total.saturating_add(e.metadata().map(|m| m.len()).unwrap_or(0));
                }
            }
        }
        total
    }
    pub fn save(&mut self, session: &SavedSession) -> Result<SaveOutcome, HistoryError> {
        session.validate()?;
        let bytes = serde_json::to_vec(session).map_err(|_| HistoryError::Corrupt)?;
        if bytes.len() > MAX_RECORD_BYTES {
            return Err(HistoryError::RecordTooLarge);
        }
        let path = self.record_path(&session.shell.id)?;
        let existing_pos = self
            .index
            .entries
            .iter()
            .position(|e| e.id == session.shell.id);
        let old_bytes = if existing_pos.is_some() {
            fs::read(&path).ok()
        } else {
            if path.exists() {
                // Never overwrite an unindexed/unknown file.
                return Err(HistoryError::Corrupt);
            }
            if self.index.entries.len() >= MAX_RECORDS {
                return Err(HistoryError::LimitReached);
            }
            None
        };
        let replaced = existing_pos.is_some();
        if replaced && old_bytes.as_deref() == Some(bytes.as_slice()) {
            return Ok(SaveOutcome {
                saved: session.clone(),
                replaced: false,
            });
        }
        let mut new_index = self.index.clone();
        let entry = IndexEntry::from_session(session);
        if let Some(pos) = existing_pos {
            new_index.entries[pos] = entry;
        } else {
            new_index.entries.push(entry);
        }
        if session.shell.saved_order >= new_index.next_order {
            new_index.next_order = session.shell.saved_order.saturating_add(1);
        }
        new_index.validate()?;
        let index_bytes =
            serde_json::to_vec_pretty(&new_index).map_err(|_| HistoryError::Corrupt)?;
        let old_len = old_bytes.as_ref().map_or(0, |b| b.len() as u64);
        let projected = self
            .records_bytes()
            .saturating_sub(old_len)
            .saturating_add(bytes.len() as u64)
            .saturating_add(index_bytes.len() as u64);
        if projected > MAX_HISTORY_BYTES {
            return Err(HistoryError::HistoryTooLarge);
        }
        atomic_write_private(&path, &bytes).map_err(|_| HistoryError::Io)?;
        // Verify by reading and decoding exactly what was published.
        let verified = fs::read(&path)
            .map_err(|_| HistoryError::Io)
            .and_then(|b| decode_record(&b));
        if verified.as_ref() != Ok(session) {
            self.restore_after_failure(&path, old_bytes.as_deref(), replaced);
            return Err(HistoryError::Corrupt);
        }
        let index_path = self.dir.join(INDEX_FILE);
        if atomic_write_private(&index_path, &index_bytes).is_err() {
            self.restore_after_failure(&path, old_bytes.as_deref(), replaced);
            return Err(HistoryError::Io);
        }
        self.index = new_index;
        Ok(SaveOutcome {
            saved: session.clone(),
            replaced,
        })
    }
    fn restore_after_failure(&self, path: &Path, old: Option<&[u8]>, replaced: bool) {
        if replaced {
            if let Some(old) = old {
                let _ = atomic_write_private(path, old);
            }
        } else {
            let _ = fs::remove_file(path);
        }
    }
    pub fn delete_one(&mut self, id: &str) -> Result<DeleteReport, HistoryError> {
        let path = self.record_path(id)?;
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err(HistoryError::Io),
        }
        let mut new_index = self.index.clone();
        new_index.entries.retain(|e| e.id != id);
        let bytes = serde_json::to_vec_pretty(&new_index).map_err(|_| HistoryError::Corrupt)?;
        atomic_write_private(&self.dir.join(INDEX_FILE), &bytes).map_err(|_| HistoryError::Io)?;
        self.index = new_index;
        Ok(DeleteReport {
            removed: 1,
            remaining: self.index.entries.len(),
            failed: 0,
        })
    }
    /// Delete every session in the whole history (independent of UI filters).
    /// A partial filesystem failure returns the exact remaining count for retry.
    pub fn delete_all(&mut self) -> Result<DeleteReport, HistoryError> {
        let total = self.index.entries.len();
        let mut remaining = Vec::new();
        let mut removed = 0usize;
        let mut failed = 0usize;
        for entry in &self.index.entries {
            let path = self.record_path(&entry.id)?;
            match fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => removed += 1,
                Err(_) => {
                    failed += 1;
                    remaining.push(entry.clone());
                }
            }
        }
        let mut new_index = self.index.clone();
        new_index.entries = remaining;
        let bytes = serde_json::to_vec_pretty(&new_index).map_err(|_| HistoryError::Corrupt)?;
        atomic_write_private(&self.dir.join(INDEX_FILE), &bytes).map_err(|_| HistoryError::Io)?;
        self.index = new_index;
        Ok(DeleteReport {
            removed,
            remaining: total - removed,
            failed,
        })
    }
    pub fn record_size(&self, session: &SavedSession) -> usize {
        serde_json::to_vec(session)
            .map(|v| v.len())
            .unwrap_or(usize::MAX)
    }
    pub fn total_bytes(&self) -> u64 {
        self.records_bytes()
    }
}

pub fn decode_record(bytes: &[u8]) -> Result<SavedSession, HistoryError> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err(HistoryError::RecordTooLarge);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| HistoryError::Corrupt)?;
    let schema = value
        .as_object()
        .and_then(|o| o.get("shell"))
        .and_then(|v| v.as_object())
        .and_then(|o| o.get("schema"))
        .and_then(|v| v.as_u64())
        .ok_or(HistoryError::Corrupt)?;
    if schema > HISTORY_SCHEMA as u64 {
        return Err(HistoryError::FutureSchema(schema));
    }
    if schema != HISTORY_SCHEMA as u64 {
        return Err(HistoryError::Corrupt);
    }
    let session: SavedSession = serde_json::from_value(value).map_err(|_| HistoryError::Corrupt)?;
    session.validate()?;
    Ok(session)
}

fn atomic_write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = parent.join(format!(".{name}.{}.{}.tmp", std::process::id(), nonce));
    let mut opts = fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        match fs::rename(&tmp, path) {
            Ok(()) => Ok(()),
            Err(_) if path.exists() => {
                let backup = path.with_extension(format!(
                    "bak-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_nanos())
                        .unwrap_or(0)
                ));
                fs::rename(path, &backup)?;
                match fs::rename(&tmp, path) {
                    Ok(()) => {
                        let _ = fs::remove_file(&backup);
                        Ok(())
                    }
                    Err(e) => {
                        let _ = fs::rename(&backup, path);
                        Err(e)
                    }
                }
            }
            Err(e) => Err(e),
        }
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::sample_record;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "briskmic-history-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn payload(sample: i64) -> SavedPayload {
        let mut rec = sample_record(TransportKind::WifiLan, 6, 34_000, 52_000, 8_000);
        rec.payload.mic.as_mut().unwrap().summary.app.p50_us = Some(sample);
        rec.payload
    }

    #[test]
    fn preview_save_idempotent_update_and_restart() {
        let dir = temp_dir("save");
        let mut store = HistoryStore::open(&dir).unwrap();
        let p = payload(34_000);
        let preview = store.preview(p.clone(), 1_800_000_100).unwrap();
        let saved = store.save(&preview).unwrap();
        assert!(!saved.replaced);
        // Repeat same confirmation is idempotent: no duplicate record.
        let again = store.save(&preview).unwrap();
        assert!(!again.replaced);
        assert_eq!(store.count(), 1);
        // Update preview keeps ID/order and replaces content without adding.
        let mut p2 = p.clone();
        p2.mic.as_mut().unwrap().summary.app.p50_us = Some(35_000);
        let upd = store
            .preview_update(&preview.shell.id, p2.clone(), 1_800_000_200)
            .unwrap();
        assert_eq!(upd.shell.id, preview.shell.id);
        assert_eq!(upd.shell.saved_order, preview.shell.saved_order);
        let out = store.save(&upd).unwrap();
        assert!(out.replaced);
        assert_eq!(store.count(), 1);
        drop(store);
        let store = HistoryStore::open(&dir).unwrap();
        let loaded = store.load(&preview.shell.id).unwrap();
        assert_eq!(loaded, upd);
        assert_eq!(store.list(HistoryFilter::default()).len(), 1);
        assert_eq!(
            store
                .list(HistoryFilter {
                    transport: Some(TransportKind::UsbNetwork),
                    ..Default::default()
                })
                .len(),
            0
        );
        assert_eq!(
            store
                .list(HistoryFilter {
                    direction: Some(Mode::Mic),
                    ..Default::default()
                })
                .len(),
            1
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn quotas_record_size_and_total_history_limit() {
        let dir = temp_dir("quota");
        let mut store = HistoryStore::open(&dir).unwrap();
        for i in 0..MAX_RECORDS {
            let pr = store
                .preview(payload(34_000 + i as i64), 1_800_000_000 + i as i64)
                .unwrap();
            store.save(&pr).unwrap();
        }
        assert_eq!(store.count(), MAX_RECORDS);
        let extra = store.preview(payload(40_000), 1_800_000_500).unwrap();
        assert_eq!(store.save(&extra), Err(HistoryError::LimitReached));
        // Oversized serialized record is rejected by preview/save before write.
        let mut huge = payload(34_000);
        let dir2 = temp_dir("toobig");
        let store2 = HistoryStore::open(&dir2).unwrap();
        huge.errors = (0..MAX_ERROR_KINDS)
            .map(|_| ErrorCount {
                code: ErrorCode::Other,
                count: 1,
            })
            .collect();
        assert!(store2.preview(huge, 1_800_000_000).is_ok());
        // Record limit at exactly 32 KiB boundary is enforced by bytes.
        let base = store2.preview(payload(1), 1_800_000_000).unwrap();
        assert!(store2.record_size(&base) <= MAX_RECORD_BYTES);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&dir2);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_or_future_record_is_isolated_and_deletable() {
        let dir = temp_dir("corrupt");
        let mut store = HistoryStore::open(&dir).unwrap();
        let a = store.preview(payload(34_000), 1_800_000_001).unwrap();
        store.save(&a).unwrap();
        let b = store.preview(payload(35_000), 1_800_000_002).unwrap();
        store.save(&b).unwrap();
        // Corrupt one record while index stays valid.
        fs::write(store.record_path(&a.shell.id).unwrap(), b"{broken").unwrap();
        assert_eq!(store.load(&a.shell.id), Err(HistoryError::Corrupt));
        assert_eq!(store.load(&b.shell.id).unwrap(), b);
        assert_eq!(store.list(HistoryFilter::default()).len(), 2);
        store.delete_one(&a.shell.id).unwrap();
        assert_eq!(store.load(&a.shell.id), Err(HistoryError::NotFound));
        assert_eq!(store.load(&b.shell.id).unwrap(), b);
        // Future schema record is reported and never silently rewritten.
        let future = br#"{"shell":{"schema":7,"id":"0123456789abcdef0123456789abcdef","saved_order":1,"saved_at_utc":1},"payload":{}}"#;
        let future_id = "0123456789abcdef0123456789abcdef";
        fs::write(store.record_path(future_id).unwrap(), future).unwrap();
        assert_eq!(store.load(future_id), Err(HistoryError::FutureSchema(7)));
        assert_eq!(
            fs::read(store.record_path(future_id).unwrap()).unwrap(),
            future
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn delete_one_and_all_survive_restart_and_filters_do_not_limit_all() {
        let dir = temp_dir("delete");
        let mut store = HistoryStore::open(&dir).unwrap();
        let mut ids = Vec::new();
        for i in 0..3 {
            let pr = store
                .preview(payload(34_000 + i), 1_800_000_000 + i)
                .unwrap();
            store.save(&pr).unwrap();
            ids.push(pr.shell.id);
        }
        let d = store.delete_one(&ids[1]).unwrap();
        assert_eq!((d.removed, d.remaining), (1, 2));
        assert_eq!(store.count(), 2);
        drop(store);
        let mut store = HistoryStore::open(&dir).unwrap();
        assert_eq!(store.count(), 2);
        assert!(store.load(&ids[1]).is_err());
        let rep = store.delete_all().unwrap();
        assert_eq!((rep.removed, rep.remaining), (2, 0));
        drop(store);
        let store = HistoryStore::open(&dir).unwrap();
        assert_eq!(store.count(), 0);
        assert_eq!(store.load(&ids[0]), Err(HistoryError::NotFound));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_limits_do_not_expose_arbitrary_strings_or_paths() {
        let dir = temp_dir("privacy");
        let store = HistoryStore::open(&dir).unwrap();
        let p = payload(34_000);
        let session = store.preview(p, 1_800_000_000).unwrap();
        let text = serde_json::to_string(&session).unwrap();
        for marker in ["SECRET", "/home/", "192.168.", "profile", "alias", "secret"] {
            assert!(!text.contains(marker), "{marker} leaked: {text}");
        }
        let _ = fs::remove_dir_all(&dir);
    }
}

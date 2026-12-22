//! Durable single-pair -> multi-profile migration and revocation journal.
//! Sources are read without modification, the new slot is verified by reading
//! back, the catalog is published atomically, and an interrupted operation is
//! resumed with the same local IDs without resurrecting a revoked pair.
use crate::prefs::PairAudio;
use bm_profiles::{
    CatalogLoad, CatalogLoadError, PartnerRole, ProfileCatalog, ProfileError, ProfileRecord,
    SlotContainer, TrustRef, atomic_write_private, load_catalog, neutral_alias, save_catalog,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use zeroize::Zeroizing;

pub const MIGRATION_FILE: &str = "migration.json";
pub const REVOCATION_FILE: &str = "revocations.json";
pub const MIGRATION_SCHEMA: u32 = 1;
pub const REVOCATION_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotError {
    Unavailable,
    Corrupt,
    TooLarge,
    Io,
}
impl SlotError {
    pub fn code(self) -> &'static str {
        match self {
            Self::Unavailable => "storage.unavailable",
            Self::Corrupt => "storage.corrupt",
            Self::TooLarge => "storage.invalid",
            Self::Io => "storage.unavailable",
        }
    }
}

/// Platform secret-slot adapter. Implementations must encrypt at rest with the
/// OS user context and never put secret material in process arguments/logs.
pub trait SecretSlots: Send + Sync {
    fn load_slot(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError>;
    fn save_slot(&self, slot: &str, data: &[u8]) -> Result<(), SlotError>;
    fn delete_slot(&self, slot: &str) -> Result<(), SlotError>;
    /// Legacy single pair-v1 slot for migration only.
    fn load_legacy(&self) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError>;
    fn delete_legacy(&self) -> Result<(), SlotError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyBundle {
    Valid(Zeroizing<Vec<u8>>),
    NeedsConfirm,
    Corrupt,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MigrationStage {
    Prepared,
    SlotWritten,
    CatalogPublished,
    LegacyCleanupPending,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MigrationJournal {
    pub schema: u32,
    pub stage: MigrationStage,
    pub profile_id: String,
    pub slot: String,
    pub slot_version: u64,
    pub legacy_present: bool,
}
impl MigrationJournal {
    fn validate(&self) -> Result<(), MigrationError> {
        if self.schema > MIGRATION_SCHEMA {
            return Err(MigrationError::FutureSchema(self.schema as u64));
        }
        if self.schema != MIGRATION_SCHEMA {
            return Err(MigrationError::Corrupt);
        }
        bm_profiles::validate_profile_id(&self.profile_id).map_err(|_| MigrationError::Corrupt)?;
        TrustRef {
            slot: self.slot.clone(),
            version: self.slot_version,
        }
        .validate()
        .map_err(|_| MigrationError::Corrupt)?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevocationEntry {
    pub profile_id: String,
    pub slot: String,
    pub slot_version: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RevocationJournal {
    pub schema: u32,
    pub pending: Vec<RevocationEntry>,
}
impl Default for RevocationJournal {
    fn default() -> Self {
        Self {
            schema: REVOCATION_SCHEMA,
            pending: Vec::new(),
        }
    }
}
impl RevocationJournal {
    fn validate(&self) -> Result<(), MigrationError> {
        if self.schema > REVOCATION_SCHEMA {
            return Err(MigrationError::FutureSchema(self.schema as u64));
        }
        if self.schema != REVOCATION_SCHEMA {
            return Err(MigrationError::Corrupt);
        }
        if self.pending.len() > 64 {
            return Err(MigrationError::Corrupt);
        }
        for e in &self.pending {
            bm_profiles::validate_profile_id(&e.profile_id).map_err(|_| MigrationError::Corrupt)?;
            TrustRef {
                slot: e.slot.clone(),
                version: e.slot_version,
            }
            .validate()
            .map_err(|_| MigrationError::Corrupt)?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationError {
    FutureSchema(u64),
    Corrupt,
    Storage(SlotError),
    Catalog(ProfileError),
    CatalogLoad(CatalogLoadError),
    SlotMismatch,
    LegacyNeedsConfirm,
    LegacyCorrupt,
    LegacyUnsupported,
}
impl MigrationError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::FutureSchema(_) => "pair.future_schema",
            Self::Corrupt => "pair.corrupt",
            Self::Storage(e) => e.code(),
            Self::Catalog(e) => e.code(),
            Self::CatalogLoad(e) => e.code(),
            Self::SlotMismatch => "storage.corrupt",
            Self::LegacyNeedsConfirm => "pair.confirm_again",
            Self::LegacyCorrupt => "storage.corrupt",
            Self::LegacyUnsupported => "pair.future_schema",
        }
    }
}
impl std::fmt::Display for MigrationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for MigrationError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MigrationOutcome {
    Noop,
    Existing,
    Migrated { profile_id: String },
    LegacyNeedsConfirm,
    LegacyCleanupPending { profile_id: String },
    LegacySourceRefused { reason: &'static str },
}

fn load_journal(path: &Path) -> Result<Option<MigrationJournal>, MigrationError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(MigrationError::Corrupt),
    };
    if bytes.len() > 16 * 1024 {
        return Err(MigrationError::Corrupt);
    }
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| MigrationError::Corrupt)?;
    if value
        .as_object()
        .and_then(|o| o.get("schema"))
        .and_then(|v| v.as_u64())
        .is_some_and(|s| s > MIGRATION_SCHEMA as u64)
    {
        return Err(MigrationError::FutureSchema(
            value["schema"].as_u64().unwrap_or(0),
        ));
    }
    let j: MigrationJournal = serde_json::from_value(value).map_err(|_| MigrationError::Corrupt)?;
    j.validate()?;
    Ok(Some(j))
}
fn save_journal(path: &Path, journal: &MigrationJournal) -> Result<(), MigrationError> {
    journal.validate()?;
    let bytes = serde_json::to_vec_pretty(journal).map_err(|_| MigrationError::Corrupt)?;
    atomic_write_private(path, &bytes).map_err(|_| MigrationError::Corrupt)
}

pub fn load_revocations(dir: &Path) -> Result<Option<RevocationJournal>, MigrationError> {
    let path = dir.join(REVOCATION_FILE);
    let bytes = match fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(MigrationError::Corrupt),
    };
    let value: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| MigrationError::Corrupt)?;
    let schema = value
        .as_object()
        .and_then(|o| o.get("schema"))
        .and_then(|v| v.as_u64())
        .ok_or(MigrationError::Corrupt)?;
    if schema > REVOCATION_SCHEMA as u64 {
        return Err(MigrationError::FutureSchema(schema));
    }
    let j: RevocationJournal =
        serde_json::from_value(value).map_err(|_| MigrationError::Corrupt)?;
    j.validate()?;
    Ok(Some(j))
}
fn save_revocations(dir: &Path, j: &RevocationJournal) -> Result<(), MigrationError> {
    j.validate()?;
    let bytes = serde_json::to_vec_pretty(j).map_err(|_| MigrationError::Corrupt)?;
    atomic_write_private(&dir.join(REVOCATION_FILE), &bytes).map_err(|_| MigrationError::Corrupt)
}
fn append_revocation(
    dir: &Path,
    entry: RevocationEntry,
    slots: &dyn SecretSlots,
) -> Result<(), MigrationError> {
    let mut j = load_revocations(dir)?.unwrap_or_default();
    if !j.pending.iter().any(|e| e.slot == entry.slot) {
        j.pending.push(entry);
    }
    // The durable revocation mark must be committed before touching the slot.
    save_revocations(dir, &j)?;
    let _ = slots; // reserved for explicit verify helper
    Ok(())
}

/// Process pending revocations before loading profiles on startup. A failed
/// delete stays pending and repeats on the next run; a revoked slot is never
/// re-imported because its catalog record was already removed/omitted.
pub fn complete_revocations(
    dir: &Path,
    slots: &dyn SecretSlots,
) -> Result<(usize, usize), MigrationError> {
    let Some(mut j) = load_revocations(dir)? else {
        return Ok((0, 0));
    };
    let mut done = 0usize;
    let mut remaining = Vec::new();
    for entry in j.pending.drain(..) {
        let ok = slots.delete_slot(&entry.slot).is_ok()
            && matches!(slots.load_slot(&entry.slot), Ok(None));
        if ok {
            done += 1;
        } else {
            remaining.push(entry);
        }
    }
    j.pending = remaining;
    save_revocations(dir, &j)?;
    Ok((done, j.pending.len()))
}

/// Persist a forget request durably, then delete the secret and verify it is
/// gone. Returns `Ok(true)` only after the slot is verified inaccessible.
pub fn request_revocation(
    dir: &Path,
    slots: &dyn SecretSlots,
    rec: &ProfileRecord,
) -> Result<bool, MigrationError> {
    append_revocation(
        dir,
        RevocationEntry {
            profile_id: rec.id.clone(),
            slot: rec.trust_ref.slot.clone(),
            slot_version: rec.trust_ref.version,
        },
        slots,
    )?;
    let deleted = slots.delete_slot(&rec.trust_ref.slot).is_ok();
    let absent = matches!(slots.load_slot(&rec.trust_ref.slot), Ok(None));
    if !deleted || !absent {
        return Ok(false);
    }
    let mut j = load_revocations(dir)?.unwrap_or_default();
    j.pending.retain(|e| e.slot != rec.trust_ref.slot);
    save_revocations(dir, &j)?;
    Ok(true)
}

/// Create a new pair profile durably and write its slot container with readback.
pub fn create_profile_durable(
    dir: &Path,
    slots: &dyn SecretSlots,
    role: PartnerRole,
    alias: Option<&str>,
    audio: PairAudio,
    bundle: &[u8],
) -> Result<ProfileRecord, MigrationError> {
    let path = dir.join("profiles.json");
    let mut catalog = match load_catalog(&path).map_err(MigrationError::CatalogLoad)? {
        CatalogLoad::Missing => ProfileCatalog::default(),
        CatalogLoad::Current(c) => c,
    };
    audio
        .validate()
        .map_err(|_| MigrationError::Catalog(ProfileError::InvalidSettings))?;
    let alias = match alias {
        Some(a) => a.to_string(),
        None => catalog.free_alias(&neutral_alias(role, catalog.profiles.len() + 1)),
    };
    let slot_seed = bm_profiles::new_profile_id().map_err(MigrationError::Catalog)?;
    let trust = TrustRef::new_for(&slot_seed);
    let container = SlotContainer::encode(&trust.slot, trust.version, bundle)
        .map_err(MigrationError::Catalog)?;
    slots
        .save_slot(&trust.slot, &container)
        .map_err(MigrationError::Storage)?;
    let stored = slots
        .load_slot(&trust.slot)
        .map_err(MigrationError::Storage)?
        .ok_or(MigrationError::Storage(SlotError::Corrupt))?;
    let decoded = SlotContainer::decode(&stored, &trust.slot, trust.version)
        .map_err(|_| MigrationError::SlotMismatch)?;
    if decoded.payload.as_slice() != bundle {
        return Err(MigrationError::SlotMismatch);
    }
    let rec = catalog
        .add(&alias, role, trust)
        .map_err(MigrationError::Catalog)?;
    catalog
        .update_params(
            &rec.id,
            rec.record_revision,
            audio.gain,
            audio.volume,
            audio.profile,
            None,
        )
        .map_err(MigrationError::Catalog)?;
    catalog.select(&rec.id).map_err(MigrationError::Catalog)?;
    save_catalog(&path, &catalog).map_err(MigrationError::Catalog)?;
    // Verify readback.
    match load_catalog(&path).map_err(MigrationError::CatalogLoad)? {
        CatalogLoad::Current(c)
            if c.get(&rec.id).is_some() && c.selected.as_deref() == Some(rec.id.as_str()) => {}
        _ => return Err(MigrationError::Corrupt),
    }
    Ok(catalog.get(&rec.id).cloned().unwrap())
}

/// Migrate the P0/P1 single trust slot and global preferences into one P2
/// profile. Safe to call on every start; idempotent and interruption-tolerant.
pub fn migrate_legacy_pair(
    dir: &Path,
    slots: &dyn SecretSlots,
    role: PartnerRole,
    legacy_audio: Option<PairAudio>,
    validate_bundle: &dyn Fn(&[u8]) -> LegacyBundle,
) -> Result<MigrationOutcome, MigrationError> {
    let catalog_path = dir.join("profiles.json");
    let journal_path = dir.join(MIGRATION_FILE);
    // First finish pending revocations; a deleted pair must not return.
    let _ = complete_revocations(dir, slots)?;
    let catalog_exists = catalog_path
        .try_exists()
        .map_err(|_| MigrationError::Corrupt)?;
    let existing_journal = load_journal(&journal_path)?;
    if catalog_exists {
        // Never overwrite corrupt/future catalogs; validate read-only.
        match load_catalog(&catalog_path).map_err(MigrationError::CatalogLoad)? {
            CatalogLoad::Current(c) => {
                if let Some(j) = existing_journal
                    && (j.stage == MigrationStage::LegacyCleanupPending
                        || (j.legacy_present && j.stage != MigrationStage::Complete))
                {
                    // Resume only legacy cleanup after publication.
                    if slots.delete_legacy().is_ok() {
                        let mut done = j;
                        done.stage = MigrationStage::Complete;
                        let _ = save_journal(&journal_path, &done);
                    }
                }
                let _ = c;
                return Ok(MigrationOutcome::Existing);
            }
            CatalogLoad::Missing => {}
        }
    }
    let legacy = match slots.load_legacy() {
        Ok(v) => v,
        Err(e) => {
            // Unavailable storage keeps the source untouched, retry possible.
            return Err(MigrationError::Storage(e));
        }
    };
    if existing_journal.is_none() && legacy.is_none() {
        return Ok(MigrationOutcome::Noop);
    }
    let mut journal = match existing_journal {
        Some(j) if j.stage != MigrationStage::Complete => j,
        Some(j) if j.stage == MigrationStage::Complete => {
            return Ok(MigrationOutcome::Existing);
        }
        _ => {
            // Validate the legacy source without modifying it.
            let Some(bundle_bytes) = legacy.as_ref() else {
                return Ok(MigrationOutcome::Noop);
            };
            match validate_bundle(bundle_bytes) {
                LegacyBundle::NeedsConfirm => return Ok(MigrationOutcome::LegacyNeedsConfirm),
                LegacyBundle::Corrupt => return Err(MigrationError::LegacyCorrupt),
                LegacyBundle::Unsupported => return Err(MigrationError::LegacyUnsupported),
                LegacyBundle::Valid(_) => {}
            }
            let id = bm_profiles::new_profile_id().map_err(MigrationError::Catalog)?;
            let trust = TrustRef::new_for(&id);
            let j = MigrationJournal {
                schema: MIGRATION_SCHEMA,
                stage: MigrationStage::Prepared,
                profile_id: id,
                slot: trust.slot,
                slot_version: trust.version,
                legacy_present: legacy.is_some(),
            };
            // Commit intent and durable ID before touching any slot/catalog.
            save_journal(&journal_path, &j)?;
            j
        }
    };
    // Read/validate the legacy source for required bundle material.
    let bundle = match validate_bundle(legacy.as_deref().map(|v| v.as_slice()).unwrap_or(&[])) {
        LegacyBundle::Valid(b) => b,
        LegacyBundle::NeedsConfirm => return Ok(MigrationOutcome::LegacyNeedsConfirm),
        // If the source was already cleaned after catalog publication, slot is
        // the authoritative copy; recover only if verified below.
        LegacyBundle::Corrupt | LegacyBundle::Unsupported => {
            // Try existing new slot; if valid, continue cleanup; else fail.
            let existing = slots
                .load_slot(&journal.slot)
                .map_err(MigrationError::Storage)?;
            match existing {
                Some(bytes)
                    if SlotContainer::decode(&bytes, &journal.slot, journal.slot_version)
                        .is_ok() =>
                {
                    Zeroizing::new(Vec::new())
                }
                _ => return Err(MigrationError::LegacyCorrupt),
            }
        }
    };
    let container = SlotContainer::encode(&journal.slot, journal.slot_version, &bundle)
        .map_err(MigrationError::Catalog)?;
    // Prepare/verify slot by reading back. If a slot already exists it must be
    // the exact container from this journal; never silently overwrite mismatch.
    let existing = slots
        .load_slot(&journal.slot)
        .map_err(MigrationError::Storage)?;
    if let Some(old) = existing {
        let ok = SlotContainer::decode(&old, &journal.slot, journal.slot_version)
            .map(|c| bundle.is_empty() || c.payload.as_slice() == bundle.as_slice())
            .unwrap_or(false);
        if !ok {
            return Err(MigrationError::SlotMismatch);
        }
    } else {
        if bundle.is_empty() {
            return Err(MigrationError::LegacyCorrupt);
        }
        slots
            .save_slot(&journal.slot, &container)
            .map_err(MigrationError::Storage)?;
    }
    let readback = slots
        .load_slot(&journal.slot)
        .map_err(MigrationError::Storage)?
        .ok_or(MigrationError::Storage(SlotError::Corrupt))?;
    let decoded = SlotContainer::decode(&readback, &journal.slot, journal.slot_version)
        .map_err(|_| MigrationError::SlotMismatch)?;
    if !bundle.is_empty() && decoded.payload.as_slice() != bundle.as_slice() {
        return Err(MigrationError::SlotMismatch);
    }
    if journal.stage == MigrationStage::Prepared {
        journal.stage = MigrationStage::SlotWritten;
        save_journal(&journal_path, &journal)?;
    }
    // Publish catalog with the same ID/trust ref; global prefs stay separate.
    if !catalog_exists {
        let mut catalog = ProfileCatalog::default();
        let alias = catalog.free_alias(&neutral_alias(role, 1));
        let audio = legacy_audio.unwrap_or_default();
        audio
            .validate()
            .map_err(|_| MigrationError::Catalog(ProfileError::InvalidSettings))?;
        let trust = TrustRef {
            slot: journal.slot.clone(),
            version: journal.slot_version,
        };
        // add() generates its own random ID; insert the intended journal ID
        // deterministically by building the catalog through a direct record.
        let rec = ProfileRecord {
            id: journal.profile_id.clone(),
            record_revision: 1,
            alias: alias.clone(),
            partner_role: role,
            trust_ref: trust.clone(),
            last_transport: None,
            gain_db: audio.gain,
            volume_pct: audio.volume,
            buffer_preset: audio.profile,
            last_used_order: 1,
        };
        rec.validate().map_err(MigrationError::Catalog)?;
        catalog.next_order = 2;
        catalog.profiles.push(rec);
        catalog.selected = Some(journal.profile_id.clone());
        catalog.validate().map_err(MigrationError::Catalog)?;
        save_catalog(&catalog_path, &catalog).map_err(MigrationError::Catalog)?;
        match load_catalog(&catalog_path).map_err(MigrationError::CatalogLoad)? {
            CatalogLoad::Current(c)
                if c.get(&journal.profile_id).is_some()
                    && c.selected.as_deref() == Some(journal.profile_id.as_str()) => {}
            _ => return Err(MigrationError::Corrupt),
        }
    }
    journal.stage = MigrationStage::CatalogPublished;
    save_journal(&journal_path, &journal)?;
    // Only after the new generation is verified, delete the old slot.
    if journal.legacy_present {
        if slots.delete_legacy().is_ok() && matches!(slots.load_legacy(), Ok(None)) {
            journal.stage = MigrationStage::Complete;
            save_journal(&journal_path, &journal)?;
            return Ok(MigrationOutcome::Migrated {
                profile_id: journal.profile_id,
            });
        }
        journal.stage = MigrationStage::LegacyCleanupPending;
        save_journal(&journal_path, &journal)?;
        return Ok(MigrationOutcome::LegacyCleanupPending {
            profile_id: journal.profile_id,
        });
    }
    journal.stage = MigrationStage::Complete;
    save_journal(&journal_path, &journal)?;
    Ok(MigrationOutcome::Migrated {
        profile_id: journal.profile_id,
    })
}

/// Mark a profile record as revoked in the catalog before touching its slot.
pub fn revoke_profile_durable(
    dir: &Path,
    slots: &dyn SecretSlots,
    id: &str,
) -> Result<(ProfileRecord, bool), MigrationError> {
    let path = dir.join("profiles.json");
    let watch = load_catalog(&path).map_err(MigrationError::CatalogLoad)?;
    let CatalogLoad::Current(mut catalog) = watch else {
        return Err(MigrationError::Catalog(ProfileError::UnknownProfile));
    };
    let rec = catalog
        .get(id)
        .cloned()
        .ok_or(MigrationError::Catalog(ProfileError::UnknownProfile))?;
    append_revocation(
        dir,
        RevocationEntry {
            profile_id: rec.id.clone(),
            slot: rec.trust_ref.slot.clone(),
            slot_version: rec.trust_ref.version,
        },
        slots,
    )?;
    let removed = catalog.remove(id).map_err(MigrationError::Catalog)?;
    save_catalog(&path, &catalog).map_err(MigrationError::Catalog)?;
    let deleted = slots.delete_slot(&rec.trust_ref.slot).is_ok()
        && matches!(slots.load_slot(&rec.trust_ref.slot), Ok(None));
    let mut j = load_revocations(dir)?.unwrap_or_default();
    if deleted {
        j.pending.retain(|e| e.slot != rec.trust_ref.slot);
        save_revocations(dir, &j)?;
    }
    Ok((removed, deleted))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;
    use std::sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    };

    #[derive(Default)]
    struct FakeSlots {
        slots: Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
        legacy: Mutex<Option<Vec<u8>>>,
        fail_save: Mutex<Option<String>>,
        fail_save_once: AtomicBool,
        fail_delete: Mutex<Option<String>>,
        fail_legacy_delete: AtomicBool,
        save_calls: AtomicU64,
        unavailable: AtomicBool,
    }
    impl SecretSlots for FakeSlots {
        fn load_slot(&self, slot: &str) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError> {
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            Ok(self
                .slots
                .lock()
                .unwrap()
                .get(slot)
                .cloned()
                .map(Zeroizing::new))
        }
        fn save_slot(&self, slot: &str, data: &[u8]) -> Result<(), SlotError> {
            self.save_calls.fetch_add(1, Ordering::SeqCst);
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            if self.fail_save.lock().unwrap().as_deref() == Some(slot)
                || self.fail_save_once.swap(false, Ordering::SeqCst)
            {
                return Err(SlotError::Unavailable);
            }
            if data.len() > bm_profiles::MAX_SLOT_CONTAINER {
                return Err(SlotError::TooLarge);
            }
            self.slots
                .lock()
                .unwrap()
                .insert(slot.to_string(), data.to_vec());
            Ok(())
        }
        fn delete_slot(&self, slot: &str) -> Result<(), SlotError> {
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            if self.fail_delete.lock().unwrap().as_deref() == Some(slot) {
                return Err(SlotError::Unavailable);
            }
            self.slots.lock().unwrap().remove(slot);
            Ok(())
        }
        fn load_legacy(&self) -> Result<Option<Zeroizing<Vec<u8>>>, SlotError> {
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            Ok(self.legacy.lock().unwrap().clone().map(Zeroizing::new))
        }
        fn delete_legacy(&self) -> Result<(), SlotError> {
            if self.unavailable.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            if self.fail_legacy_delete.load(Ordering::SeqCst) {
                return Err(SlotError::Unavailable);
            }
            *self.legacy.lock().unwrap() = None;
            Ok(())
        }
    }
    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "briskmic-mig-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    fn valid(_b: &[u8]) -> LegacyBundle {
        LegacyBundle::Valid(Zeroizing::new(b"BMTRST1 valid bundle".to_vec()))
    }

    #[test]
    fn clean_install_creates_no_fake_pair() {
        let d = dir("clean");
        let s = FakeSlots::default();
        assert_eq!(
            migrate_legacy_pair(&d, &s, PartnerRole::Phone, None, &valid).unwrap(),
            MigrationOutcome::Noop
        );
        assert!(!d.join("profiles.json").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn migrates_p1_pair_preserves_audio_and_is_idempotent() {
        let d = dir("p1");
        let s = FakeSlots::default();
        *s.legacy.lock().unwrap() = Some(b"legacy".to_vec());
        let audio = PairAudio {
            gain: 6,
            volume: 70,
            profile: 1,
        };
        let out = migrate_legacy_pair(&d, &s, PartnerRole::Phone, Some(audio), &valid).unwrap();
        let id = match out {
            MigrationOutcome::Migrated { profile_id } => profile_id,
            other => panic!("{other:?}"),
        };
        let cat = match load_catalog(&d.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        let rec = cat.get(&id).unwrap();
        assert_eq!(cat.selected.as_deref(), Some(id.as_str()));
        assert_eq!((rec.gain_db, rec.volume_pct, rec.buffer_preset), (6, 70, 1));
        assert_eq!(s.load_legacy().unwrap(), None);
        let slot = s.load_slot(&rec.trust_ref.slot).unwrap().unwrap();
        assert_eq!(
            SlotContainer::decode(&slot, &rec.trust_ref.slot, rec.trust_ref.version)
                .unwrap()
                .payload
                .as_slice(),
            b"BMTRST1 valid bundle"
        );
        // Second run no duplicate and same ID.
        let again = migrate_legacy_pair(&d, &s, PartnerRole::Phone, Some(audio), &valid).unwrap();
        assert_eq!(again, MigrationOutcome::Existing);
        let cat2 = match load_catalog(&d.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        assert_eq!(cat2.profiles.len(), 1);
        assert_eq!(cat2.profiles[0].id, id);
        // 16-byte legacy unpinned secret is not accepted silently.
        let d2 = dir("legacy16");
        let s2 = FakeSlots::default();
        *s2.legacy.lock().unwrap() = Some(vec![1; 16]);
        assert_eq!(
            migrate_legacy_pair(&d2, &s2, PartnerRole::Phone, None, &|_| {
                LegacyBundle::NeedsConfirm
            })
            .unwrap(),
            MigrationOutcome::LegacyNeedsConfirm
        );
        assert!(s2.load_slot("pair2-any-v1").unwrap().is_none());
        assert!(s2.load_legacy().unwrap().is_some());
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }

    #[test]
    fn interruption_and_write_failures_never_lose_or_duplicate_the_pair() {
        let d = dir("interrupt");
        let s = FakeSlots::default();
        *s.legacy.lock().unwrap() = Some(b"legacy".to_vec());
        let jpath = d.join(MIGRATION_FILE);
        s.fail_save_once.store(true, Ordering::SeqCst);
        let e = migrate_legacy_pair(&d, &s, PartnerRole::Phone, None, &valid);
        assert!(e.is_err());
        assert!(jpath.exists());
        // Source still present, catalog absent, journal ID/slot retained.
        assert!(s.load_legacy().unwrap().is_some());
        assert!(!d.join("profiles.json").exists());
        let j = load_journal(&jpath).unwrap().unwrap();
        let original_id = j.profile_id.clone();
        let original_slot = j.slot.clone();
        let out = migrate_legacy_pair(&d, &s, PartnerRole::Phone, None, &valid).unwrap();
        let id = match out {
            MigrationOutcome::Migrated { profile_id } => profile_id,
            other => panic!("{other:?}"),
        };
        assert_eq!(id, original_id);
        let cat = match load_catalog(&d.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        assert_eq!(cat.profiles.len(), 1);
        assert_eq!(cat.profiles[0].trust_ref.slot, original_slot);
        // Crash after catalog publication with legacy delete failure: mark
        // pending, do not reimport, then cleanup on next run.
        let d3 = dir("cleanup");
        let s3 = FakeSlots::default();
        *s3.legacy.lock().unwrap() = Some(b"legacy".to_vec());
        s3.fail_legacy_delete.store(true, Ordering::SeqCst);
        let out = migrate_legacy_pair(&d3, &s3, PartnerRole::Phone, None, &valid).unwrap();
        assert!(matches!(out, MigrationOutcome::LegacyCleanupPending { .. }));
        let j = load_journal(&d3.join(MIGRATION_FILE)).unwrap().unwrap();
        assert_eq!(j.stage, MigrationStage::LegacyCleanupPending);
        let id3 = j.profile_id;
        s3.fail_legacy_delete.store(false, Ordering::SeqCst);
        let out = migrate_legacy_pair(&d3, &s3, PartnerRole::Phone, None, &valid).unwrap();
        assert_eq!(out, MigrationOutcome::Existing);
        let cat3 = match load_catalog(&d3.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        assert_eq!(cat3.profiles.len(), 1);
        assert_eq!(cat3.profiles[0].id, id3);
        assert_eq!(s3.load_legacy().unwrap(), None);
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d3);
    }

    #[test]
    fn corrupt_future_sources_are_not_overwritten_and_slots_resist_swaps() {
        let d = dir("future");
        let s = FakeSlots::default();
        let future = br#"{"schema":9,"profiles":[]}"#;
        fs::write(d.join("profiles.json"), future).unwrap();
        *s.legacy.lock().unwrap() = Some(b"legacy".to_vec());
        let err = migrate_legacy_pair(&d, &s, PartnerRole::Phone, None, &valid).unwrap_err();
        assert_eq!(
            err,
            MigrationError::CatalogLoad(CatalogLoadError::FutureSchema(9))
        );
        assert_eq!(fs::read(d.join("profiles.json")).unwrap(), future);
        assert!(s.load_legacy().unwrap().is_some());
        // Slot container catches swapped slots.
        let a = SlotContainer::encode("pair2-aaaa-v1", 1, b"secret-a").unwrap();
        let b = SlotContainer::encode("pair2-bbbb-v1", 1, b"secret-b").unwrap();
        assert!(SlotContainer::decode(&b, "pair2-aaaa-v1", 1).is_err());
        assert!(SlotContainer::decode(&a, "pair2-bbbb-v1", 1).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn revoke_is_durable_retries_delete_and_never_resurrects() {
        let d = dir("revoke");
        let s = FakeSlots::default();
        let rec = create_profile_durable(
            &d,
            &s,
            PartnerRole::Phone,
            Some("Дом"),
            PairAudio::default(),
            b"bundle",
        )
        .unwrap();
        let slot = rec.trust_ref.slot.clone();
        // Deleting slot fails, but durable revocation mark and catalog removal
        // already happened; caller sees false, retry succeeds.
        *s.fail_delete.lock().unwrap() = Some(slot.clone());
        let (removed, deleted) = revoke_profile_durable(&d, &s, &rec.id).unwrap();
        assert_eq!(removed.id, rec.id);
        assert!(!deleted);
        assert!(load_revocations(&d).unwrap().unwrap().pending.len() == 1);
        let cat = match load_catalog(&d.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        assert!(cat.get(&rec.id).is_none());
        *s.fail_delete.lock().unwrap() = None;
        let (done, pending) = complete_revocations(&d, &s).unwrap();
        assert_eq!((done, pending), (1, 0));
        assert!(s.load_slot(&slot).unwrap().is_none());
        // Old legacy import cannot bring the revoked pair back because catalog
        // exists and is non-empty; migration returns Existing.
        *s.legacy.lock().unwrap() = Some(b"legacy".to_vec());
        assert_eq!(
            migrate_legacy_pair(&d, &s, PartnerRole::Phone, None, &valid).unwrap(),
            MigrationOutcome::Existing
        );
        let cat = match load_catalog(&d.join("profiles.json")).unwrap() {
            CatalogLoad::Current(c) => c,
            _ => panic!(),
        };
        assert!(cat.get(&rec.id).is_none());
        let _ = fs::remove_dir_all(&d);
    }
}

//! Local trusted-pair catalog, alias rules and slot-bound trust containers.
//! No network IDs, aliases, addresses or secrets leak into other layers: the
//! catalog is a local file; trust slots are opaque to the UI.
use bm_domain::{SUMMARY_MAX_US, TransportKind};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

pub const MAX_PROFILES: usize = 16;
pub const MAX_ALIAS_CHARS: usize = 48;
pub const MAX_ALIAS_BYTES: usize = 192;
pub const CATALOG_SCHEMA: u32 = 1;
pub const MAX_TRUST_BUNDLE: usize = 8192;
pub const MAX_SLOT_CONTAINER: usize = 8448;
pub const MAX_SLOT_HEX: usize = MAX_SLOT_CONTAINER * 2;
pub const MAX_SLOT_BASE64: usize = MAX_SLOT_CONTAINER.div_ceil(3) * 4;
const CONTAINER_MAGIC: &[u8; 8] = b"BMSLOT2\0";
const CONTAINER_VERSION: u16 = 1;
const CONTAINER_HEADER: usize = 8 + 2 + 2 + 2 + 8; // magic/version/slot_len/payload_len/generation
const CONTAINER_CHECK: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustRef {
    pub slot: String,
    pub version: u64,
}
impl TrustRef {
    pub fn new_for(id: &str) -> Self {
        Self {
            slot: format!("pair2-{id}-v1"),
            version: 1,
        }
    }
    pub fn next_generation(&self) -> Self {
        let v = self.version.saturating_add(1).max(2);
        // Replace only the trailing version suffix; the ID stays random/local.
        let base = self
            .slot
            .rsplit_once("-v")
            .map(|(b, _)| b)
            .unwrap_or(&self.slot);
        Self {
            slot: format!("{base}-v{v}"),
            version: v,
        }
    }
    pub fn validate(&self) -> Result<(), ProfileError> {
        if !(1..=64).contains(&self.slot.len())
            || !self
                .slot
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
            || self.version == 0
        {
            return Err(ProfileError::InvalidTrustRef);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartnerRole {
    Pc,
    Phone,
}
impl PartnerRole {
    pub fn opposite(local_is_pc: bool) -> Self {
        if local_is_pc { Self::Phone } else { Self::Pc }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileRecord {
    pub id: String,
    pub record_revision: u64,
    pub alias: String,
    pub partner_role: PartnerRole,
    pub trust_ref: TrustRef,
    pub last_transport: Option<TransportKind>,
    pub gain_db: i32,
    pub volume_pct: i32,
    pub buffer_preset: i32,
    pub last_used_order: u64,
}
impl ProfileRecord {
    pub fn validate(&self) -> Result<(), ProfileError> {
        validate_profile_id(&self.id)?;
        if self.record_revision == 0 {
            return Err(ProfileError::InvalidRevision);
        }
        validate_alias(&self.alias)?;
        self.trust_ref.validate()?;
        if !(-12..=24).contains(&self.gain_db)
            || !(0..=100).contains(&self.volume_pct)
            || !(1..=3).contains(&self.buffer_preset)
        {
            return Err(ProfileError::InvalidSettings);
        }
        if self.last_used_order == 0 {
            return Err(ProfileError::InvalidOrder);
        }
        Ok(())
    }
    pub fn settings(&self) -> bm_domain::Settings {
        bm_domain::Settings {
            gain: self.gain_db,
            volume: self.volume_pct,
            profile: self.buffer_preset,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileCatalog {
    pub schema: u32,
    pub next_order: u64,
    pub selected: Option<String>,
    pub profiles: Vec<ProfileRecord>,
}
impl Default for ProfileCatalog {
    fn default() -> Self {
        Self {
            schema: CATALOG_SCHEMA,
            next_order: 1,
            selected: None,
            profiles: Vec::new(),
        }
    }
}
impl ProfileCatalog {
    pub fn validate(&self) -> Result<(), ProfileError> {
        if self.schema != CATALOG_SCHEMA {
            return Err(ProfileError::UnsupportedSchema(self.schema as u64));
        }
        if self.profiles.len() > MAX_PROFILES {
            return Err(ProfileError::Limit);
        }
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut max_order = 0u64;
        for p in &self.profiles {
            p.validate()?;
            if !ids.insert(p.id.clone()) {
                return Err(ProfileError::DuplicateId);
            }
            let norm = normalize_alias(&p.alias);
            if !names.insert(norm) {
                return Err(ProfileError::DuplicateAlias);
            }
            max_order = max_order.max(p.last_used_order);
        }
        if self.next_order <= max_order {
            return Err(ProfileError::InvalidOrder);
        }
        if let Some(sel) = &self.selected
            && !ids.contains(sel)
        {
            return Err(ProfileError::UnknownProfile);
        }
        Ok(())
    }
    pub fn selected(&self) -> Option<&ProfileRecord> {
        self.selected
            .as_ref()
            .and_then(|id| self.profiles.iter().find(|p| &p.id == id))
    }
    pub fn get(&self, id: &str) -> Option<&ProfileRecord> {
        self.profiles.iter().find(|p| p.id == id)
    }
    pub fn free_alias(&self, base: &str) -> String {
        let base = validate_alias(base).unwrap_or_else(|_| "Android".into());
        for n in 1..=9999u32 {
            let candidate = if n == 1 {
                base.clone()
            } else {
                format!("{base} {n}")
            };
            if validate_alias(&candidate).is_ok()
                && !self
                    .profiles
                    .iter()
                    .any(|p| normalize_alias(&p.alias) == normalize_alias(&candidate))
            {
                return candidate;
            }
        }
        let mut fallback = base;
        while fallback.chars().count() > 1 {
            fallback.pop();
            if !self
                .profiles
                .iter()
                .any(|p| normalize_alias(&p.alias) == normalize_alias(&fallback))
            {
                return fallback;
            }
        }
        "Device".into()
    }
    pub fn add(
        &mut self,
        alias: &str,
        partner_role: PartnerRole,
        trust_ref: TrustRef,
    ) -> Result<ProfileRecord, ProfileError> {
        self.validate()?;
        if self.profiles.len() >= MAX_PROFILES {
            return Err(ProfileError::Limit);
        }
        let alias = validate_alias(alias)?;
        self.ensure_unique_alias(&alias, None)?;
        trust_ref.validate()?;
        let id = new_profile_id()?;
        let order = self.next_order.max(1);
        self.next_order = order.saturating_add(1);
        let rec = ProfileRecord {
            id,
            record_revision: 1,
            alias,
            partner_role,
            trust_ref,
            last_transport: None,
            gain_db: 0,
            volume_pct: 80,
            buffer_preset: 1,
            last_used_order: order,
        };
        rec.validate()?;
        self.profiles.push(rec.clone());
        Ok(rec)
    }
    fn ensure_unique_alias(&self, alias: &str, except: Option<&str>) -> Result<(), ProfileError> {
        let norm = normalize_alias(alias);
        if self
            .profiles
            .iter()
            .any(|p| except != Some(p.id.as_str()) && normalize_alias(&p.alias) == norm)
        {
            return Err(ProfileError::DuplicateAlias);
        }
        Ok(())
    }
    pub fn rename(
        &mut self,
        id: &str,
        alias: &str,
        expected_revision: u64,
    ) -> Result<ProfileRecord, ProfileError> {
        let alias = validate_alias(alias)?;
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        if self.profiles[idx].record_revision != expected_revision {
            return Err(ProfileError::RevisionConflict);
        }
        self.ensure_unique_alias(&alias, Some(id))?;
        let rec = &mut self.profiles[idx];
        rec.alias = alias;
        rec.record_revision = rec
            .record_revision
            .checked_add(1)
            .ok_or(ProfileError::InvalidRevision)?;
        rec.validate()?;
        Ok(rec.clone())
    }
    pub fn update_params(
        &mut self,
        id: &str,
        expected_revision: u64,
        gain_db: i32,
        volume_pct: i32,
        buffer_preset: i32,
        transport: Option<TransportKind>,
    ) -> Result<ProfileRecord, ProfileError> {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        if self.profiles[idx].record_revision != expected_revision {
            return Err(ProfileError::RevisionConflict);
        }
        let mut next = self.profiles[idx].clone();
        next.gain_db = gain_db;
        next.volume_pct = volume_pct;
        next.buffer_preset = buffer_preset;
        if transport.is_some() {
            next.last_transport = transport;
        }
        if next.record_revision == u64::MAX {
            return Err(ProfileError::InvalidRevision);
        }
        next.record_revision += 1;
        next.validate()?;
        self.profiles[idx] = next.clone();
        Ok(next)
    }
    pub fn update_setting(
        &mut self,
        id: &str,
        expected_revision: u64,
        which: i64,
        value: i64,
    ) -> Result<ProfileRecord, ProfileError> {
        let p = self.get(id).ok_or(ProfileError::UnknownProfile)?;
        if p.record_revision != expected_revision {
            return Err(ProfileError::RevisionConflict);
        }
        let (g, v, preset): (i64, i64, i64) = match which {
            1 => (value, p.volume_pct as i64, p.buffer_preset as i64),
            2 => (p.gain_db as i64, value, p.buffer_preset as i64),
            3 => (p.gain_db as i64, p.volume_pct as i64, value),
            _ => return Err(ProfileError::InvalidSettings),
        };
        if !(-12..=24).contains(&g) || !(0..=100).contains(&v) || !(1..=3).contains(&preset) {
            return Err(ProfileError::InvalidSettings);
        }
        self.update_params(
            id,
            expected_revision,
            g as i32,
            v as i32,
            preset as i32,
            None,
        )
    }
    pub fn set_last_transport(
        &mut self,
        id: &str,
        expected_revision: u64,
        kind: TransportKind,
    ) -> Result<ProfileRecord, ProfileError> {
        let p = self.get(id).ok_or(ProfileError::UnknownProfile)?;
        self.update_params(
            id,
            expected_revision,
            p.gain_db,
            p.volume_pct,
            p.buffer_preset,
            Some(kind),
        )
    }
    pub fn select(&mut self, id: &str) -> Result<&ProfileRecord, ProfileError> {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        self.selected = Some(id.to_string());
        let order = self.next_order.max(1);
        self.next_order = order.saturating_add(1);
        let rec = &mut self.profiles[idx];
        rec.last_used_order = order;
        Ok(rec)
    }
    pub fn clear_selection(&mut self) {
        self.selected = None;
    }
    pub fn mark_used(&mut self, id: &str) -> Result<u64, ProfileError> {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        let order = self.next_order.max(1);
        self.next_order = order.saturating_add(1);
        self.profiles[idx].last_used_order = order;
        self.profiles[idx].record_revision = self.profiles[idx]
            .record_revision
            .checked_add(1)
            .ok_or(ProfileError::InvalidRevision)?;
        Ok(order)
    }
    pub fn replace_trust(
        &mut self,
        id: &str,
        expected_revision: u64,
    ) -> Result<ProfileRecord, ProfileError> {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        if self.profiles[idx].record_revision != expected_revision {
            return Err(ProfileError::RevisionConflict);
        }
        let mut next = self.profiles[idx].clone();
        next.trust_ref = next.trust_ref.next_generation();
        next.record_revision = next
            .record_revision
            .checked_add(1)
            .ok_or(ProfileError::InvalidRevision)?;
        // A new identity starts with safe audio defaults.
        next.gain_db = 0;
        next.volume_pct = 80;
        next.buffer_preset = 1;
        next.validate()?;
        self.profiles[idx] = next.clone();
        Ok(next)
    }
    pub fn remove(&mut self, id: &str) -> Result<ProfileRecord, ProfileError> {
        let idx = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or(ProfileError::UnknownProfile)?;
        let rec = self.profiles.remove(idx);
        if self.selected.as_deref() == Some(id) {
            self.selected = None;
        }
        Ok(rec)
    }
    pub fn sorted_for_list(&self) -> Vec<&ProfileRecord> {
        let mut out: Vec<_> = self.profiles.iter().collect();
        out.sort_by(|a, b| {
            b.last_used_order
                .cmp(&a.last_used_order)
                .then(a.id.cmp(&b.id))
        });
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    Limit,
    InvalidAlias(&'static str),
    DuplicateAlias,
    DuplicateId,
    InvalidId,
    InvalidRevision,
    InvalidSettings,
    InvalidOrder,
    InvalidTrustRef,
    RevisionConflict,
    UnknownProfile,
    UnsupportedSchema(u64),
    Corrupt,
    Busy,
    Io(String),
}
impl ProfileError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Limit => "pair.limit",
            Self::InvalidAlias(_) => "pair.alias_invalid",
            Self::DuplicateAlias => "pair.alias_duplicate",
            Self::DuplicateId => "pair.corrupt",
            Self::InvalidId => "pair.corrupt",
            Self::InvalidRevision => "pair.corrupt",
            Self::InvalidSettings => "settings.invalid",
            Self::InvalidOrder | Self::UnknownProfile => "pair.unknown",
            Self::InvalidTrustRef => "pair.corrupt",
            Self::RevisionConflict => "pair.revision_conflict",
            Self::UnsupportedSchema(_) => "pair.future_schema",
            Self::Corrupt => "pair.corrupt",
            Self::Busy => "link.busy",
            Self::Io(_) => "storage.unavailable",
        }
    }
}
impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for ProfileError {}
impl From<std::io::Error> for ProfileError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

pub fn new_profile_id() -> Result<String, ProfileError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| ProfileError::Corrupt)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
pub fn validate_profile_id(id: &str) -> Result<(), ProfileError> {
    if id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(ProfileError::InvalidId);
    }
    Ok(())
}

pub fn validate_alias(raw: &str) -> Result<String, ProfileError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProfileError::InvalidAlias("empty"));
    }
    if trimmed.chars().count() > MAX_ALIAS_CHARS {
        return Err(ProfileError::InvalidAlias("too_long"));
    }
    if trimmed.len() > MAX_ALIAS_BYTES {
        return Err(ProfileError::InvalidAlias("too_long"));
    }
    let mut visible = false;
    for c in trimmed.chars() {
        if c.is_control()
            || matches!(c,
                '\u{00AD}' | '\u{061C}' | '\u{200B}' | '\u{200C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2069}' | '\u{FEFF}' | '\u{2028}' | '\u{2029}')
        {
            return Err(ProfileError::InvalidAlias("control"));
        }
        if !c.is_whitespace() {
            visible = true;
        }
    }
    if !visible {
        return Err(ProfileError::InvalidAlias("invisible"));
    }
    Ok(trimmed.to_string())
}
pub fn normalize_alias(alias: &str) -> String {
    alias.trim().to_lowercase()
}
pub fn neutral_alias(partner: PartnerRole, index: usize) -> String {
    let name = match partner {
        PartnerRole::Phone => "Android",
        PartnerRole::Pc => "PC",
    };
    format!("{name} {}", index.max(1))
}

/// Local-shell catalog persistence. Loading never overwrites corrupt or future
/// files; saving uses a private temp file, fsync and atomic replacement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogLoad {
    Missing,
    Current(ProfileCatalog),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogLoadError {
    Corrupt,
    FutureSchema(u64),
    Invalid(ProfileError),
    Io(String),
}
impl CatalogLoadError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Corrupt => "pair.corrupt",
            Self::FutureSchema(_) => "pair.future_schema",
            Self::Invalid(e) => e.code(),
            Self::Io(_) => "storage.unavailable",
        }
    }
}

pub fn parse_catalog(bytes: &[u8]) -> Result<ProfileCatalog, CatalogLoadError> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err(CatalogLoadError::Corrupt);
    }
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| CatalogLoadError::Corrupt)?;
    let schema = value
        .as_object()
        .and_then(|o| o.get("schema"))
        .and_then(|v| v.as_u64())
        .ok_or(CatalogLoadError::Corrupt)?;
    if schema > CATALOG_SCHEMA as u64 {
        return Err(CatalogLoadError::FutureSchema(schema));
    }
    if schema != CATALOG_SCHEMA as u64 {
        return Err(CatalogLoadError::Corrupt);
    }
    let catalog: ProfileCatalog =
        serde_json::from_value(value).map_err(|_| CatalogLoadError::Corrupt)?;
    catalog.validate().map_err(CatalogLoadError::Invalid)?;
    Ok(catalog)
}

pub fn load_catalog(path: &Path) -> Result<CatalogLoad, CatalogLoadError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(CatalogLoad::Missing),
        Err(e) => return Err(CatalogLoadError::Io(e.to_string())),
    };
    parse_catalog(&bytes).map(CatalogLoad::Current)
}

pub fn atomic_write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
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
        replace_file(&tmp, path)?;
        sync_dir(parent);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn replace_file(tmp: &Path, dst: &Path) -> std::io::Result<()> {
    match fs::rename(tmp, dst) {
        Ok(()) => Ok(()),
        Err(_) if dst.exists() => {
            // Windows/POSIX fallback with a recoverable backup, never deleting
            // the old target before the new complete file exists.
            let backup = dst.with_extension(format!(
                "bak-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            fs::rename(dst, &backup)?;
            match fs::rename(tmp, dst) {
                Ok(()) => {
                    let _ = fs::remove_file(&backup);
                    Ok(())
                }
                Err(e) => {
                    let _ = fs::rename(&backup, dst);
                    Err(e)
                }
            }
        }
        Err(e) => Err(e),
    }
}
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(f) = fs::File::open(dir) {
        let _ = f.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

pub fn save_catalog(path: &Path, catalog: &ProfileCatalog) -> Result<(), ProfileError> {
    catalog.validate()?;
    let bytes = serde_json::to_vec_pretty(catalog).map_err(|_| ProfileError::Corrupt)?;
    atomic_write_private(path, &bytes).map_err(ProfileError::from)
}

/// Opaque slot-bound container around a `TrustBundle`. The platform encrypts
/// the container (DPAPI/Keystore/Secret Service); the container itself binds
/// bytes to the exact slot and generation, detects swapped/corrupt payloads and
/// enforces the payload/container limits before decoding.
pub struct SlotContainer {
    pub slot: String,
    pub version: u64,
    pub payload: Zeroizing<Vec<u8>>,
}
impl SlotContainer {
    pub fn encode(
        slot: &str,
        version: u64,
        payload: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, ProfileError> {
        let trust_ref = TrustRef {
            slot: slot.to_string(),
            version,
        };
        trust_ref.validate()?;
        if payload.is_empty() || payload.len() > MAX_TRUST_BUNDLE {
            return Err(ProfileError::Corrupt);
        }
        let total = CONTAINER_HEADER + slot.len() + payload.len() + CONTAINER_CHECK;
        if total > MAX_SLOT_CONTAINER {
            return Err(ProfileError::Corrupt);
        }
        let mut out = Zeroizing::new(Vec::with_capacity(total));
        out.extend_from_slice(CONTAINER_MAGIC);
        out.extend_from_slice(&CONTAINER_VERSION.to_be_bytes());
        out.extend_from_slice(&(slot.len() as u16).to_be_bytes());
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        out.extend_from_slice(&version.to_be_bytes());
        out.extend_from_slice(slot.as_bytes());
        out.extend_from_slice(payload);
        let tag = digest(&SHA256, &out);
        out.extend_from_slice(tag.as_ref());
        Ok(out)
    }
    pub fn decode(
        bytes: &[u8],
        expected_slot: &str,
        expected_version: u64,
    ) -> Result<Self, ProfileError> {
        if bytes.len() < CONTAINER_HEADER + 1 + CONTAINER_CHECK || bytes.len() > MAX_SLOT_CONTAINER
        {
            return Err(ProfileError::Corrupt);
        }
        if &bytes[..8] != CONTAINER_MAGIC {
            return Err(ProfileError::Corrupt);
        }
        let cver = u16::from_be_bytes([bytes[8], bytes[9]]);
        if cver != CONTAINER_VERSION {
            return Err(ProfileError::Corrupt);
        }
        let slot_len = u16::from_be_bytes([bytes[10], bytes[11]]) as usize;
        let payload_len = u16::from_be_bytes([bytes[12], bytes[13]]) as usize;
        let version = u64::from_be_bytes(bytes[14..22].try_into().unwrap());
        if slot_len == 0
            || payload_len == 0
            || payload_len > MAX_TRUST_BUNDLE
            || CONTAINER_HEADER + slot_len + payload_len + CONTAINER_CHECK != bytes.len()
        {
            return Err(ProfileError::Corrupt);
        }
        let body_end = bytes.len() - CONTAINER_CHECK;
        let expected_tag = digest(&SHA256, &bytes[..body_end]);
        if expected_tag.as_ref() != &bytes[body_end..] {
            return Err(ProfileError::Corrupt);
        }
        let slot = std::str::from_utf8(&bytes[CONTAINER_HEADER..CONTAINER_HEADER + slot_len])
            .map_err(|_| ProfileError::Corrupt)?;
        let trust_ref = TrustRef {
            slot: slot.to_string(),
            version,
        };
        trust_ref.validate()?;
        if slot != expected_slot || version != expected_version {
            return Err(ProfileError::Corrupt);
        }
        let payload = Zeroizing::new(bytes[CONTAINER_HEADER + slot_len..body_end].to_vec());
        Ok(Self {
            slot: slot.to_string(),
            version,
            payload,
        })
    }
}

/// Hex encoding/decoding for Secret Service-like text slots with explicit
/// byte limits checked before allocation/decoding.
pub fn encode_slot_hex(bytes: &[u8]) -> Result<String, ProfileError> {
    if bytes.len() > MAX_SLOT_CONTAINER {
        return Err(ProfileError::Corrupt);
    }
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    Ok(s)
}
pub fn decode_slot_hex(text: &str) -> Result<Zeroizing<Vec<u8>>, ProfileError> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_SLOT_HEX || !trimmed.len().is_multiple_of(2) {
        return Err(ProfileError::Corrupt);
    }
    let bytes = trimmed.as_bytes();
    let mut out = Zeroizing::new(Vec::with_capacity(bytes.len() / 2));
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_digit(pair[0]).ok_or(ProfileError::Corrupt)?;
        let lo = hex_digit(pair[1]).ok_or(ProfileError::Corrupt)?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}
fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Single owner of catalog persistence. The caller supplies verified slot
/// material; this store never loads all secrets to find a partner.
pub struct CatalogFile {
    path: PathBuf,
}
impl CatalogFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn load(&self) -> Result<CatalogLoad, CatalogLoadError> {
        load_catalog(&self.path)
    }
    pub fn save(&self, catalog: &ProfileCatalog) -> Result<(), ProfileError> {
        save_catalog(&self.path, catalog)
    }
}

pub fn summary_max_us_constant_matches_domain() -> bool {
    SUMMARY_MAX_US == 2_000_000
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "briskmic-prof-{name}-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir.join("profiles.json")
    }

    fn catalog_with(n: usize) -> ProfileCatalog {
        let mut c = ProfileCatalog::default();
        for i in 0..n {
            let id = new_profile_id().unwrap();
            let tr = TrustRef::new_for(&id);
            c.add(&format!("Device {i}"), PartnerRole::Phone, tr)
                .unwrap();
        }
        c
    }

    #[test]
    fn alias_validation_unicode_and_duplicates() {
        for good in ["Дом", "Studio", "Телефон 2", "👩🏽‍💻 Work", "e\u{0301}clair"]
        {
            assert!(validate_alias(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "   ",
            "\u{202E}evil",
            "line\nbreak",
            "tab\tname",
            "zero\u{200B}width",
            "a".repeat(49).as_str(),
        ] {
            assert!(validate_alias(bad).is_err(), "{bad:?} accepted");
        }
        let long_bytes = "я".repeat(100);
        assert!(validate_alias(&long_bytes).is_err());
        assert_eq!(validate_alias("  Дом  ").unwrap(), "Дом");
        let mut c = ProfileCatalog::default();
        c.add(
            "Дом",
            PartnerRole::Phone,
            TrustRef::new_for(&new_profile_id().unwrap()),
        )
        .unwrap();
        let err = c
            .add(
                "  дом ",
                PartnerRole::Phone,
                TrustRef::new_for(&new_profile_id().unwrap()),
            )
            .unwrap_err();
        assert_eq!(err, ProfileError::DuplicateAlias);
        assert_eq!(c.free_alias("Дом"), "Дом 2");
    }

    #[test]
    fn catalog_limit_rename_and_sort_stability() {
        let mut c = catalog_with(MAX_PROFILES);
        let id = new_profile_id().unwrap();
        let err = c
            .add("Overflow", PartnerRole::Phone, TrustRef::new_for(&id))
            .unwrap_err();
        assert_eq!(err, ProfileError::Limit);
        let first = c.profiles[0].clone();
        let renamed = c
            .rename(&first.id, "Студия", first.record_revision)
            .unwrap();
        assert_eq!(renamed.alias, "Студия");
        // Stale revision cannot overwrite a concurrent rename.
        assert_eq!(
            c.rename(&first.id, "Other", first.record_revision),
            Err(ProfileError::RevisionConflict)
        );
        let selected = c.select(&first.id).unwrap().clone();
        assert_eq!(selected.last_used_order, c.next_order - 1);
        assert_eq!(c.selected().unwrap().id, first.id);
        let list = c.sorted_for_list();
        assert_eq!(list[0].id, first.id);
        // Remove keeps other records and clears selection only for selected.
        let other = c.profiles[1].id.clone();
        c.select(&other).unwrap();
        c.remove(&first.id).unwrap();
        assert_eq!(c.selected().unwrap().id, other);
        assert_eq!(c.profiles.len(), MAX_PROFILES - 1);
    }

    #[test]
    fn settings_are_per_profile_and_new_pair_is_safe() {
        let mut c = ProfileCatalog::default();
        let a = c
            .add(
                "A",
                PartnerRole::Phone,
                TrustRef::new_for(&new_profile_id().unwrap()),
            )
            .unwrap();
        let b = c
            .add(
                "B",
                PartnerRole::Phone,
                TrustRef::new_for(&new_profile_id().unwrap()),
            )
            .unwrap();
        let a2 = c
            .update_params(
                &a.id,
                a.record_revision,
                6,
                70,
                1,
                Some(TransportKind::UsbNetwork),
            )
            .unwrap();
        let b2 = c
            .update_params(
                &b.id,
                b.record_revision,
                -3,
                25,
                3,
                Some(TransportKind::WifiLan),
            )
            .unwrap();
        let b3 = c.update_setting(&b.id, b2.record_revision, 2, 35).unwrap();
        assert_eq!((a2.gain_db, a2.volume_pct, a2.buffer_preset), (6, 70, 1));
        assert_eq!((b3.gain_db, b3.volume_pct, b3.buffer_preset), (-3, 35, 3));
        assert_eq!(b3.last_transport, Some(TransportKind::WifiLan));
        // Re-pair (confirm again) resets only that profile to safe values.
        let b4 = c.replace_trust(&b.id, b3.record_revision).unwrap();
        assert_eq!((b4.gain_db, b4.volume_pct, b4.buffer_preset), (0, 80, 1));
        assert_ne!(b4.trust_ref, b3.trust_ref);
        assert_eq!(c.get(&a.id).unwrap().gain_db, 6);
    }

    #[test]
    fn catalog_persistence_isolates_corrupt_and_future_files() {
        let path = temp_path("persist");
        let c = catalog_with(2);
        save_catalog(&path, &c).unwrap();
        assert_eq!(
            load_catalog(&path).unwrap(),
            CatalogLoad::Current(c.clone())
        );
        // Corrupt file is untouched.
        fs::write(&path, b"{not json").unwrap();
        assert_eq!(load_catalog(&path).unwrap_err(), CatalogLoadError::Corrupt);
        assert_eq!(fs::read(&path).unwrap(), b"{not json");
        // Future schema is reported and preserved.
        let future = br#"{"schema":9,"profiles":[]}"#;
        fs::write(&path, future).unwrap();
        assert_eq!(
            load_catalog(&path).unwrap_err(),
            CatalogLoadError::FutureSchema(9)
        );
        assert_eq!(fs::read(&path).unwrap(), future);
        // Unknown fields are rejected by deny_unknown_fields.
        let extra = br#"{"schema":1,"next_order":1,"selected":null,"profiles":[],"secret":"x"}"#;
        fs::write(&path, extra).unwrap();
        assert_eq!(load_catalog(&path).unwrap_err(), CatalogLoadError::Corrupt);
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn slot_container_binds_slot_generation_and_enforces_limits() {
        let payload = vec![7u8; 64];
        let enc = SlotContainer::encode("pair2-abc-v1", 1, &payload).unwrap();
        let dec = SlotContainer::decode(&enc, "pair2-abc-v1", 1).unwrap();
        assert_eq!(dec.payload.as_slice(), payload.as_slice());
        // Swapped slot or generation is rejected.
        assert!(SlotContainer::decode(&enc, "pair2-other-v1", 1).is_err());
        assert!(SlotContainer::decode(&enc, "pair2-abc-v1", 2).is_err());
        let mut tampered = enc.to_vec();
        tampered[CONTAINER_HEADER] ^= 1;
        assert!(SlotContainer::decode(&tampered, "pair2-abc-v1", 1).is_err());
        // Payload up to 8192 bytes fits; +1 byte is rejected before decoding.
        let max = vec![1u8; MAX_TRUST_BUNDLE];
        let ok = SlotContainer::encode("pair2-abc-v1", 1, &max).unwrap();
        assert!(ok.len() <= MAX_SLOT_CONTAINER);
        assert!(SlotContainer::decode(&ok, "pair2-abc-v1", 1).is_ok());
        assert!(
            SlotContainer::encode("pair2-abc-v1", 1, &vec![0u8; MAX_TRUST_BUNDLE + 1]).is_err()
        );
        // Hex boundary checks happen before decoding.
        let hex = encode_slot_hex(&enc).unwrap();
        assert_eq!(decode_slot_hex(&hex).unwrap().as_slice(), enc.as_slice());
        assert_eq!(MAX_SLOT_HEX, MAX_SLOT_CONTAINER * 2);
        let too_long = "0".repeat(MAX_SLOT_HEX + 2);
        assert!(decode_slot_hex(&too_long).is_err());
        let _ = payload;
    }

    #[test]
    fn trust_ref_generations_are_distinct_and_addressable() {
        let p = new_profile_id().unwrap();
        let a = TrustRef::new_for(&p);
        let b = a.next_generation();
        assert_eq!(a.version, 1);
        assert_eq!(b.version, 2);
        assert_ne!(a.slot, b.slot);
        assert!(b.slot.len() <= 64);
        assert!(a.validate().is_ok() && b.validate().is_ok());
        assert!(
            TrustRef {
                slot: "../bad".into(),
                version: 1
            }
            .validate()
            .is_err()
        );
    }
}

//! Single owner for the connection and two independent audio direction
//! automata. Locks are synchronous and stop closes the local gate before a
//! command enters the async queue.
use anyhow::{Context, Result, bail, ensure};
use bm_audio::{Audio, Probe};
pub use bm_domain::{
    Action, DelayBoundary, Mode, Phase, SessionCompletion, SessionSummary, Settings, Snapshot,
    TransportKind,
};
pub use bm_profiles::PartnerRole;
use bm_profiles::{
    CatalogLoad, ProfileCatalog, ProfileError, ProfileRecord, SlotContainer, TrustRef,
    load_catalog, neutral_alias, save_catalog, validate_alias,
};
pub use bm_transport::TrustBundle;
use bm_transport::{Identity, Listener, PORTS, connect_usb, connect_usb_network, connect_wifi};
use rand::Rng;
use std::{
    fmt,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::mpsc,
    time::{sleep, timeout},
};
use zeroize::Zeroizing;
mod stream;

type Key = Zeroizing<Vec<u8>>;
type Commands = mpsc::Receiver<Action>;

/// Typed route errors so UI can distinguish missing component, version,
/// access, busy, stopped service and lost device without string matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    AccessDenied,
    Missing,
    IncompatibleVersion { found: String, want: String },
    Busy,
    ServiceStopped,
    DeviceLost,
    Other(String),
}
impl RouteError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::AccessDenied => "route.access_denied",
            Self::Missing => "route.missing",
            Self::IncompatibleVersion { .. } => "route.version",
            Self::Busy => "route.busy",
            Self::ServiceStopped => "route.service_stopped",
            Self::DeviceLost => "route.device_lost",
            Self::Other(_) => "route.failed",
        }
    }
}
impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for RouteError {}

#[derive(Clone)]
struct Trusted {
    secret: Key,
    peer_pin: Option<[u8; 32]>,
}
pub trait Platform: Send + Sync + 'static {
    /// Local device label sent in the authenticated HELLO (PC hostname on the
    /// desktop, phone model on Android). Empty disables the optional field.
    fn device_name(&self) -> String {
        String::new()
    }
    /// Keep the returned owner alive only while the listeners exist.
    fn publish(&self, _addr: SocketAddr) -> Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }
    /// Announce a verified PC USB-network listener on its local link only
    /// (bounded UDP discovery for the phone UI). No DNS-SD, router or wildcard.
    fn announce_usb(&self, _addr: SocketAddr) -> Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }
    fn reverse(&self, _ports: [u16; 2]) -> Result<Box<dyn Send>> {
        Ok(Box::new(()))
    }
    /// One route owner per direction. Closing the owner stops callbacks before
    /// releasing memory and must not affect the other direction.
    fn route(
        &self,
        _direction: Mode,
        _audio: Arc<Audio>,
    ) -> std::result::Result<Box<dyn Send>, RouteError> {
        Ok(Box::new(()))
    }
    fn listen_probe(&self, _pcm: Key) -> std::result::Result<(), RouteError> {
        Err(RouteError::Missing)
    }
    fn cancel_probe(&self) {}
    fn has_consumer(&self, _direction: Mode, _audio: &Audio) -> bool {
        true
    }
    fn has_producer(&self, _direction: Mode, _audio: &Audio) -> bool {
        true
    }
    /// Optional platform diagnostic (implementation version / component state).
    fn component_version(&self) -> Option<String> {
        None
    }
    /// Platform check of the confirmed USB network path. Called before binding
    /// the listener and again with the accepted peer address before audio routes
    /// open. Default implementations in tests/Android phone side perform their
    /// validation before Engine::begin; desktop adapters override this.
    fn verify_usb_network(
        &self,
        _local: SocketAddr,
        _peer: Option<SocketAddr>,
    ) -> std::result::Result<(), String> {
        Ok(())
    }
}

pub struct Engine {
    pub audio: Arc<Audio>,
    pub probe: Mutex<Probe>,
    state: Mutex<Snapshot>,
    commands: Mutex<Option<mpsc::Sender<Action>>>,
    consent: Mutex<ConsentState>,
    session_counter: AtomicU64,
    release_route: AtomicBool,
    key: Mutex<Option<Trusted>>,
    identity: Mutex<Identity>,
    next_stream: AtomicU64,
    cancel: AtomicU64,
    platform: Arc<dyn Platform>,
    origin: Instant,
    catalog: Mutex<ProfileCatalog>,
    catalog_path: Mutex<Option<PathBuf>>,
    slot_cleanup: Mutex<Vec<ProfileRecord>>,
}
#[derive(Default)]
struct ConsentState {
    last_attempt: [u64; 2],
    grants: [Option<StartGrant>; 2],
}
struct StartGrant {
    session: u64,
    epoch: u64,
    mode: Mode,
    purpose: i64,
    cancel: u64,
}
#[derive(Clone, Debug)]
pub enum Target {
    ServeUsbAdb,
    ServeWifi(SocketAddr),
    /// PC side of USB without debugging: bind this verified USB adapter
    /// address (never a wildcard or another interface).
    ServeUsbNetwork(SocketAddr),
    PhoneUsbAdb,
    PhoneWifi(SocketAddr),
    /// Phone side of USB without debugging: remote PC address and the explicit
    /// local bind address on the phone's verified direct USB subnet.
    PhoneUsbNetwork {
        remote: SocketAddr,
        bind: SocketAddr,
    },
}
impl Target {
    pub fn pc(&self) -> bool {
        matches!(
            self,
            Self::ServeUsbAdb | Self::ServeWifi(_) | Self::ServeUsbNetwork(_)
        )
    }
    pub fn kind(&self) -> TransportKind {
        match self {
            Self::ServeUsbAdb | Self::PhoneUsbAdb => TransportKind::UsbAdb,
            Self::ServeWifi(_) | Self::PhoneWifi(_) => TransportKind::WifiLan,
            Self::ServeUsbNetwork(_) | Self::PhoneUsbNetwork { .. } => TransportKind::UsbNetwork,
        }
    }
}
impl Engine {
    pub fn new(platform: Arc<dyn Platform>) -> Arc<Self> {
        Arc::new(Self {
            platform,
            catalog: Mutex::new(ProfileCatalog::default()),
            catalog_path: Mutex::new(None),
            slot_cleanup: Mutex::new(Vec::new()),
            audio: Arc::new(Audio::default()),
            probe: Mutex::default(),
            state: Mutex::default(),
            commands: Mutex::default(),
            consent: Mutex::default(),
            session_counter: AtomicU64::new(1),
            release_route: AtomicBool::new(false),
            key: Mutex::default(),
            identity: Mutex::new(Identity::generate().expect("device identity key")),
            next_stream: AtomicU64::new(1),
            cancel: AtomicU64::default(),
            origin: Instant::now(),
        })
    }
    fn ns(&self) -> i64 {
        self.origin.elapsed().as_nanos() as i64
    }
    pub(crate) fn edit(&self, apply: impl FnOnce(&mut Snapshot)) {
        let mut s = self.state.lock().unwrap();
        apply(&mut s);
        s.generation = s.generation.wrapping_add(1);
    }
    /// Edit one direction while keeping the legacy single-direction projection
    /// in sync with the selected mode. Increments both snapshot and direction
    /// revisions so statistics updates never revoke consent.
    pub(crate) fn edit_dir(&self, mode: Mode, apply: impl FnOnce(&mut Snapshot)) {
        let mut s = self.state.lock().unwrap();
        apply(&mut s);
        let selected = s.mode;
        s.mode = mode;
        let mut d = s.direction(mode).clone();
        d.revision = d.revision.wrapping_add(1);
        match mode {
            Mode::Mic => s.mic = d,
            Mode::Speakers => s.speakers = d,
        }
        s.mode = selected;
        s.project(selected);
        s.generation = s.generation.wrapping_add(1);
    }
    /// Synchronously invalidate every pending Android start consent.
    pub fn revoke_consent(&self) {
        let mut c = self.consent.lock().unwrap();
        c.grants = [None, None];
        self.edit(|s| {
            let e = s.consent_epoch.wrapping_add(1);
            s.consent_epoch = e;
            s.mic.consent_epoch = e;
            s.speakers.consent_epoch = e;
        });
    }
    pub fn revoke_direction_consent(&self, mode: Mode) {
        let mut c = self.consent.lock().unwrap();
        let idx = mode.index();
        c.grants[idx] = None;
        self.edit(|s| {
            let e = s.direction_mut(mode).consent_epoch.wrapping_add(1);
            s.direction_mut(mode).consent_epoch = e;
            // Keep global epoch advancing too so stale tokens from P0 clients
            // bound to the global epoch cannot be replayed.
            s.consent_epoch = s.consent_epoch.wrapping_add(1);
        });
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }
    /// Update route eligibility reported by the phone (or local adapter).
    pub fn set_route(&self, generation: i64, eligible: bool, reason: i64) {
        self.edit(|s| {
            s.route_generation = generation;
            s.route_eligible = eligible;
            s.route_reason = reason;
        });
    }
    /// Android route event: update local policy and notify the session worker.
    pub fn update_route(&self, generation: i64, eligible: bool, reason: i64) {
        self.set_route(generation, eligible, reason);
        self.dispatch(Action::RouteChanged {
            generation,
            eligible,
            reason,
        });
    }
    /// Android-side start consent consumption. PC human actions use dispatch().
    pub fn start_authorized(
        &self,
        attempt: u64,
        session: u64,
        epoch: u64,
        mode: Mode,
        purpose: i64,
    ) -> Result<()> {
        ensure!(attempt != 0 && matches!(purpose, 1..=3), "consent.invalid");
        let cancel = self.cancel.load(Ordering::Acquire);
        let idx = mode.index();
        {
            let mut c = self.consent.lock().unwrap();
            let s = self.state.lock().unwrap().clone();
            ensure!(
                s.session != 0 && s.session == session && s.consent_epoch == epoch,
                "consent.stale"
            );
            ensure!(s.trusted, "consent.untrusted");
            let other = s.direction(mode.other());
            let d = s.direction(mode);
            let duplex_add = other.phase.active()
                && s.duplex_capable
                && s.route_eligible
                && d.online()
                && !d.phase.active()
                && d.stream == 0;
            ensure!(
                s.mode == mode
                    || s.pending_intent == Some(mode)
                    || duplex_add
                    || (s.duplex_capable && s.route_eligible && d.online() && !d.phase.active()),
                "consent.mode_changed"
            );
            ensure!(
                d.online() && !d.phase.active() && d.stream == 0,
                "consent.busy"
            );
            let expected = if d.test_requested || s.test_requested {
                if mode == Mode::Mic { 2 } else { 3 }
            } else {
                1
            };
            ensure!(purpose == expected, "consent.purpose_mismatch");
            ensure!(
                c.grants[idx].is_none() && attempt > c.last_attempt[idx],
                "consent.used"
            );
            c.last_attempt[idx] = attempt;
            c.grants[idx] = Some(StartGrant {
                session,
                epoch,
                mode,
                purpose,
                cancel,
            });
        }
        let queued = {
            let commands = self.commands.lock().unwrap();
            commands
                .as_ref()
                .is_some_and(|tx| tx.try_send(Action::StartGranted(mode, purpose)).is_ok())
        };
        if !queued {
            self.revoke_direction_consent(mode);
            bail!("consent.queue_full");
        }
        Ok(())
    }
    pub fn consume_start_grant(&self, mode: Mode, purpose: i64) -> bool {
        let mut c = self.consent.lock().unwrap();
        let idx = mode.index();
        let Some(g) = c.grants[idx].take() else {
            return false;
        };
        let s = self.state.lock().unwrap();
        let d = s.direction(mode);
        g.mode == mode
            && g.purpose == purpose
            && g.cancel == self.cancel.load(Ordering::Acquire)
            && s.session == g.session
            && s.consent_epoch == g.epoch
            && (s.mode == mode || s.pending_intent == Some(mode) || s.route_eligible)
            && d.online()
            && !d.phase.active()
            && d.stream == 0
    }
    pub fn resource_closed(&self, id: u64) {
        self.dispatch(Action::ResourceClosed(id))
    }
    /// Opaque encrypted-store payload: device identity, pinned peer key and PAKE secret.
    pub fn trust(&self) -> Option<Key> {
        let trusted = self.key.lock().unwrap().clone()?;
        let pin = trusted.peer_pin?;
        let bundle = TrustBundle {
            secret: trusted.secret,
            identity: self.identity.lock().unwrap().clone(),
            peer_pin: pin,
        };
        Some(bundle.encode())
    }
    fn trusted_secret(&self) -> Option<(Key, Option<[u8; 32]>)> {
        self.key
            .lock()
            .unwrap()
            .as_ref()
            .map(|t| (t.secret.clone(), t.peer_pin))
    }
    pub fn set_trust(&self, key: Option<Key>) {
        // Only a complete pinned TrustBundle restores verified trust. A bare
        // legacy 16-byte secret is never treated as a verified saved identity:
        // migration shows "confirm the pair again" and keeps the source intact.
        let decoded = key.and_then(|bytes| {
            TrustBundle::decode(&bytes).ok().map(|bundle| {
                *self.identity.lock().unwrap() = bundle.identity;
                Trusted {
                    secret: bundle.secret,
                    peer_pin: Some(bundle.peer_pin),
                }
            })
        });
        let trusted = decoded.is_some();
        *self.key.lock().unwrap() = decoded;
        if !trusted {
            *self.identity.lock().unwrap() = Identity::generate().expect("device identity key");
        }
        self.edit(|s| s.trusted = trusted)
    }
    fn establish_trust(&self, secret: Key, peer_pin: [u8; 32]) {
        *self.key.lock().unwrap() = Some(Trusted {
            secret,
            peer_pin: Some(peer_pin),
        });
        self.edit(|s| s.trusted = true)
    }
    pub fn settings(&self, v: Settings) {
        self.edit(|s| s.settings = v)
    }
    /// Apply the local profile context (ID/alias/revision) outside any active
    /// attempt. Never starts audio or loads trust by itself.
    pub fn set_profile_context(&self, id: &str, alias: &str, revision: u64) {
        self.edit(|s| {
            s.profile_id = id.to_string();
            s.profile_alias = alias.to_string();
            s.profile_revision = revision;
        });
    }
    pub fn clear_profile_context(&self) {
        self.edit(|s| {
            s.profile_id.clear();
            s.profile_alias.clear();
            s.profile_revision = 0;
        });
    }
    pub fn attempt_generation(&self) -> u64 {
        self.snapshot().attempt_generation
    }

    // ---- P2 local profile catalog (metadata only; secrets stay in OS slots) ----
    fn catalog_save_locked(&self, catalog: &ProfileCatalog) -> Result<(), ProfileError> {
        let path = self.catalog_path.lock().unwrap().clone();
        if let Some(path) = path {
            save_catalog(&path, catalog)?;
        }
        Ok(())
    }
    fn mutate_catalog<T>(
        &self,
        apply: impl FnOnce(&mut ProfileCatalog) -> Result<T, ProfileError>,
    ) -> Result<T, ProfileError> {
        let mut guard = self.catalog.lock().unwrap();
        let mut next = guard.clone();
        let out = apply(&mut next)?;
        next.validate()?;
        self.catalog_save_locked(&next)?;
        *guard = next;
        Ok(out)
    }
    /// Load `profiles.json` from the client's private data directory. Corrupt
    /// or future files are reported and never overwritten. Secrets are NOT
    /// loaded here; the client restores only the selected trust slot lazily.
    pub fn set_data_dir(&self, dir: PathBuf) -> Result<(), &'static str> {
        let path = dir.join("profiles.json");
        let loaded = match load_catalog(&path) {
            Ok(CatalogLoad::Missing) => ProfileCatalog::default(),
            Ok(CatalogLoad::Current(c)) => c,
            Err(e) => return Err(e.code()),
        };
        *self.catalog_path.lock().unwrap() = Some(path);
        *self.catalog.lock().unwrap() = loaded;
        if let Some(rec) = self.catalog.lock().unwrap().selected().cloned() {
            self.apply_profile_context_metadata(&rec);
        }
        Ok(())
    }
    pub fn catalog_json(&self) -> Result<String, ProfileError> {
        let c = self.catalog.lock().unwrap().clone();
        c.validate()?;
        serde_json::to_string(&c).map_err(|_| ProfileError::Corrupt)
    }
    pub fn profile_selected(&self) -> Option<ProfileRecord> {
        self.catalog.lock().unwrap().selected().cloned()
    }
    pub fn profile_record(&self, id: &str) -> Option<ProfileRecord> {
        self.catalog.lock().unwrap().get(id).cloned()
    }
    pub fn profile_list_sorted(&self) -> Vec<ProfileRecord> {
        self.catalog
            .lock()
            .unwrap()
            .sorted_for_list()
            .into_iter()
            .cloned()
            .collect()
    }
    fn apply_profile_context_metadata(&self, rec: &ProfileRecord) {
        self.edit(|s| {
            s.profile_id = rec.id.clone();
            s.profile_alias = rec.alias.clone();
            s.profile_revision = rec.record_revision;
            s.settings = rec.settings();
        });
    }
    fn clear_runtime_trust_and_context(&self) {
        // Immediately close local audio access and clear in-memory keys before
        // any storage operation.
        self.release_route.store(true, Ordering::Release);
        self.audio.shut_all();
        self.audio.purge_all();
        self.platform.cancel_probe();
        self.cancel.fetch_add(1, Ordering::AcqRel);
        *self.key.lock().unwrap() = None;
        *self.identity.lock().unwrap() = Identity::generate().expect("device identity key");
        self.edit(|s| {
            s.trusted = false;
            s.settings = Settings::initial();
            s.profile_id.clear();
            s.profile_alias.clear();
            s.profile_revision = 0;
            s.peer_name.clear();
            s.notice_code.clear();
            s.notice_arg.clear();
            s.code.clear();
            s.pending_add = None;
            s.pending_intent = None;
            let e = s.consent_epoch.wrapping_add(1);
            s.consent_epoch = e;
            s.mic.consent_epoch = e;
            s.speakers.consent_epoch = e;
        });
    }
    pub fn profile_create_new(
        &self,
        alias: Option<&str>,
        role: PartnerRole,
    ) -> Result<ProfileRecord, ProfileError> {
        if self.active() {
            return Err(ProfileError::Busy);
        }
        let peer = self.snapshot().peer_name;
        let rec = self.mutate_catalog(|c| {
            let alias = match alias {
                Some(a) => {
                    let v = validate_alias(a)?;
                    if c.profiles.iter().any(|p| {
                        bm_profiles::normalize_alias(&p.alias) == bm_profiles::normalize_alias(&v)
                    }) {
                        return Err(ProfileError::DuplicateAlias);
                    }
                    v
                }
                None => {
                    let base = if peer.trim().is_empty() {
                        neutral_alias(role, c.profiles.len() + 1)
                    } else {
                        peer.clone()
                    };
                    c.free_alias(&base)
                }
            };
            let id = bm_profiles::new_profile_id()?;
            let trust = TrustRef::new_for(&id);
            // add() generates its own ID; build through add then select.
            let added = c.add(&alias, role, trust)?;
            c.select(&added.id)?;
            c.get(&added.id).cloned().ok_or(ProfileError::Corrupt)
        })?;
        self.clear_runtime_trust_and_context();
        self.apply_profile_context_metadata(&rec);
        self.edit(|s| s.attempt_generation = s.attempt_generation.wrapping_add(1));
        Ok(rec)
    }
    /// Clear the highlighted profile without deleting any saved record and
    /// enter a clean temporary/new-pair context. Requires no active attempt.
    pub fn profile_clear_selection(&self) -> Result<(), ProfileError> {
        if self.active() {
            return Err(ProfileError::Busy);
        }
        self.mutate_catalog(|c| {
            c.clear_selection();
            Ok(())
        })?;
        self.clear_runtime_trust_and_context();
        self.edit(|s| s.attempt_generation = s.attempt_generation.wrapping_add(1));
        Ok(())
    }
    /// After a successful mutual pairing, persist the selected/new pair as a
    /// profile while keeping the freshly established trust loaded in memory.
    pub fn profile_create_adopting_trust(
        &self,
        alias: Option<&str>,
        role: PartnerRole,
    ) -> Result<ProfileRecord, ProfileError> {
        if !self.snapshot().trusted {
            return Err(ProfileError::Corrupt);
        }
        let snap = self.snapshot();
        let rec = self.mutate_catalog(|c| {
            let alias = match alias {
                Some(a) => {
                    let v = validate_alias(a)?;
                    if c.profiles.iter().any(|p| {
                        bm_profiles::normalize_alias(&p.alias) == bm_profiles::normalize_alias(&v)
                    }) {
                        return Err(ProfileError::DuplicateAlias);
                    }
                    v
                }
                None => {
                    let base = if snap.peer_name.trim().is_empty() {
                        neutral_alias(role, c.profiles.len() + 1)
                    } else {
                        snap.peer_name.clone()
                    };
                    c.free_alias(&base)
                }
            };
            let seed = bm_profiles::new_profile_id()?;
            let added = c.add(&alias, role, TrustRef::new_for(&seed))?;
            let params = c.update_params(
                &added.id,
                added.record_revision,
                snap.settings.gain,
                snap.settings.volume,
                snap.settings.profile,
                Some(snap.transport),
            )?;
            let _ = c.select(&added.id)?;
            let _ = params;
            c.get(&added.id).cloned().ok_or(ProfileError::Corrupt)
        })?;
        self.edit(|s| {
            s.profile_id = rec.id.clone();
            s.profile_alias = rec.alias.clone();
            s.profile_revision = rec.record_revision;
        });
        Ok(rec)
    }
    pub fn profile_select(&self, id: &str) -> Result<ProfileRecord, ProfileError> {
        if self.active() {
            return Err(ProfileError::Busy);
        }
        let rec = self.mutate_catalog(|c| {
            c.select(id)?;
            c.get(id).cloned().ok_or(ProfileError::Corrupt)
        })?;
        self.clear_runtime_trust_and_context();
        self.apply_profile_context_metadata(&rec);
        self.edit(|s| s.attempt_generation = s.attempt_generation.wrapping_add(1));
        Ok(rec)
    }
    pub fn profile_rename(
        &self,
        id: &str,
        alias: &str,
        expected_revision: u64,
    ) -> Result<ProfileRecord, ProfileError> {
        let rec = self.mutate_catalog(|c| c.rename(id, alias, expected_revision))?;
        if self.snapshot().profile_id == rec.id {
            // Rename never restarts the channel or PCM; only local metadata.
            self.edit(|s| {
                s.profile_alias = rec.alias.clone();
                s.profile_revision = rec.record_revision;
            });
        }
        Ok(rec)
    }
    pub fn profile_update_params(
        &self,
        id: &str,
        expected_revision: u64,
        gain_db: i32,
        volume_pct: i32,
        buffer_preset: i32,
        transport: Option<TransportKind>,
    ) -> Result<ProfileRecord, ProfileError> {
        let rec = self.mutate_catalog(|c| {
            c.update_params(
                id,
                expected_revision,
                gain_db,
                volume_pct,
                buffer_preset,
                transport,
            )
        })?;
        if self.snapshot().profile_id == rec.id {
            self.edit(|s| {
                s.profile_revision = rec.record_revision;
                if !self.active() {
                    s.settings = rec.settings();
                }
            });
        }
        Ok(rec)
    }
    pub fn profile_replace_trust(
        &self,
        id: &str,
        expected_revision: u64,
    ) -> Result<(ProfileRecord, String), ProfileError> {
        if self.active() {
            return Err(ProfileError::Busy);
        }
        let old_rec = self
            .catalog
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or(ProfileError::UnknownProfile)?;
        let old_slot = old_rec.trust_ref.slot.clone();
        let rec = self.mutate_catalog(|c| c.replace_trust(id, expected_revision))?;
        self.slot_cleanup.lock().unwrap().push(old_rec);
        if self.snapshot().profile_id == rec.id {
            self.clear_runtime_trust_and_context();
            self.apply_profile_context_metadata(&rec);
            self.edit(|s| s.attempt_generation = s.attempt_generation.wrapping_add(1));
        }
        Ok((rec, old_slot))
    }
    pub fn profile_remove(&self, id: &str) -> Result<ProfileRecord, ProfileError> {
        let was_selected = {
            let guard = self.catalog.lock().unwrap();
            guard.selected.as_deref() == Some(id)
        };
        let rec = self
            .profile_record(id)
            .ok_or(ProfileError::UnknownProfile)?;
        if self.active() && was_selected {
            // Stop audio and invalidate consent synchronously; connection worker
            // is told to forget through a normal Action::Forget by the caller or
            // immediately here without waiting for storage.
            self.clear_runtime_trust_and_context();
        }
        let removed = self.mutate_catalog(|c| c.remove(id))?;
        self.slot_cleanup.lock().unwrap().push(rec.clone());
        if was_selected {
            self.clear_runtime_trust_and_context();
            self.edit(|s| s.attempt_generation = s.attempt_generation.wrapping_add(1));
            if self.active() {
                self.dispatch(Action::Forget);
            }
        }
        Ok(removed)
    }
    /// Remove the currently selected profile during a local/remote FORGET.
    /// Returns the removed record (with the slot that must be deleted) if any.
    pub fn remove_selected_profile_record(&self) -> Option<ProfileRecord> {
        let rec = self.catalog.lock().unwrap().selected().cloned()?;
        if let Ok(removed) = self.mutate_catalog(|c| c.remove(&rec.id)) {
            self.slot_cleanup.lock().unwrap().push(removed.clone());
            Some(removed)
        } else {
            None
        }
    }
    pub fn take_slot_cleanup(&self) -> Vec<ProfileRecord> {
        std::mem::take(&mut *self.slot_cleanup.lock().unwrap())
    }
    /// Decode and install a slot container for the selected profile. Rejects
    /// swapped slots/generations and corrupt bundles before trusting anything.
    pub fn restore_selected_trust(&self, slot: &str, container: &[u8]) -> Result<(), &'static str> {
        let rec = self.profile_selected().ok_or("pair.unknown")?;
        if rec.trust_ref.slot != slot {
            return Err("pair.mismatch");
        }
        let decoded = SlotContainer::decode(container, slot, rec.trust_ref.version)
            .map_err(|_| "storage.corrupt")?;
        self.set_trust(Some(Zeroizing::new(decoded.payload.to_vec())));
        if self.snapshot().trusted {
            Ok(())
        } else {
            // Invalid bundle must not be accepted as first-contact fallback.
            self.set_trust(None);
            Err("storage.corrupt")
        }
    }
    /// Call after a successful pair/key confirmation to update catalog usage
    /// and last transport (metadata only, outside audio callback).
    pub fn profile_note_confirmed(&self, transport: TransportKind) {
        let selected = self.profile_selected();
        let Some(rec) = selected else { return };
        if let Ok(updated) = self.mutate_catalog(|c| {
            let p = c
                .get(&rec.id)
                .cloned()
                .ok_or(ProfileError::UnknownProfile)?;
            let r = c.set_last_transport(&rec.id, p.record_revision, transport)?;
            c.mark_used(&rec.id)?;
            Ok(r)
        }) {
            self.edit(|s| s.profile_revision = updated.record_revision);
        }
    }
    pub fn active(&self) -> bool {
        self.commands.lock().unwrap().is_some()
    }
    pub fn dispatch(&self, a: Action) {
        if matches!(a, Action::Disconnect | Action::Forget) {
            self.release_route.store(true, Ordering::Release)
        }
        match &a {
            Action::Stop | Action::StopDirection(_) => {
                let mode = match &a {
                    Action::StopDirection(m) => *m,
                    _ => self.snapshot().mode,
                };
                self.audio.shut_dir(mode);
                self.audio.purge_dir(mode);
                if mode == Mode::Mic {
                    self.platform.cancel_probe();
                }
                self.revoke_consent();
            }
            Action::StopAll
            | Action::Disconnect
            | Action::Forget
            | Action::Fault(_)
            | Action::Change(_)
            | Action::FinishTest => {
                self.consent.lock().unwrap().grants = [None, None];
                self.cancel.fetch_add(1, Ordering::AcqRel);
                self.audio.shut_all();
                self.audio.purge_all();
                self.platform.cancel_probe();
                if matches!(a, Action::StopAll | Action::Disconnect | Action::Forget) {
                    self.probe.lock().unwrap().clear();
                }
                self.edit(|s| {
                    let e = s.consent_epoch.wrapping_add(1);
                    s.consent_epoch = e;
                    s.mic.consent_epoch = e;
                    s.speakers.consent_epoch = e;
                });
            }
            _ => {}
        }
        if matches!(a, Action::Forget) {
            self.remove_selected_profile_record();
            self.set_trust(None);
            self.settings(Settings::initial());
            self.edit(|s| {
                s.pending_add = None;
                s.pending_intent = None;
                s.profile_id.clear();
                s.profile_alias.clear();
                s.profile_revision = 0;
            });
        }
        let c = self.commands.lock().unwrap();
        if let Some(tx) = c.as_ref() {
            if let Err(mpsc::error::TrySendError::Full(event)) = tx.try_send(a)
                && matches!(
                    event,
                    Action::Stop
                        | Action::StopDirection(_)
                        | Action::StopAll
                        | Action::Forget
                        | Action::Fault(_)
                        | Action::Disconnect
                        | Action::Change(_)
                        | Action::FinishTest
                        | Action::CancelDirection(_)
                        | Action::RouteChanged { .. }
                        | Action::ResourceClosed(_)
                )
            {
                self.audio.shut_all();
                let tx = tx.clone();
                std::thread::spawn(move || {
                    let _ = tx.blocking_send(event);
                });
            }
        } else if matches!(
            a,
            Action::Disconnect | Action::Forget | Action::StopAll | Action::StopDirection(_)
        ) {
            self.edit(|s| {
                let now = self.ns();
                let _ = now;
                s.phase = Phase::Idle;
                s.notice_code.clear();
                s.notice_arg.clear();
                s.mic.phase = Phase::Idle;
                s.speakers.phase = Phase::Idle;
            })
        }
    }
    pub fn begin(self: &Arc<Self>, target: Target, code: String) -> Result<()> {
        let mut slot = self.commands.lock().unwrap();
        ensure!(slot.is_none(), "link.busy");
        self.release_route.store(false, Ordering::Release);
        let (tx, mut rx) = mpsc::channel(64);
        *slot = Some(tx);
        drop(slot);
        let eng = self.clone();
        {
            let mut c = self.consent.lock().unwrap();
            c.grants = [None, None];
            self.edit(|s| {
                let settings = s.settings;
                let trusted = s.trusted;
                let route = (s.route_generation, s.route_eligible, s.route_reason);
                let epoch = s.consent_epoch.wrapping_add(1);
                let attempt_generation = s.attempt_generation.wrapping_add(1);
                let profile_id = s.profile_id.clone();
                let profile_alias = s.profile_alias.clone();
                let profile_revision = s.profile_revision;
                let kind = target.kind();
                *s = Snapshot {
                    settings,
                    trusted,
                    transport: kind,
                    phase: Phase::Connecting,
                    session: 0,
                    consent_epoch: epoch,
                    attempt_generation,
                    profile_id,
                    profile_alias,
                    profile_revision,
                    mic: bm_domain::DirectionSnapshot::new(Mode::Mic),
                    speakers: bm_domain::DirectionSnapshot::new(Mode::Speakers),
                    ..Default::default()
                };
                s.mic.consent_epoch = epoch;
                s.speakers.consent_epoch = epoch;
                if !target.pc() {
                    s.route_generation = route.0;
                    s.route_eligible = route.1;
                    s.route_reason = route.2;
                }
            });
        }
        std::thread::Builder::new()
            .name("briskmic-session".into())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .map_err(anyhow::Error::from)
                    .and_then(|rt| rt.block_on(eng.worker(target, Zeroizing::new(code), &mut rx)));
                eng.audio.shut_all();
                eng.audio.purge_all();
                eng.platform.cancel_probe();
                eng.probe.lock().unwrap().clear();
                {
                    let mut c = eng.consent.lock().unwrap();
                    c.grants = [None, None];
                    eng.edit(|s| {
                        s.code.clear();
                        s.clear_meter();
                        s.clear_direction_meter(Mode::Mic);
                        s.clear_direction_meter(Mode::Speakers);
                        s.stream = 0;
                        s.session = 0;
                        let e = s.consent_epoch.wrapping_add(1);
                        s.consent_epoch = e;
                        s.mic.consent_epoch = e;
                        s.speakers.consent_epoch = e;
                        s.outgoing = false;
                        s.requested = false;
                        s.test_requested = false;
                        s.pending_add = None;
                        s.pending_intent = None;
                        s.extension = false;
                        s.duplex_capable = false;
                        s.duplex_active = false;
                        s.mic.phase = Phase::Idle;
                        s.speakers.phase = Phase::Idle;
                        match result {
                            Err(err) => {
                                s.session_completion = SessionCompletion::Interrupted;
                                let code = fault_code(&err, &s.notice_code);
                                s.phase = Phase::Failed;
                                s.notice_code = code;
                                s.notice_arg.clear();
                            }
                            Ok(()) => {
                                s.session_completion = SessionCompletion::Completed;
                                s.phase = Phase::Idle;
                                s.notice_code.clear();
                                s.notice_arg.clear();
                            }
                        }
                    });
                }
                *eng.commands.lock().unwrap() = None;
            })
            .inspect_err(|_| {
                *self.commands.lock().unwrap() = None;
                self.edit(|s| s.phase = Phase::Failed);
            })?;
        Ok(())
    }
    async fn worker(
        self: &Arc<Self>,
        target: Target,
        code: Zeroizing<String>,
        rx: &mut Commands,
    ) -> Result<()> {
        let pc = target.pc();
        let mut leases: [Option<Box<dyn Send>>; 2] = [None, None];
        let result = self.connection(target, code, rx, &mut leases).await;
        self.audio.shut_all();
        self.audio.shut_dir(Mode::Mic);
        self.audio.shut_dir(Mode::Speakers);
        // A remote hangup must not make the OS move a playing stream to
        // physical speakers. Keep the virtual output silent while a player is
        // still attached, and release the microphone route immediately.
        if pc
            && leases[Mode::Speakers.index()].is_some()
            && self.audio.producer_dir(Mode::Speakers)
            && !self.release_route.load(Ordering::Acquire)
        {
            leases[Mode::Mic.index()] = None;
            self.edit(|s| {
                let code = fault_code_from_result(&result);
                let held = if code.is_empty() { "audio.held" } else { code };
                s.mic.phase = Phase::Idle;
                s.speakers.phase = Phase::Held;
                s.mode = Mode::Speakers;
                s.phase = Phase::Held;
                s.stream = 0;
                s.clear_meter();
                s.speakers.clear_meter();
                s.notice_code = held.into();
                s.notice_arg.clear();
            });
            while self.audio.producer_dir(Mode::Speakers)
                && !self.release_route.load(Ordering::Acquire)
            {
                tokio::select! {_=sleep(Duration::from_millis(200))=>(),cmd=rx.recv()=>if cmd.is_none(){break}}
            }
        }
        result
    }
    async fn connection(
        self: &Arc<Self>,
        target: Target,
        code: Zeroizing<String>,
        rx: &mut Commands,
        leases: &mut [Option<Box<dyn Send>>; 2],
    ) -> Result<()> {
        let pc = target.pc();
        let transport = target.kind();
        let mut attempts = 0;
        let mut resume = None;
        let mut pin = Zeroizing::new(format!(
            "{:08}",
            rand::thread_rng().gen_range(0..100_000_000)
        ));
        let mut created = Instant::now();
        let mut tries = 0;
        let mut wifi_listener: Option<(Listener, SocketAddr)> = None;
        let mut _usb_discovery: Option<Box<dyn Send>> = None;
        if matches!(&target, Target::ServeWifi(_) | Target::ServeUsbNetwork(_)) {
            let identity = self.identity.lock().unwrap().clone();
            let expected_pin = self.trusted_secret().and_then(|(_, p)| p);
            let server = match &target {
                Target::ServeWifi(addr) => Listener::wifi(*addr, &identity, expected_pin)?,
                Target::ServeUsbNetwork(addr) => {
                    self.platform
                        .verify_usb_network(*addr, None)
                        .map_err(anyhow::Error::msg)?;
                    match Listener::usb_network(*addr, &identity, expected_pin) {
                        Ok(v) => v,
                        Err(_e) if addr.port() != 0 => {
                            // Prefer 47619, fall back to a free port on the same
                            // verified adapter if it is occupied by another process.
                            let fallback = std::net::SocketAddr::new(addr.ip(), 0);
                            Listener::usb_network(fallback, &identity, expected_pin)
                                .map_err(|_| anyhow::anyhow!("usb_net.port_busy"))?
                        }
                        Err(e) => return Err(e),
                    }
                }
                _ => unreachable!(),
            };
            let actual = server.1;
            if let Target::ServeUsbNetwork(_) = &target {
                let shown = actual.ip().to_string();
                self.edit(|s| {
                    s.listen_addr = format!("{shown}:{}", actual.port());
                });
                // Discovery is auxiliary: a failure to open the announcement
                // socket must never block the verified QUIC listener.
                _usb_discovery = self.platform.announce_usb(actual).ok();
            }
            wifi_listener = Some(server);
        }
        loop {
            let cached = self.trusted_secret().map(|(s, _)| s);
            let expected_pin = if cached.is_some() {
                self.trusted_secret().and_then(|(_, p)| p)
            } else {
                None
            };
            let identity = self.identity.lock().unwrap().clone();
            let reconnect = resume.is_some();
            if let Some(t) = resume {
                if Instant::now().duration_since(t) >= Duration::from_secs(30) {
                    bail!("link.recovery_expired")
                }
                let secs = 1u64 << tries.min(3);
                tries += 1;
                tokio::select! {_=sleep(Duration::from_secs(secs).min(Duration::from_secs(30).saturating_sub(t.elapsed())))=>(),a=rx.recv()=>if !matches!(a,Some(Action::Request)){return Ok(())}}
                if t.elapsed() >= Duration::from_secs(30) {
                    bail!("link.recovery_expired")
                }
            }
            if cached.is_none() && created.elapsed() >= Duration::from_secs(120) {
                bail!("pair.code_expired")
            }
            let secret = match &cached {
                Some(k) => k.clone(),
                None => Zeroizing::new(if pc { pin.as_bytes() } else { code.as_bytes() }.to_vec()),
            };
            ensure!(
                cached.is_some() || (secret.len() == 8 && secret.iter().all(u8::is_ascii_digit)),
                "pair.code_format"
            );
            let setup = async {
                let (pending, owner, listener) = match &target {
                    Target::ServeUsbAdb => {
                        let (server, ports) = Listener::usb(&identity, expected_pin).await?;
                        let owner = self.platform.reverse(ports)?;
                        self.listening(&pin, created, cached.is_some(), reconnect);
                        let pending = server.accept().await?;
                        (pending, Some(owner), Some(server))
                    }
                    Target::ServeWifi(_) => {
                        let (server, actual) =
                            wifi_listener.as_ref().context("link.listener_missing")?;
                        let owner = self.platform.publish(*actual)?;
                        self.listening(&pin, created, cached.is_some(), reconnect);
                        let pending = server.accept().await?;
                        drop(owner);
                        (pending, None, None)
                    }
                    Target::ServeUsbNetwork(bind) => {
                        let (server, actual) =
                            wifi_listener.as_ref().context("link.listener_missing")?;
                        // USB network never publishes DNS-SD and never uses ADB.
                        let _ = bind;
                        self.listening(&pin, created, cached.is_some(), reconnect);
                        let pending = server.accept().await?;
                        // Re-check the actual peer address against the selected
                        // verified USB adapter before authentication or audio.
                        self.platform
                            .verify_usb_network(*actual, pending.remote_addr())
                            .map_err(anyhow::Error::msg)?;
                        (pending, None, None)
                    }
                    Target::PhoneUsbAdb => {
                        let mut got = None;
                        for port in PORTS {
                            if let Ok(Ok(p)) = timeout(
                                Duration::from_millis(900),
                                connect_usb(port, &identity, expected_pin),
                            )
                            .await
                            {
                                got = Some(p);
                                break;
                            }
                        }
                        (got.context("usb.channel_missing")?, None, None)
                    }
                    Target::PhoneWifi(addr) => (
                        connect_wifi(*addr, &identity, expected_pin).await?,
                        None,
                        None,
                    ),
                    Target::PhoneUsbNetwork { remote, bind } => (
                        connect_usb_network(*remote, *bind, &identity, expected_pin).await?,
                        None,
                        None,
                    ),
                };
                self.edit(|s| s.phase = Phase::Pairing);
                let device_name = self.platform.device_name();
                let verified = timeout(
                    Duration::from_secs(5),
                    pending.authenticate_with_name(pc, &secret, &device_name),
                )
                .await?
                .context("pair.failed")?;
                Ok::<_, anyhow::Error>((verified, owner, listener))
            };
            let max = if reconnect {
                Duration::from_secs(4)
            } else if pc {
                Duration::from_secs(120).saturating_sub(created.elapsed())
            } else {
                Duration::from_secs(10)
            };
            let res = tokio::select! {
            s=timeout(max,setup)=>s.context("link.timeout").and_then(|v|v),
            _=rx.recv()=>return Ok(())
            };
            let (verified, _owner, _listener) = match res {
                Ok(v) => v,
                Err(_) if reconnect => {
                    self.edit(|s| s.phase = Phase::Recovering);
                    continue;
                }
                Err(_) if pc && self.snapshot().phase == Phase::Pairing && cached.is_none() => {
                    attempts += 1;
                    if attempts >= 5 {
                        self.edit(|s| {
                            s.code.clear();
                            s.phase = Phase::Connecting;
                            s.notice_code = "pair.too_many".into();
                        });
                        tokio::select! {_=sleep(Duration::from_secs(30))=>(),_=rx.recv()=>return Ok(())}
                        attempts = 0;
                        created = Instant::now();
                        pin = Zeroizing::new(format!(
                            "{:08}",
                            rand::thread_rng().gen_range(0..100_000_000)
                        ));
                    } else {
                        self.edit(|s| {
                            s.phase = Phase::Connecting;
                            s.notice_code = "pair.code_invalid".into();
                        });
                    }
                    continue;
                }
                Err(e) => return Err(e),
            };
            self.edit(|s| s.peer_name = verified.peer_name.clone());
            if pc && cached.is_none() {
                self.edit(|s| {
                    s.phase = Phase::Confirm;
                    s.notice_code = "pair.confirm".into();
                    s.code.clear()
                });
                let left = Duration::from_secs(120).saturating_sub(created.elapsed());
                if !matches!(timeout(left, rx.recv()).await, Ok(Some(Action::Allow))) {
                    return Ok(());
                }
            }
            let key = verified.key.clone();
            let peer_pin = verified.peer_pin;
            if cached.is_some() && expected_pin.is_some_and(|pin| pin != peer_pin) {
                bail!("pair.key_changed")
            }
            let link = tokio::select! {
            result=timeout(Duration::from_secs(120),verified.confirm())=>result.context("pair.confirm_timeout")??,
            _=rx.recv()=>return Ok(())
            };
            if cached.is_none() || expected_pin.is_none() {
                self.establish_trust(key, peer_pin);
                if let Some((listener, _)) = &wifi_listener {
                    listener.set_expected_peer(Some(peer_pin));
                }
            } else if link.peer_pin != peer_pin {
                bail!("pair.second_channel_key_mismatch")
            }
            let exchange = (link.extension, link.max_live, link.summaries);
            let sid = self.session_counter.fetch_add(1, Ordering::AcqRel);
            {
                let mut c = self.consent.lock().unwrap();
                c.grants = [None, None];
                self.edit(|s| {
                    s.session = sid;
                    let e = s.consent_epoch.wrapping_add(1);
                    s.consent_epoch = e;
                    s.extension = exchange.0;
                    s.summaries = exchange.2;
                    s.duplex_capable = exchange.0 && exchange.1 >= 2;
                    s.duplex_active = false;
                    s.pending_add = None;
                    s.pending_intent = None;
                    s.mic.consent_epoch = e;
                    s.speakers.consent_epoch = e;
                    s.mic.purpose = 1;
                    s.speakers.purpose = 1;
                    s.mic.request_id = 0;
                    s.speakers.request_id = 0;
                    s.mic.stream = 0;
                    s.speakers.stream = 0;
                    s.mic.notice_code.clear();
                    s.speakers.notice_code.clear();
                    if reconnect {
                        let p = s.speakers.phase;
                        let _ = p;
                        s.mic.phase = Phase::Muted;
                        s.speakers.phase = Phase::Paused;
                        s.phase = if s.mode == Mode::Mic {
                            Phase::Muted
                        } else {
                            Phase::Paused
                        };
                    } else {
                        s.mic.phase = Phase::Ready;
                        s.speakers.phase = Phase::Ready;
                        s.phase = Phase::Ready;
                    }
                    s.notice_code.clear();
                    s.notice_arg.clear();
                    s.code.clear();
                    s.clear_meter();
                    s.mic.clear_meter();
                    s.speakers.clear_meter();
                    s.session_completion = SessionCompletion::None;
                    for d in [&mut s.mic, &mut s.speakers] {
                        d.summary = None;
                        d.summary_final = false;
                        d.summary_from_peer = false;
                        d.boundary = 0;
                    }
                    s.outgoing = false;
                    s.requested = false;
                    s.test_requested = false;
                });
            }
            self.profile_note_confirmed(transport);
            if pc && leases[s_mode_index(&self.snapshot())].is_none() {
                let selected = self.snapshot().mode;
                match self.platform.route(selected, self.audio.clone()) {
                    Ok(owner) => leases[selected.index()] = Some(owner),
                    // The protected channel can stay open even when the PC audio
                    // route is missing: show the exact unavailable route instead
                    // of dropping trust/connection, and never synthesize audio.
                    Err(err) => {
                        self.edit(|s| {
                            s.notice_code = err.code().into();
                            s.notice_arg.clear();
                        });
                    }
                }
            }
            let result = stream::run(self, pc, transport, link, rx, leases).await;
            self.audio.shut_all();
            self.audio.purge_all();
            self.probe.lock().unwrap().clear();
            self.platform.cancel_probe();
            self.edit(|s| {
                s.mic.phase = Phase::Idle;
                s.speakers.phase = Phase::Idle;
                s.duplex_active = false;
            });
            match result {
                Ok(()) => return Ok(()),
                Err(e) if self.trusted_secret().is_none() => return Err(e),
                Err(e) => {
                    resume = Some(Instant::now());
                    tries = 0;
                    self.revoke_consent();
                    let code = fault_code(&e, "link.recovering");
                    self.edit(|s| {
                        s.phase = Phase::Recovering;
                        s.notice_code = code;
                        s.notice_arg.clear();
                        s.clear_meter();
                        s.clear_direction_meter(Mode::Mic);
                        s.clear_direction_meter(Mode::Speakers);
                        s.stream = 0;
                        s.session = 0;
                        s.duplex_active = false;
                        s.pending_add = None;
                        s.pending_intent = None;
                        s.mic.phase = Phase::Idle;
                        s.speakers.phase = Phase::Idle;
                    });
                }
            }
        }
    }
    fn listening(&self, pin: &str, start: Instant, trusted: bool, reconnect: bool) {
        self.edit(|s| {
            s.phase = if reconnect {
                Phase::Recovering
            } else {
                Phase::Listening
            };
            s.seconds_left = 120u32.saturating_sub(start.elapsed().as_secs() as u32);
            s.code = if trusted { String::new() } else { pin.into() }
        })
    }
}
fn s_mode_index(s: &Snapshot) -> usize {
    s.mode.index()
}
/// Map internal error markers/codes to a stable catalog key. Never exposes
/// raw platform errors, paths, addresses or secrets to the UI/report.
pub(crate) fn fault_code(err: &anyhow::Error, _current: &str) -> String {
    let text = err.to_string();
    fault_code_from_str(&text)
}
pub(crate) fn fault_code_from_str(text: &str) -> String {
    if text.contains("incompatible transport")
        || text.contains("incompatible summary capabilities")
        || text.contains("incompatible P1 capabilities")
        || text.contains("invalid HELLO")
    {
        return "pair.mismatch".into();
    }
    for key in [
        "link.recovery_expired",
        "link.timeout",
        "link.listener_missing",
        "link.recovering",
        "link.closed",
        "pair.code_expired",
        "pair.code_format",
        "pair.too_many",
        "pair.code_invalid",
        "pair.confirm",
        "pair.confirm_timeout",
        "pair.key_changed",
        "pair.failed",
        "pair.second_channel_key_mismatch",
        "pair.mismatch",
        "pair.limit",
        "pair.remove_pending",
        "pair.corrupt",
        "pair.future_schema",
        "pair.confirm_again",
        "pair.unknown",
        "pair.secret_missing",
        "storage.unavailable",
        "storage.corrupt",
        "conn.manual_address",
        "usb.channel_missing",
        "usb_net.waiting",
        "usb_net.unverified",
        "usb_net.multiple",
        "usb_net.lost",
        "usb_net.port_busy",
        "usb_net.permission",
        "net.loopback",
        "net.multicast",
        "net.broadcast",
        "net.unspecified",
        "net.not_local",
        "net.own_address",
        "net.outside_subnet",
        "net.ambiguous_subnet",
        "net.gateway_route",
        "net.vpn_route",
        "net.permission",
        "route.access_denied",
        "route.missing",
        "route.version",
        "route.busy",
        "route.service_stopped",
        "route.device_lost",
        "route.failed",
        "resource.close_rejected",
        "audio.cancelled",
        "control.timeout",
        "control.invalid",
        "probe.no_output",
        "probe.denied",
        "probe.failed",
    ] {
        if text.contains(key) {
            return key.into();
        }
    }
    "link.error".into()
}
fn fault_code_from_result(result: &Result<()>) -> &'static str {
    match result {
        Ok(()) => "",
        Err(e) => {
            let text = e.to_string();
            match fault_code_from_str(&text).as_str() {
                "route.missing" => "route.missing",
                "resource.close_rejected" => "resource.close_rejected",
                _ => "link.closed",
            }
        }
    }
}

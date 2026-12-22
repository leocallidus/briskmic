//! Strict, private local history schema version 1. Only whitelisted numeric
//! fields and bounded enums/version strings are stored; no PCM, names,
//! addresses, keys, profile IDs or free-form errors can appear in a record.
use bm_domain::{
    DelayBoundary, DelayStats, Mode, SUMMARY_FLAG_LOST_OBS, SessionCompletion, SessionSummary,
    Snapshot, TransportKind,
};
use serde::{Deserialize, Serialize};

pub const HISTORY_SCHEMA: u32 = 1;
pub const METHODS_VERSION: u32 = 1;
pub const BM1_VERSION: u32 = 1;
pub const MAX_RECORDS: usize = 100;
pub const MAX_RECORD_BYTES: usize = 32 * 1024;
pub const MAX_HISTORY_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_ERROR_KINDS: usize = 32;
pub const MAX_SAVED_UTC: i64 = 4_102_444_800; // 2100-01-01T00:00:00Z

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsFamily {
    Linux,
    Windows,
    Android,
    Unknown,
}
impl OsFamily {
    pub fn current() -> Self {
        if cfg!(target_os = "linux") {
            Self::Linux
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::Unknown
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteClass {
    BuiltInSpeaker,
    Wired,
    UsbAudio,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureKind {
    CurrentSlice,
    Completed,
    Interrupted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedConditions {
    pub app_version: String,
    pub os_family: OsFamily,
    pub bm1_version: u32,
    pub methods_version: u32,
    pub transport: Option<TransportKind>,
    pub duplex: bool,
    pub capture: CaptureKind,
    pub summaries_negotiated: bool,
}
impl SavedConditions {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if !valid_version(&self.app_version) {
            return Err(HistoryError::Invalid("conditions.app_version"));
        }
        if self.bm1_version != BM1_VERSION || self.methods_version != METHODS_VERSION {
            return Err(HistoryError::Invalid("conditions.version"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatKind {
    Pcm16Le,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioFormat {
    pub encoding: FormatKind,
    pub sample_rate: u32,
    pub channels: u8,
    pub block_us: u32,
}
impl AudioFormat {
    pub fn for_mode(mode: Mode) -> Self {
        Self {
            encoding: FormatKind::Pcm16Le,
            sample_rate: 48_000,
            channels: 2,
            block_us: 5_000,
        }
        .with_channels(mode)
    }
    fn with_channels(mut self, mode: Mode) -> Self {
        self.channels = if mode == Mode::Mic { 1 } else { 2 };
        self
    }
    pub fn validate(&self, mode: Mode) -> Result<(), HistoryError> {
        if self.encoding != FormatKind::Pcm16Le
            || self.sample_rate != 48_000
            || self.channels != if mode == Mode::Mic { 1 } else { 2 }
            || self.block_us != 5_000
        {
            return Err(HistoryError::Invalid("format"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IncompleteReason {
    FinalMissing,
    PartnerUnsupported,
    SourceInterrupted,
    LostObservations,
    RouteChanged,
    Interrupted,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDirection {
    pub direction: Mode,
    pub format: AudioFormat,
    pub route_class: Option<RouteClass>,
    pub summary: SessionSummary,
    pub incomplete_reason: Option<IncompleteReason>,
}
impl SavedDirection {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if self.summary.direction != self.direction {
            return Err(HistoryError::Invalid("direction.role"));
        }
        self.summary
            .validate()
            .map_err(|_| HistoryError::Invalid("direction.summary"))?;
        self.format.validate(self.direction)?;
        if self.summary.expected == 0 || self.summary.stream_count == 0 {
            return Err(HistoryError::Invalid("direction.empty"));
        }
        Ok(())
    }
    /// Explicit slices are valid comparable observations even though their
    /// stream is still live; completed recordings require a final summary.
    pub fn comparable(&self, capture: CaptureKind) -> bool {
        if self.incomplete_reason.is_some() || self.summary.flags & SUMMARY_FLAG_LOST_OBS != 0 {
            return false;
        }
        if self.summary.missing > self.summary.expected || self.summary.expected == 0 {
            return false;
        }
        match capture {
            CaptureKind::CurrentSlice => true,
            CaptureKind::Completed => self.summary.final_stream,
            CaptureKind::Interrupted => false,
        }
    }
    pub fn is_incomplete(&self, capture: CaptureKind) -> bool {
        !self.comparable(capture)
            || self.incomplete_reason.is_some()
            || (capture == CaptureKind::Completed && !self.summary.final_stream)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    RouteMissing,
    RouteVersion,
    RouteAccess,
    RouteBusy,
    LinkLost,
    LinkTimeout,
    RecoveryExpired,
    ResourceRejected,
    ControlTimeout,
    ControlInvalid,
    SourceInterrupted,
    StorageFailure,
    CodeExpired,
    PairRejected,
    Other,
}
impl ErrorCode {
    pub const fn code(self) -> &'static str {
        match self {
            Self::RouteMissing => "route.missing",
            Self::RouteVersion => "route.version",
            Self::RouteAccess => "route.access_denied",
            Self::RouteBusy => "route.busy",
            Self::LinkLost => "link.closed",
            Self::LinkTimeout => "link.timeout",
            Self::RecoveryExpired => "link.recovery_expired",
            Self::ResourceRejected => "resource.close_rejected",
            Self::ControlTimeout => "control.timeout",
            Self::ControlInvalid => "control.invalid",
            Self::SourceInterrupted => "source.interrupted",
            Self::StorageFailure => "storage.unavailable",
            Self::CodeExpired => "pair.code_expired",
            Self::PairRejected => "pair.rejected",
            Self::Other => "other",
        }
    }
    pub fn from_notice(code: &str) -> Option<Self> {
        let map = match code {
            "route.missing" => Self::RouteMissing,
            "route.version" => Self::RouteVersion,
            "route.access_denied" | "route.service_stopped" | "route.failed" => Self::RouteAccess,
            "route.busy" | "route.device_lost" => Self::RouteBusy,
            "link.closed" | "link.error" | "usb_net.lost" | "usb_net.unverified" => Self::LinkLost,
            "link.timeout" | "audio.request_timeout" | "audio.prepare_timeout" => Self::LinkTimeout,
            "link.recovery_expired" => Self::RecoveryExpired,
            "resource.close_rejected" => Self::ResourceRejected,
            "control.timeout" => Self::ControlTimeout,
            "control.invalid" => Self::ControlInvalid,
            "storage.unavailable" | "storage.corrupt" => Self::StorageFailure,
            "pair.code_expired" => Self::CodeExpired,
            "pair.failed" | "pair.key_changed" | "pair.too_many" | "pair.code_invalid" => {
                Self::PairRejected
            }
            _ => return None,
        };
        Some(map)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorCount {
    pub code: ErrorCode,
    pub count: u32,
}
impl ErrorCount {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if self.count == 0 || self.count > 1_000_000 {
            return Err(HistoryError::Invalid("error.count"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedPayload {
    pub conditions: SavedConditions,
    pub mic: Option<SavedDirection>,
    pub speakers: Option<SavedDirection>,
    pub errors: Vec<ErrorCount>,
}
impl SavedPayload {
    pub fn validate(&self) -> Result<(), HistoryError> {
        self.conditions.validate()?;
        if self.mic.is_none() && self.speakers.is_none() {
            return Err(HistoryError::NoWorkingData);
        }
        if let Some(d) = &self.mic {
            if d.direction != Mode::Mic {
                return Err(HistoryError::Invalid("directions.duplicate"));
            }
            d.validate()?;
        }
        if let Some(d) = &self.speakers {
            if d.direction != Mode::Speakers {
                return Err(HistoryError::Invalid("directions.duplicate"));
            }
            d.validate()?;
        }
        if self.errors.len() > MAX_ERROR_KINDS {
            return Err(HistoryError::Invalid("errors.count"));
        }
        for e in &self.errors {
            e.validate()?;
        }
        Ok(())
    }
    pub fn direction(&self, mode: Mode) -> Option<&SavedDirection> {
        match mode {
            Mode::Mic => self.mic.as_ref(),
            Mode::Speakers => self.speakers.as_ref(),
        }
    }
    pub fn directions(&self) -> Vec<Mode> {
        let mut out = Vec::new();
        if self.mic.is_some() {
            out.push(Mode::Mic);
        }
        if self.speakers.is_some() {
            out.push(Mode::Speakers);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedShell {
    pub schema: u32,
    pub id: String,
    pub saved_order: u64,
    pub saved_at_utc: i64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSession {
    pub shell: SavedShell,
    pub payload: SavedPayload,
}
impl SavedSession {
    pub fn validate(&self) -> Result<(), HistoryError> {
        if self.shell.schema > HISTORY_SCHEMA {
            return Err(HistoryError::FutureSchema(self.shell.schema as u64));
        }
        if self.shell.schema != HISTORY_SCHEMA {
            return Err(HistoryError::Corrupt);
        }
        if !valid_record_id(&self.shell.id) {
            return Err(HistoryError::Invalid("shell.id"));
        }
        if self.shell.saved_order == 0 {
            return Err(HistoryError::Invalid("shell.order"));
        }
        if !(0..=MAX_SAVED_UTC).contains(&self.shell.saved_at_utc) {
            return Err(HistoryError::Invalid("shell.time"));
        }
        self.payload.validate()?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryError {
    LimitReached,
    RecordTooLarge,
    HistoryTooLarge,
    NoWorkingData,
    PeerUnsupported,
    Invalid(&'static str),
    Corrupt,
    FutureSchema(u64),
    NotFound,
    RevisionConflict,
    Io,
}
impl HistoryError {
    pub fn code(self) -> &'static str {
        match self {
            Self::LimitReached => "history.full",
            Self::RecordTooLarge => "history.too_large",
            Self::HistoryTooLarge => "history.full",
            Self::NoWorkingData => "history.no_data",
            Self::PeerUnsupported => "history.peer_unsupported",
            Self::Invalid(_) | Self::Corrupt => "history.corrupt",
            Self::FutureSchema(_) => "history.future_schema",
            Self::NotFound => "history.not_found",
            Self::RevisionConflict => "history.conflict",
            Self::Io => "storage.unavailable",
        }
    }
}
impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl std::error::Error for HistoryError {}

pub fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 32
        && v.bytes()
            .all(|b| b.is_ascii_digit() || b == b'.' || b == b'-')
        && v.bytes().any(|b| b.is_ascii_digit())
}
pub fn valid_record_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn new_record_id() -> Result<String, HistoryError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| HistoryError::Corrupt)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

pub fn draft_from_snapshot(
    s: &Snapshot,
    capture: CaptureKind,
    app_version: &str,
    now_utc: i64,
) -> Result<SavedPayload, HistoryError> {
    if !valid_version(app_version) {
        return Err(HistoryError::Invalid("conditions.app_version"));
    }
    let mut directions = Vec::new();
    for mode in [Mode::Mic, Mode::Speakers] {
        let d = s.direction(mode);
        let Some(mut summary) = d.summary.clone() else {
            continue;
        };
        if summary.expected == 0 || summary.stream_count == 0 {
            continue;
        }
        if capture == CaptureKind::CurrentSlice {
            // The record is explicitly a slice; keep the live stream final flag
            // as received and let CaptureKind::CurrentSlice govern comparability.
        }
        let mut incomplete_reason = None;
        if !d.summary_final && capture != CaptureKind::CurrentSlice {
            incomplete_reason = Some(IncompleteReason::FinalMissing);
        }
        if d.summary_from_peer && !d.summary_final {
            incomplete_reason = Some(IncompleteReason::FinalMissing);
        }
        if summary.flags & SUMMARY_FLAG_LOST_OBS != 0 {
            incomplete_reason.get_or_insert(IncompleteReason::LostObservations);
        }
        if summary.flags & bm_domain::SUMMARY_FLAG_SOURCE_INTERRUPT != 0 {
            incomplete_reason.get_or_insert(IncompleteReason::SourceInterrupted);
        }
        if capture == CaptureKind::Interrupted {
            incomplete_reason.get_or_insert(IncompleteReason::Interrupted);
        }
        if incomplete_reason.is_some() {
            summary.flags |= SUMMARY_FLAG_LOST_OBS;
        }
        directions.push(SavedDirection {
            direction: mode,
            format: AudioFormat::for_mode(mode),
            route_class: None,
            summary,
            incomplete_reason,
        });
    }
    if directions.is_empty() {
        if !s.summaries && (s.mic.phase.active() || s.speakers.phase.active()) {
            return Err(HistoryError::PeerUnsupported);
        }
        return Err(HistoryError::NoWorkingData);
    }
    let mut errors = Vec::new();
    let mut notices = vec![s.notice_code.as_str()];
    for mode in [Mode::Mic, Mode::Speakers] {
        notices.push(s.direction(mode).notice_code.as_str());
    }
    for notice in notices {
        if notice.is_empty() {
            continue;
        }
        let Some(code) = ErrorCode::from_notice(notice) else {
            continue;
        };
        if let Some(e) = errors.iter_mut().find(|e: &&mut ErrorCount| e.code == code) {
            e.count = e.count.saturating_add(1);
        } else if errors.len() < MAX_ERROR_KINDS {
            errors.push(ErrorCount { code, count: 1 });
        }
    }
    let mut mic = None;
    let mut speakers = None;
    for dir in directions {
        match dir.direction {
            Mode::Mic => mic = Some(dir),
            Mode::Speakers => speakers = Some(dir),
        }
    }
    let payload = SavedPayload {
        conditions: SavedConditions {
            app_version: app_version.to_string(),
            os_family: OsFamily::current(),
            bm1_version: BM1_VERSION,
            methods_version: METHODS_VERSION,
            transport: Some(s.transport),
            duplex: s.duplex_active
                || s.duplex_capable && s.mic.summary.is_some() && s.speakers.summary.is_some(),
            capture,
            summaries_negotiated: s.summaries,
        },
        mic,
        speakers,
        errors,
    };
    payload.validate()?;
    let _ = now_utc;
    Ok(payload)
}

pub fn boundary_available(d: &DelayStats) -> bool {
    d.n > 0 && d.p50_us.is_some() && d.p95_us.is_some() && d.max_us.is_some()
}

pub fn stats_for(summary: &SessionSummary, boundary: DelayBoundary) -> &DelayStats {
    match boundary {
        DelayBoundary::App => &summary.app,
        DelayBoundary::System => &summary.system,
    }
}

/// Convert local engine completion to capture kind. While online the user is
/// saving an explicit slice; after disconnect the last summary is completed or
/// interrupted according to the recorded session completion.
pub fn capture_for_snapshot(s: &Snapshot) -> CaptureKind {
    if s.any_online() || s.phase.online() {
        CaptureKind::CurrentSlice
    } else {
        match s.session_completion {
            SessionCompletion::Completed => CaptureKind::Completed,
            SessionCompletion::Interrupted => CaptureKind::Interrupted,
            _ => CaptureKind::Interrupted,
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bm_domain::{DelayStats, DirectionSnapshot};

    pub(crate) fn sample_summary(
        mode: Mode,
        missing: u64,
        p50: i64,
        p95: i64,
        rtt: i64,
    ) -> SessionSummary {
        SessionSummary {
            schema: 1,
            direction: mode,
            final_stream: true,
            active_us: 30_000_000,
            expected: 6000,
            missing,
            underruns: Some(if missing > 10 { 2 } else { 1 }),
            overruns: Some(0),
            fill_us: Some(12_000),
            target_us: Some(15_000),
            jitter_n: 10,
            jitter_p95_us: Some(900),
            target_changes: 1,
            preset_mask: 1,
            flags: 0,
            stream_count: 1,
            app: DelayStats {
                n: 6000 - missing,
                sum_us: ((6000 - missing) as i64) * ((p50 + p95) / 2),
                p50_us: Some(p50),
                p95_us: Some(p95),
                max_us: Some(p95 + 5_000),
            },
            system: DelayStats::default(),
            rtt_n: 10,
            rtt_sum_us: rtt * 10,
            method: 1,
        }
    }

    pub(crate) fn sample_record(
        transport: TransportKind,
        missing: u64,
        p50: i64,
        p95: i64,
        rtt: i64,
    ) -> SavedSession {
        let payload = SavedPayload {
            conditions: SavedConditions {
                app_version: "0.1.0".into(),
                os_family: OsFamily::Linux,
                bm1_version: BM1_VERSION,
                methods_version: METHODS_VERSION,
                transport: Some(transport),
                duplex: false,
                capture: CaptureKind::Completed,
                summaries_negotiated: true,
            },
            mic: Some(SavedDirection {
                direction: Mode::Mic,
                format: AudioFormat::for_mode(Mode::Mic),
                route_class: Some(RouteClass::BuiltInSpeaker),
                summary: sample_summary(Mode::Mic, missing, p50, p95, rtt),
                incomplete_reason: None,
            }),
            speakers: None,
            errors: vec![],
        };
        SavedSession {
            shell: SavedShell {
                schema: HISTORY_SCHEMA,
                id: new_record_id().unwrap(),
                saved_order: 1,
                saved_at_utc: 1_800_000_000,
            },
            payload,
        }
    }

    #[test]
    fn schema_rejects_unknown_fields_free_text_and_markers() {
        let rec = sample_record(TransportKind::WifiLan, 6, 34_000, 52_000, 8_000);
        assert!(rec.validate().is_ok());
        let json = serde_json::to_string(&rec).unwrap();
        // No alias/name/address/key/PCM fields exist in the schema at all.
        for forbidden in [
            "alias",
            "profile",
            "pcm",
            "address",
            "secret",
            "key",
            "notice_code",
        ] {
            assert!(!json.contains(&format!("\"{forbidden}\"")), "{forbidden}");
        }
        let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
        value["payload"]["extra"] = serde_json::json!("SECRET-MARKER");
        assert!(serde_json::from_value::<SavedSession>(value).is_err());
        let mut bad = rec.clone();
        bad.payload.mic.as_mut().unwrap().summary.expected = 0;
        assert!(bad.validate().is_err());
        let mut future = rec.clone();
        future.shell.schema = 2;
        assert_eq!(future.validate(), Err(HistoryError::FutureSchema(2)));
    }

    #[test]
    fn draft_requires_working_position_and_never_converts_missing_to_zero() {
        let mut s = Snapshot::default();
        assert_eq!(
            draft_from_snapshot(&s, CaptureKind::CurrentSlice, "0.1.0", 1),
            Err(HistoryError::NoWorkingData)
        );
        let mut d = DirectionSnapshot::new(Mode::Mic);
        d.summary = Some(sample_summary(Mode::Mic, 6, 34_000, 52_000, 8_000));
        d.summary_final = true;
        s.mic = d;
        let p = draft_from_snapshot(&s, CaptureKind::CurrentSlice, "0.1.0", 1).unwrap();
        assert_eq!(p.directions(), vec![Mode::Mic]);
        let mic = p.direction(Mode::Mic).unwrap();
        assert!((mic.summary.loss_pct().unwrap() - 0.1).abs() < 1e-9);
        assert_eq!(mic.summary.app.n, 5994);
    }
}

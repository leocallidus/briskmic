use serde::{Deserialize, Serialize};

/// Three independent connection methods. The wire/integer code matches BM1
/// `HELLO.body[1]`: 1 = USB with ADB, 2 = Wi-Fi/local LAN, 3 = USB without
/// debugging (verified USB network path over QUIC).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum TransportKind {
    UsbAdb = 1,
    #[default]
    WifiLan = 2,
    UsbNetwork = 3,
}
impl TransportKind {
    pub fn code(self) -> i64 {
        self as i64
    }
    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            1 => Some(Self::UsbAdb),
            2 => Some(Self::WifiLan),
            3 => Some(Self::UsbNetwork),
            _ => None,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::UsbAdb => "usb_adb",
            Self::WifiLan => "wifi_lan",
            Self::UsbNetwork => "usb_network",
        }
    }
    /// Only the legacy explicit ADB scenario may launch ADB, its server or RSA.
    pub fn needs_adb(self) -> bool {
        self == Self::UsbAdb
    }
    /// Android local-network permission applies to Wi-Fi and direct USB UDP.
    pub fn needs_lan_permission(self) -> bool {
        matches!(self, Self::WifiLan | Self::UsbNetwork)
    }
    pub fn uses_quic(self) -> bool {
        matches!(self, Self::WifiLan | Self::UsbNetwork)
    }
    pub fn allows_dns_sd(self) -> bool {
        self == Self::WifiLan
    }
    pub fn wired(self) -> bool {
        matches!(self, Self::UsbAdb | Self::UsbNetwork)
    }
    pub fn initial_target_ms(self, profile: i32) -> u32 {
        match (profile, self.wired()) {
            (2, true) => 5,
            (2, false) => 10,
            (3, true) => 25,
            (3, false) => 35,
            (_, true) => 10,
            (_, false) => 15,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Mode {
    #[default]
    Mic = 1,
    Speakers = 2,
}
impl Mode {
    pub fn source(self, pc: bool) -> bool {
        pc == (self == Self::Speakers)
    }
    pub fn index(self) -> usize {
        match self {
            Self::Mic => 0,
            Self::Speakers => 1,
        }
    }
    pub fn other(self) -> Self {
        match self {
            Self::Mic => Self::Speakers,
            Self::Speakers => Self::Mic,
        }
    }
    pub fn code(self) -> i64 {
        self as i64
    }
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Connecting,
    Pairing,
    Confirm,
    Ready,
    Preparing,
    Waiting,
    Live,
    Stopping,
    Muted,
    Paused,
    Testing,
    Review,
    Recovering,
    Held,
    Failed,
}
impl Phase {
    pub fn online(self) -> bool {
        matches!(
            self,
            Self::Ready
                | Self::Preparing
                | Self::Waiting
                | Self::Live
                | Self::Stopping
                | Self::Muted
                | Self::Paused
                | Self::Testing
                | Self::Review
        )
    }
    pub fn active(self) -> bool {
        matches!(
            self,
            Self::Preparing | Self::Waiting | Self::Live | Self::Testing | Self::Stopping
        )
    }
    pub fn busy(self) -> bool {
        self.active() || self == Self::Review
    }
    /// Explicit phase code carried by P1 DIR_STATE / used in diagnostics.
    pub fn code(self) -> i64 {
        match self {
            Self::Idle => 0,
            Self::Listening => 1,
            Self::Connecting => 2,
            Self::Pairing => 3,
            Self::Confirm => 4,
            Self::Ready => 5,
            Self::Preparing => 6,
            Self::Waiting => 7,
            Self::Live => 8,
            Self::Stopping => 9,
            Self::Muted => 10,
            Self::Paused => 11,
            Self::Testing => 12,
            Self::Review => 13,
            Self::Recovering => 14,
            Self::Held => 15,
            Self::Failed => 16,
        }
    }
}
#[derive(Debug, Clone)]
pub enum Action {
    Allow,
    Disconnect,
    Start,
    Request,
    Stop,
    Test,
    FinishTest,
    Replay,
    Change(Mode),
    Gain(i32),
    Volume(i32),
    Profile(i32),
    Forget,
    Fault(String),
    /// Reported by the Android audio worker after AudioRecord/AudioTrack release.
    ResourceClosed(u64),
    // P1 direction-addressed commands. None of these is a toggle.
    StopDirection(Mode),
    StopAll,
    SelectSingle(Mode),
    AddDirection(Mode),
    CancelDirection(Mode),
    /// Phone answer to a PC `INTENT` (or vice versa): accept an add for one direction.
    IntentReply {
        request: u64,
        direction: Mode,
        purpose: i64,
    },
    /// Local Android route re-evaluation: generation, eligible and reason code.
    RouteChanged {
        generation: i64,
        eligible: bool,
        reason: i64,
    },
    /// Local Android readiness for a direction (gate/stream changed externally).
    DirectionLifecycle(Mode),
    /// Internal: an Android consent token was consumed and queued one start.
    StartGranted(Mode, i64),
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Settings {
    pub gain: i32,
    pub volume: i32,
    pub profile: i32,
}
impl Settings {
    pub fn initial() -> Self {
        Self {
            gain: 0,
            volume: 80,
            profile: 1,
        }
    }
    pub fn update(&mut self, which: i64, value: i64) -> bool {
        match (which, value) {
            (1, -12..=24) => self.gain = value as i32,
            (2, 0..=100) => self.volume = value as i32,
            (3, 1..=3) => self.profile = value as i32,
            _ => return false,
        }
        true
    }
    pub fn get(&self, which: i64) -> i64 {
        match which {
            1 => self.gain as i64,
            2 => self.volume as i64,
            3 => self.profile as i64,
            _ => 0,
        }
    }
}

/// One direction's independent state. Mic and Speakers each own an ID,
/// consent epoch, statistics window, meter, timers and phased lifecycle.
/// Completion of the last observed connection. `None` while never connected or
/// while the current connection is still open. `Slice` is only used by the
/// explicit save-preview command.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionCompletion {
    #[default]
    None,
    Slice,
    Completed,
    Interrupted,
}

/// Measurement boundary carried by cumulative summaries. Code 1 = full
/// system path with verified timestamps, 2 = between applications, 0 = none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum DelayBoundary {
    System = 1,
    App = 2,
}
impl DelayBoundary {
    pub fn code(self) -> i64 {
        self as i64
    }
    pub fn from_code(code: i64) -> Option<Self> {
        match code {
            1 => Some(Self::System),
            2 => Some(Self::App),
            _ => None,
        }
    }
}

/// Cumulative delay aggregates for one measurement boundary. Counts and sums
/// are stored separately from quantiles; an unavailable quantile is `None`,
/// never zero.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayStats {
    pub n: u64,
    pub sum_us: i64,
    pub p50_us: Option<i64>,
    pub p95_us: Option<i64>,
    pub max_us: Option<i64>,
}
impl DelayStats {
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    pub fn mean_us(&self) -> Option<i64> {
        (self.n > 0).then(|| self.sum_us / self.n as i64)
    }
}

pub const SUMMARY_FLAG_LOST_OBS: u32 = 1;
pub const SUMMARY_FLAG_ROUTE_CHANGE: u32 = 2;
pub const SUMMARY_FLAG_DUPLEX: u32 = 4;
pub const SUMMARY_FLAG_SOURCE_INTERRUPT: u32 = 8;
pub const SUMMARY_MAX_US: i64 = 2_000_000;
pub const SUMMARY_HIST_STEP_US: i64 = 250;

/// Cumulative receiver-side summary of one direction for the whole session.
/// The same structure is encoded in BM1 `SESSION_STATS` (keys 0..28) and stored
/// in a local history record without the network envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    pub schema: u16,
    pub direction: Mode,
    pub final_stream: bool,
    pub active_us: i64,
    pub expected: u64,
    pub missing: u64,
    pub underruns: Option<u64>,
    pub overruns: Option<u64>,
    pub fill_us: Option<i64>,
    pub target_us: Option<i64>,
    pub jitter_n: u64,
    pub jitter_p95_us: Option<i64>,
    pub target_changes: u64,
    pub preset_mask: u32,
    pub flags: u32,
    pub stream_count: u32,
    pub app: DelayStats,
    pub system: DelayStats,
    pub rtt_n: u64,
    pub rtt_sum_us: i64,
    pub method: u32,
}
impl Default for SessionSummary {
    fn default() -> Self {
        Self {
            schema: 1,
            direction: Mode::Mic,
            final_stream: false,
            active_us: 0,
            expected: 0,
            missing: 0,
            underruns: None,
            overruns: None,
            fill_us: None,
            target_us: None,
            jitter_n: 0,
            jitter_p95_us: None,
            target_changes: 0,
            preset_mask: 0,
            flags: 0,
            stream_count: 0,
            app: DelayStats::default(),
            system: DelayStats::default(),
            rtt_n: 0,
            rtt_sum_us: 0,
            method: 1,
        }
    }
}
impl SessionSummary {
    pub fn loss_fraction(&self) -> Option<(u64, u64)> {
        (self.expected > 0).then_some((self.missing, self.expected))
    }
    pub fn loss_pct(&self) -> Option<f64> {
        let (m, e) = self.loss_fraction()?;
        Some(100.0 * m as f64 / e as f64)
    }
    pub fn complete_for_compare(&self) -> bool {
        self.final_stream
            && self.flags & SUMMARY_FLAG_LOST_OBS == 0
            && self.expected > 0
            && self.missing <= self.expected
    }
    /// Structural checks shared by wire decode, storage load and comparison.
    /// Does not mutate invalid values into zero.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema != 1 {
            return Err("summary.schema");
        }
        if self.active_us < 0
            || self.missing > self.expected
            || self.expected == 0 && (self.missing != 0 || self.active_us != 0)
        {
            return Err("summary.counts");
        }
        if self.expected > 0 && self.active_us < 0 {
            return Err("summary.active");
        }
        if self.expected > 0 && self.active_us == 0 {
            // Synthetic unit tests may supply active_us explicitly; a real
            // working position is at least 1 us.
            return Err("summary.active");
        }
        if self.underruns.is_some_and(|v| v > i64::MAX as u64)
            || self.overruns.is_some_and(|v| v > i64::MAX as u64)
            || self.jitter_n > i64::MAX as u64
        {
            return Err("summary.range");
        }
        if self.fill_us.is_some_and(|v| v < 0) || self.target_us.is_some_and(|v| v < 0) {
            return Err("summary.buffer");
        }
        if self.jitter_n == 0 && self.jitter_p95_us.is_some() {
            return Err("summary.jitter");
        }
        if self.jitter_p95_us.is_some_and(|v| v < 0) {
            return Err("summary.jitter");
        }
        if self.preset_mask & !0b111 != 0 || self.flags & !0b1111 != 0 || self.stream_count == 0 {
            return Err("summary.mask");
        }
        for (boundary, d) in [("app", &self.app), ("system", &self.system)] {
            if d.n > i64::MAX as u64 || d.sum_us < 0 || d.max_us.is_some_and(|v| v < 0) {
                return Err(if boundary == "app" {
                    "summary.app"
                } else {
                    "summary.system"
                });
            }
            if d.n == 0
                && (d.sum_us != 0 || d.p50_us.is_some() || d.p95_us.is_some() || d.max_us.is_some())
            {
                return Err("summary.delay_empty");
            }
            if d.n > 0 {
                let (Some(p50), Some(p95), Some(max)) = (d.p50_us, d.p95_us, d.max_us) else {
                    return Err("summary.delay_quantiles");
                };
                if p50 < 0 || p95 < p50 || max < p95 {
                    return Err("summary.delay_order");
                }
            }
        }
        let measured = self
            .app
            .n
            .checked_add(self.system.n)
            .ok_or("summary.overflow")?;
        if measured > self.expected.saturating_sub(self.missing) {
            return Err("summary.coverage");
        }
        if self.rtt_n == 0 {
            if self.rtt_sum_us != 0 || self.method != 1 {
                return Err("summary.rtt");
            }
        } else if self.rtt_sum_us < 0 || self.rtt_n > i64::MAX as u64 {
            return Err("summary.rtt");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DirectionSnapshot {
    pub direction: Mode,
    pub phase: Phase,
    pub purpose: i64,
    pub request_id: u64,
    pub stream: u64,
    pub consent_epoch: u64,
    pub source_ready: bool,
    pub receiver_ready: bool,
    pub first_frame: bool,
    pub close_confirmed: bool,
    pub notice_code: String,
    pub notice_arg: String,
    pub requested: bool,
    pub outgoing: bool,
    pub test_requested: bool,
    pub peak: f32,
    pub peak_l: f32,
    pub peak_r: f32,
    pub remote_peak: f32,
    pub clipping: bool,
    pub delay: Option<f32>,
    pub average: Option<f32>,
    pub loss: Option<f32>,
    pub fill: u32,
    pub target: u32,
    pub rtt: Option<f32>,
    pub jitter: f32,
    pub underruns: u32,
    pub overruns: u32,
    pub expected: u32,
    pub missing: u32,
    pub warn: bool,
    pub elapsed: u32,
    pub seconds_left: u32,
    pub test_ms: u32,
    pub timeline_generation: u64,
    pub revision: u64,
    /// Cumulative whole-session receiver summary (or the peer's latest
    /// validated SESSION_STATS on the source side). `None` means unavailable,
    /// never zero.
    pub summary: Option<SessionSummary>,
    pub summary_final: bool,
    pub summary_from_peer: bool,
    /// 0 = no estimate, 1 = system path, 2 = between applications.
    pub boundary: u8,
}
impl DirectionSnapshot {
    pub fn new(direction: Mode) -> Self {
        Self {
            direction,
            phase: Phase::Idle,
            purpose: 1,
            request_id: 0,
            stream: 0,
            consent_epoch: 0,
            source_ready: false,
            receiver_ready: false,
            first_frame: false,
            close_confirmed: false,
            notice_code: String::new(),
            notice_arg: String::new(),
            requested: false,
            outgoing: false,
            test_requested: false,
            peak: 0.,
            peak_l: 0.,
            peak_r: 0.,
            remote_peak: 0.,
            clipping: false,
            delay: None,
            average: None,
            loss: None,
            fill: 0,
            target: 0,
            rtt: None,
            jitter: 0.,
            underruns: 0,
            overruns: 0,
            expected: 0,
            missing: 0,
            warn: false,
            elapsed: 0,
            seconds_left: 0,
            test_ms: 0,
            timeline_generation: 0,
            revision: 0,
            summary: None,
            summary_final: false,
            summary_from_peer: false,
            boundary: 0,
        }
    }
    pub fn clear_meter(&mut self) {
        self.rtt = None;
        self.delay = None;
        self.average = None;
        self.loss = None;
        self.peak = 0.;
        self.peak_l = 0.;
        self.peak_r = 0.;
        self.remote_peak = 0.;
        self.fill = 0;
        self.clipping = false;
        self.jitter = 0.;
        self.expected = 0;
        self.missing = 0;
        self.underruns = 0;
        self.overruns = 0;
        self.elapsed = 0;
        self.target = 0;
        self.warn = false;
    }
    pub fn busy(&self) -> bool {
        self.phase.busy()
    }
    pub fn online(&self) -> bool {
        self.phase.online()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    /// JNI snapshot schema version; Kotlin validates it before starting audio.
    pub schema: u32,
    /// Legacy single-direction projection kept in sync with the selected or
    /// active direction for old UI/Android compatibility. New code reads
    /// `mic`/`speakers`.
    pub phase: Phase,
    pub mode: Mode,
    /// Explicit connection method. The old single `wifi` boolean is gone;
    /// compatibility projections derive from this value at their boundary.
    pub transport: TransportKind,
    pub code: String,
    pub notice_code: String,
    pub notice_arg: String,
    pub requested: bool,
    pub outgoing: bool,
    pub test_requested: bool,
    pub stream: u64,
    /// Stable generation of the confirmed connection; unchanged by statistics.
    pub session: u64,
    /// Incremented on every event that must invalidate a pending start consent.
    pub consent_epoch: u64,
    pub settings: Settings,
    pub trusted: bool,
    pub peak: f32,
    pub peak_l: f32,
    pub peak_r: f32,
    pub remote_peak: f32,
    pub clipping: bool,
    pub delay: Option<f32>,
    pub average: Option<f32>,
    pub loss: Option<f32>,
    pub fill: u32,
    pub target: u32,
    pub rtt: Option<f32>,
    pub jitter: f32,
    pub underruns: u32,
    pub overruns: u32,
    pub expected: u32,
    pub missing: u32,
    pub warn: bool,
    pub elapsed: u32,
    pub seconds_left: u32,
    pub test_ms: u32,
    pub generation: u64,
    // P1 fields.
    pub mic: DirectionSnapshot,
    pub speakers: DirectionSnapshot,
    /// Both sides negotiated P1 via HELLO extension bit + valid CAPS/ACK.
    pub extension: bool,
    /// Local policy allows a second explicit direction on this session.
    pub duplex_capable: bool,
    pub duplex_active: bool,
    pub route_generation: i64,
    pub route_eligible: bool,
    pub route_reason: i64,
    pub settings_revision: u64,
    pub pending_add: Option<Mode>,
    pub pending_intent: Option<Mode>,
    pub probe_ready: bool,
    // P2 attempt/profile/path state. Values are local and never sent in BM1.
    pub attempt_generation: u64,
    pub profile_id: String,
    pub profile_alias: String,
    pub profile_revision: u64,
    /// Peer-provided device label from HELLO (phone model on the PC, PC
    /// hostname on the phone). Local/ephemeral, never saved to history.
    pub peer_name: String,
    /// Listening PC address shown to the user (not stored in diagnostics/history).
    pub listen_addr: String,
    /// Both sides negotiated cumulative summaries via HELLO bit 1 and CAPS/ACK.
    pub summaries: bool,
    pub session_completion: SessionCompletion,
}
impl Default for Snapshot {
    fn default() -> Self {
        Self {
            schema: 3,
            phase: Phase::Idle,
            mode: Mode::Mic,
            transport: TransportKind::default(),
            code: String::new(),
            notice_code: String::new(),
            notice_arg: String::new(),
            requested: false,
            outgoing: false,
            test_requested: false,
            stream: 0,
            session: 0,
            consent_epoch: 0,
            settings: Settings::initial(),
            trusted: false,
            peak: 0.,
            peak_l: 0.,
            peak_r: 0.,
            remote_peak: 0.,
            clipping: false,
            delay: None,
            average: None,
            loss: None,
            fill: 0,
            target: 0,
            rtt: None,
            jitter: 0.,
            underruns: 0,
            overruns: 0,
            expected: 0,
            missing: 0,
            warn: false,
            elapsed: 0,
            seconds_left: 0,
            test_ms: 0,
            generation: 0,
            mic: DirectionSnapshot::new(Mode::Mic),
            speakers: DirectionSnapshot::new(Mode::Speakers),
            extension: false,
            duplex_capable: false,
            duplex_active: false,
            route_generation: 0,
            route_eligible: false,
            route_reason: 0,
            settings_revision: 0,
            pending_add: None,
            pending_intent: None,
            probe_ready: false,
            attempt_generation: 0,
            profile_id: String::new(),
            profile_alias: String::new(),
            profile_revision: 0,
            peer_name: String::new(),
            listen_addr: String::new(),
            summaries: false,
            session_completion: SessionCompletion::None,
        }
    }
}
impl Snapshot {
    pub fn direction(&self, mode: Mode) -> &DirectionSnapshot {
        match mode {
            Mode::Mic => &self.mic,
            Mode::Speakers => &self.speakers,
        }
    }
    pub fn direction_mut(&mut self, mode: Mode) -> &mut DirectionSnapshot {
        match mode {
            Mode::Mic => &mut self.mic,
            Mode::Speakers => &mut self.speakers,
        }
    }
    pub fn clear_meter(&mut self) {
        self.rtt = None;
        self.delay = None;
        self.average = None;
        self.loss = None;
        self.peak = 0.;
        self.remote_peak = 0.;
        self.fill = 0;
        self.clipping = false;
        self.jitter = 0.;
        self.expected = 0;
        self.missing = 0;
        self.underruns = 0;
        self.overruns = 0;
        self.elapsed = 0;
        self.target = 0;
        self.warn = false;
    }
    pub fn clear_direction_meter(&mut self, mode: Mode) {
        self.direction_mut(mode).clear_meter();
        if self.mode == mode {
            self.clear_meter();
        }
    }
    /// Bring legacy single-direction fields in line with a chosen direction.
    pub fn project(&mut self, mode: Mode) {
        let d = self.direction(mode).clone();
        self.mode = mode;
        self.phase = d.phase;
        self.requested = d.requested;
        self.outgoing = d.outgoing;
        self.test_requested = d.test_requested;
        self.stream = d.stream;
        self.notice_code = d.notice_code.clone();
        self.notice_arg = d.notice_arg.clone();
        self.peak = d.peak;
        self.peak_l = d.peak_l;
        self.peak_r = d.peak_r;
        self.remote_peak = d.remote_peak;
        self.clipping = d.clipping;
        self.delay = d.delay;
        self.average = d.average;
        self.loss = d.loss;
        self.fill = d.fill;
        self.target = d.target;
        self.rtt = d.rtt;
        self.jitter = d.jitter;
        self.underruns = d.underruns;
        self.overruns = d.overruns;
        self.expected = d.expected;
        self.missing = d.missing;
        self.warn = d.warn;
        self.elapsed = d.elapsed;
        self.seconds_left = d.seconds_left;
        self.test_ms = d.test_ms;
        self.duplex_active = self.mic.phase.active() && self.speakers.phase.active();
        if self.duplex_active {
            // Preferred projection while both run: the most recently active
            // non-idle direction; UI reads both directions explicitly.
            if self.mode == Mode::Mic && !self.mic.phase.active() {
                self.mode = Mode::Speakers;
            }
        }
    }
    pub fn any_online(&self) -> bool {
        self.mic.online() || self.speakers.online() || self.phase.online()
    }
    pub fn any_active(&self) -> bool {
        self.mic.phase.active() || self.speakers.phase.active()
    }
}
/// Monotonic stream IDs reject late prepares as well as late audio.
#[derive(Default, Debug)]
pub struct Epoch {
    highest: u64,
    open: Option<u64>,
}
impl Epoch {
    pub fn prepare(&mut self, id: u64) -> bool {
        if self.open.is_some() || id <= self.highest {
            return false;
        }
        self.highest = id;
        self.open = Some(id);
        true
    }
    pub fn accepts(&self, id: u64) -> bool {
        self.open == Some(id)
    }
    pub fn close(&mut self) {
        self.open = None;
    }
    pub fn current(&self) -> Option<u64> {
        self.open
    }
}
/// Timeout boundaries from the P1 specification (ms). Kept in one place so
/// boundary tests use the exact production constants.
pub const TIMEOUT_STOP_CONFIRM_MS: u64 = 1_000;
pub const TIMEOUT_CONTROL_POLL_MS: u64 = 500;
pub const TIMEOUT_LINK_MS: u64 = 2_000;
pub const TIMEOUT_PREPARE_MS: u64 = 3_000;
pub const TIMEOUT_REQUEST_MS: u64 = 30_000;
pub const TIMEOUT_CODE_MS: u64 = 120_000;
pub const TIMEOUT_LOCKOUT_MS: u64 = 30_000;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stop_dominates() {
        let mut e = Epoch::default();
        assert!(e.prepare(1));
        e.close();
        assert!(!e.accepts(1));
        assert!(!e.prepare(1));
        assert!(e.prepare(2));
        assert!(!e.accepts(1));
    }
    #[test]
    fn ranges() {
        let mut s = Settings::initial();
        assert!(!s.update(1, 25));
        assert!(s.update(1, -12));
        assert!(!s.update(2, -1));
        assert_eq!(s.volume, 80);
    }
    #[test]
    fn directions_are_independent_and_projection_follows() {
        let mut s = Snapshot::default();
        s.mic.phase = Phase::Live;
        s.mic.stream = 41;
        s.speakers.phase = Phase::Paused;
        s.speakers.stream = 42;
        s.project(Mode::Mic);
        assert!(!s.duplex_active);
        assert_eq!(s.stream, 41);
        s.speakers.phase = Phase::Live;
        s.project(Mode::Mic);
        assert!(s.duplex_active);
        s.speakers.phase = Phase::Paused;
        s.clear_direction_meter(Mode::Speakers);
        assert_eq!(s.mic.stream, 41);
        s.mic.phase = Phase::Muted;
        s.speakers.phase = Phase::Live;
        s.project(Mode::Speakers);
        assert_eq!(s.phase, Phase::Live);
        assert!(s.any_active());
    }
    #[test]
    fn timeout_constants_match_spec() {
        for (value, expected) in [
            (TIMEOUT_STOP_CONFIRM_MS, 1000),
            (TIMEOUT_CONTROL_POLL_MS, 500),
            (TIMEOUT_LINK_MS, 2000),
            (TIMEOUT_PREPARE_MS, 3000),
            (TIMEOUT_REQUEST_MS, 30000),
            (TIMEOUT_CODE_MS, 120000),
            (TIMEOUT_LOCKOUT_MS, 30000),
        ] {
            assert_eq!(value, expected);
        }
    }
}

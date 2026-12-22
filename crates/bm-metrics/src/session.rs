//! Cumulative whole-session accumulator (P2). Counts every due working
//! position once, separately from the rolling Window used by the live graph.
//! Percentiles use the bounded 250 us histogram method 1 from the contract:
//! range [0, 2_000_000) us, 8000 bins, lower bound of the found bin.
use bm_domain::{
    DelayBoundary, Mode, SUMMARY_FLAG_DUPLEX, SUMMARY_FLAG_LOST_OBS, SUMMARY_FLAG_ROUTE_CHANGE,
    SUMMARY_FLAG_SOURCE_INTERRUPT, SUMMARY_HIST_STEP_US, SUMMARY_MAX_US, SessionSummary,
};

pub const HIST_BINS: usize = 8000;
pub const BLOCK_US: i64 = 5_000;
const BIN_US: i64 = SUMMARY_HIST_STEP_US;

#[derive(Clone, Debug)]
pub struct Histogram {
    bins: Box<[u64; HIST_BINS]>,
    overflow: u64,
}
impl Default for Histogram {
    fn default() -> Self {
        Self {
            bins: Box::new([0; HIST_BINS]),
            overflow: 0,
        }
    }
}
impl Histogram {
    pub fn clear(&mut self) {
        self.bins.fill(0);
        self.overflow = 0;
    }
    fn add(&mut self, us: i64) -> bool {
        if !(0..SUMMARY_MAX_US).contains(&us) {
            self.overflow = self.overflow.saturating_add(1);
            return false;
        }
        let idx = (us / BIN_US) as usize;
        self.bins[idx] = self.bins[idx].saturating_add(1);
        true
    }
    pub fn in_range(&self) -> u64 {
        self.bins.iter().copied().fold(0u64, u64::saturating_add)
    }
    pub fn overflow(&self) -> u64 {
        self.overflow
    }
    /// Lower bound of the 1-based rank in the range-limited histogram. Returns
    /// None if the rank falls into the overflow bucket (no fabricated value).
    pub fn lower_bound_at_rank(&self, rank: u64) -> Option<i64> {
        if rank == 0 || rank > self.in_range() {
            return None;
        }
        let mut seen = 0u64;
        for (i, count) in self.bins.iter().enumerate() {
            seen = seen.saturating_add(*count);
            if seen >= rank {
                return Some(i as i64 * BIN_US);
            }
        }
        None
    }
    pub fn median_lower(&self) -> Option<(i64, i64)> {
        let in_range = self.in_range();
        if in_range == 0 {
            return None;
        }
        if in_range % 2 == 1 {
            let r = in_range.div_ceil(2);
            let v = self.lower_bound_at_rank(r)?;
            Some((v, v))
        } else {
            let a = self.lower_bound_at_rank(in_range / 2)?;
            let b = self.lower_bound_at_rank(in_range / 2 + 1)?;
            Some((a, b))
        }
    }
    pub fn p95(&self, n: u64) -> Option<i64> {
        if n == 0 {
            return None;
        }
        let rank = (95u128 * n as u128).div_ceil(100) as u64;
        self.lower_bound_at_rank(rank)
    }
    pub fn median_value(&self) -> Option<i64> {
        self.median_lower().map(|(a, b)| (a + b) / 2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DueEvent {
    pub boundary: Option<DelayBoundary>,
    pub delay_us: Option<i64>,
    pub frame_present: bool,
    pub underrun_event: bool,
    pub overrun_events: u32,
    pub fill_us: Option<i64>,
    pub target_us: Option<i64>,
    pub duplex_active: bool,
    pub route_changed: bool,
}
impl Default for DueEvent {
    fn default() -> Self {
        Self {
            boundary: None,
            delay_us: None,
            frame_present: true,
            underrun_event: false,
            overrun_events: 0,
            fill_us: None,
            target_us: None,
            duplex_active: false,
            route_changed: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DirectionAccumulator {
    summary: SessionSummary,
    app_hist: Histogram,
    system_hist: Histogram,
    jitter_hist: Histogram,
    active_interval: bool,
    current_stream: Option<u64>,
    last_stream: Option<u64>,
    last_target_us: Option<i64>,
    last_fill_us: Option<i64>,
    // Per-boundary raw max tracked explicitly; histogram gives quantiles.
    app_max: Option<i64>,
    system_max: Option<i64>,
}
impl DirectionAccumulator {
    pub fn new(direction: Mode) -> Self {
        let summary = SessionSummary {
            direction,
            ..Default::default()
        };
        Self {
            summary,
            app_hist: Histogram::default(),
            system_hist: Histogram::default(),
            jitter_hist: Histogram::default(),
            active_interval: false,
            current_stream: None,
            last_stream: None,
            last_target_us: None,
            last_fill_us: None,
            app_max: None,
            system_max: None,
        }
    }
    pub fn reset_session(&mut self) {
        let direction = self.summary.direction;
        *self = Self::new(direction);
    }
    pub fn direction(&self) -> Mode {
        self.summary.direction
    }
    pub fn is_interval_active(&self) -> bool {
        self.active_interval
    }
    pub fn current_stream(&self) -> Option<u64> {
        self.current_stream
    }
    /// Begin a working stream interval. Calling begin_run for a new stream ID
    /// in the same connection starts a new interval while preserving totals.
    pub fn begin_run(&mut self, stream: u64, preset: i32) {
        if stream == 0 {
            return;
        }
        if self.active_interval && self.current_stream == Some(stream) {
            return;
        }
        // A stream change without an explicit stop still splits intervals.
        self.active_interval = true;
        self.current_stream = Some(stream);
        if self.last_stream != Some(stream) {
            self.summary.stream_count = self.summary.stream_count.saturating_add(1);
            self.last_stream = Some(stream);
        }
        let bit = match preset {
            2 => 2,
            3 => 4,
            _ => 1,
        };
        self.summary.preset_mask |= bit;
        if self.summary.underruns.is_none() {
            self.summary.underruns = Some(0);
        }
        if self.summary.overruns.is_none() {
            self.summary.overruns = Some(0);
        }
    }
    pub fn end_run(&mut self) {
        self.active_interval = false;
        self.current_stream = None;
    }
    pub fn split_for_route_change(&mut self) {
        self.summary.flags |= SUMMARY_FLAG_ROUTE_CHANGE;
        self.active_interval = false;
        self.current_stream = None;
    }
    pub fn mark_route_change(&mut self) {
        self.summary.flags |= SUMMARY_FLAG_ROUTE_CHANGE;
    }
    pub fn mark_lost_observation(&mut self) {
        self.summary.flags |= SUMMARY_FLAG_LOST_OBS;
    }
    pub fn mark_source_interrupt(&mut self) {
        self.summary.flags |= SUMMARY_FLAG_SOURCE_INTERRUPT;
        self.end_run();
    }
    pub fn set_duplex(&mut self, active: bool) {
        if active {
            self.summary.flags |= SUMMARY_FLAG_DUPLEX;
        }
    }
    /// Count one due working position exactly once. Ignored outside an active
    /// working interval (mute, pause, test, ready, recovery).
    pub fn record_position(&mut self, e: DueEvent) {
        if !self.active_interval {
            return;
        }
        if e.route_changed {
            self.mark_route_change();
        }
        if e.duplex_active {
            self.set_duplex(true);
        }
        self.summary.expected = self.summary.expected.saturating_add(1);
        self.summary.active_us = self.summary.active_us.saturating_add(BLOCK_US);
        if !e.frame_present {
            self.summary.missing = self.summary.missing.saturating_add(1);
        }
        if e.underrun_event
            && let Some(v) = self.summary.underruns.as_mut()
        {
            *v = v.saturating_add(1);
        }
        if e.overrun_events > 0
            && let Some(v) = self.summary.overruns.as_mut()
        {
            *v = v.saturating_add(e.overrun_events as u64);
        }
        if let Some(target) = e.target_us.filter(|v| *v >= 0) {
            if let Some(prev) = self.last_target_us
                && prev != target
            {
                self.summary.target_changes = self.summary.target_changes.saturating_add(1);
            }
            self.last_target_us = Some(target);
            self.summary.target_us = Some(target);
        }
        if let Some(fill) = e.fill_us.filter(|v| *v >= 0) {
            self.last_fill_us = Some(fill);
            self.summary.fill_us = Some(fill);
        }
        if e.frame_present
            && let (Some(boundary), Some(delay)) = (e.boundary, e.delay_us)
        {
            // Only valid, bounded candidates enter N/sum/max/histogram. Out of
            // range values are excluded and flagged, never turned into zero.
            if (0..SUMMARY_MAX_US).contains(&delay) {
                match boundary {
                    DelayBoundary::App => {
                        let d = &mut self.summary.app;
                        d.n = d.n.saturating_add(1);
                        d.sum_us = d.sum_us.saturating_add(delay);
                        self.app_max = Some(self.app_max.map_or(delay, |m| m.max(delay)));
                        self.app_hist.add(delay);
                    }
                    DelayBoundary::System => {
                        let d = &mut self.summary.system;
                        d.n = d.n.saturating_add(1);
                        d.sum_us = d.sum_us.saturating_add(delay);
                        self.system_max = Some(self.system_max.map_or(delay, |m| m.max(delay)));
                        self.system_hist.add(delay);
                    }
                }
            } else {
                self.mark_lost_observation();
            }
        }
    }
    /// Record one valid jitter pair (consecutive sequence, no gap/duplicate).
    pub fn record_jitter(&mut self, jitter_us: i64) {
        if !self.active_interval || jitter_us < 0 {
            return;
        }
        self.summary.jitter_n = self.summary.jitter_n.saturating_add(1);
        if !self.jitter_hist.add(jitter_us) {
            self.mark_lost_observation();
        }
    }
    /// Record one valid RTT probe inside an active working interval.
    pub fn record_rtt(&mut self, rtt_us: i64) {
        if !self.active_interval || rtt_us < 0 {
            return;
        }
        self.summary.rtt_n = self.summary.rtt_n.saturating_add(1);
        self.summary.rtt_sum_us = self.summary.rtt_sum_us.saturating_add(rtt_us);
    }
    /// Build an immutable snapshot. Percentile reading is O(8000) and is done
    /// at the publishing cadence, not in an audio callback.
    pub fn snapshot(&self, final_stream: bool) -> SessionSummary {
        let mut s = self.summary.clone();
        s.final_stream = final_stream;
        s.app.p50_us = self.app_hist.median_value();
        s.app.p95_us = self.app_hist.p95(s.app.n);
        s.app.max_us = if s.app.n == 0 { None } else { self.app_max };
        s.system.p50_us = self.system_hist.median_value();
        s.system.p95_us = self.system_hist.p95(s.system.n);
        s.system.max_us = if s.system.n == 0 {
            None
        } else {
            self.system_max
        };
        s.jitter_p95_us = self.jitter_hist.p95(s.jitter_n);
        if s.jitter_n > 0 && s.jitter_p95_us.is_none() {
            s.flags |= SUMMARY_FLAG_LOST_OBS;
        }
        s
    }
    pub fn last_fill_us(&self) -> Option<i64> {
        self.last_fill_us
    }
}

/// Two independent direction accumulators for one confirmed connection.
pub struct SessionAccumulator {
    pub mic: DirectionAccumulator,
    pub speakers: DirectionAccumulator,
}
impl Default for SessionAccumulator {
    fn default() -> Self {
        Self::new()
    }
}
impl SessionAccumulator {
    pub fn new() -> Self {
        Self {
            mic: DirectionAccumulator::new(Mode::Mic),
            speakers: DirectionAccumulator::new(Mode::Speakers),
        }
    }
    pub fn reset_session(&mut self) {
        self.mic.reset_session();
        self.speakers.reset_session();
    }
    pub fn direction(&self, mode: Mode) -> &DirectionAccumulator {
        match mode {
            Mode::Mic => &self.mic,
            Mode::Speakers => &self.speakers,
        }
    }
    pub fn direction_mut(&mut self, mode: Mode) -> &mut DirectionAccumulator {
        match mode {
            Mode::Mic => &mut self.mic,
            Mode::Speakers => &mut self.speakers,
        }
    }
    pub fn mark_source_interrupt(&mut self, mode: Mode) {
        self.direction_mut(mode).mark_source_interrupt();
    }
    pub fn mark_route_change(&mut self) {
        self.mic.mark_route_change();
        self.speakers.mark_route_change();
    }
}

/// Exact percentile helper for independent benches/tests (not used to build
/// cumulative wire summaries, which use method 1). Rank is ceil(pct/100*N).
pub fn exact_median(sorted: &[i64]) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    let n = sorted.len();
    if n % 2 == 1 {
        Some(sorted[n / 2])
    } else {
        Some((sorted[n / 2 - 1] + sorted[n / 2]) / 2)
    }
}
pub fn exact_p95(sorted: &[i64]) -> Option<i64> {
    if sorted.is_empty() {
        return None;
    }
    let rank = (95usize * sorted.len()).div_ceil(100);
    Some(sorted[rank - 1])
}

/// Convert a summary to the 29-field wire struct used by bm-wire.
pub fn summary_to_wire(s: &SessionSummary) -> bm_wire_compat::WireLike {
    bm_wire_compat::WireLike {
        schema: s.schema as i64,
        direction: s.direction,
        final_stream: s.final_stream,
        active_us: s.active_us,
        expected: s.expected as i64,
        missing: s.missing as i64,
        underruns: s.underruns.map(|v| v as i64),
        overruns: s.overruns.map(|v| v as i64),
        fill_us: s.fill_us,
        target_us: s.target_us,
        jitter_n: s.jitter_n as i64,
        jitter_p95_us: s.jitter_p95_us,
        target_changes: s.target_changes as i64,
        preset_mask: s.preset_mask as i64,
        flags: s.flags as i64,
        stream_count: s.stream_count as i64,
        app_n: s.app.n as i64,
        app_sum_us: s.app.sum_us,
        app_p50_us: s.app.p50_us,
        app_p95_us: s.app.p95_us,
        app_max_us: s.app.max_us,
        system_n: s.system.n as i64,
        system_sum_us: s.system.sum_us,
        system_p50_us: s.system.p50_us,
        system_p95_us: s.system.p95_us,
        system_max_us: s.system.max_us,
        rtt_n: s.rtt_n as i64,
        rtt_sum_us: s.rtt_sum_us,
        method: s.method as i64,
    }
}
pub mod bm_wire_compat {
    //! Alias-free local mirror so bm-metrics stays independent from wire codec.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct WireLike {
        pub schema: i64,
        pub direction: bm_domain::Mode,
        pub final_stream: bool,
        pub active_us: i64,
        pub expected: i64,
        pub missing: i64,
        pub underruns: Option<i64>,
        pub overruns: Option<i64>,
        pub fill_us: Option<i64>,
        pub target_us: Option<i64>,
        pub jitter_n: i64,
        pub jitter_p95_us: Option<i64>,
        pub target_changes: i64,
        pub preset_mask: i64,
        pub flags: i64,
        pub stream_count: i64,
        pub app_n: i64,
        pub app_sum_us: i64,
        pub app_p50_us: Option<i64>,
        pub app_p95_us: Option<i64>,
        pub app_max_us: Option<i64>,
        pub system_n: i64,
        pub system_sum_us: i64,
        pub system_p50_us: Option<i64>,
        pub system_p95_us: Option<i64>,
        pub system_max_us: Option<i64>,
        pub rtt_n: i64,
        pub rtt_sum_us: i64,
        pub method: i64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_thousand_positions_loss_and_independent_directions() {
        let mut mic = DirectionAccumulator::new(Mode::Mic);
        let mut spk = DirectionAccumulator::new(Mode::Speakers);
        mic.begin_run(7, 1);
        spk.begin_run(8, 1);
        for i in 0..6000 {
            // Four missing and two late (counted once at deadline) out of 6000.
            let missing = i == 10 || i == 20 || i == 30 || (100..103).contains(&i);
            mic.record_position(DueEvent {
                frame_present: !missing,
                delay_us: Some(34_000),
                boundary: Some(DelayBoundary::App),
                target_us: Some(15_000),
                fill_us: Some(12_000),
                ..Default::default()
            });
            spk.record_position(DueEvent {
                frame_present: true,
                delay_us: Some(50_000),
                boundary: Some(DelayBoundary::App),
                target_us: Some(15_000),
                fill_us: Some(12_000),
                ..Default::default()
            });
        }
        let ms = mic.snapshot(true);
        let ss = spk.snapshot(true);
        assert_eq!((ms.missing, ms.expected), (6, 6000));
        assert_eq!(ms.loss_pct().unwrap(), 0.1);
        assert_eq!((ss.missing, ss.expected), (0, 6000));
        assert_eq!(ss.loss_pct().unwrap(), 0.0);
        assert_eq!(ms.active_us, 30_000_000);
        assert_eq!(ms.stream_count, 1);
        assert_eq!(ms.app.n, 5994);
        assert_eq!(ms.app.p50_us, Some(34_000));
        assert_eq!(ms.app.p95_us, Some(34_000));
        // Test/pause intervals are ignored entirely.
        mic.end_run();
        mic.record_position(DueEvent {
            frame_present: false,
            ..Default::default()
        });
        assert_eq!(mic.snapshot(false).expected, 6000);
        // New work stream in same connection keeps totals and adds a run.
        mic.begin_run(9, 2);
        mic.record_position(DueEvent {
            frame_present: true,
            delay_us: Some(20_000),
            boundary: Some(DelayBoundary::App),
            ..Default::default()
        });
        let next = mic.snapshot(false);
        assert_eq!(next.expected, 6001);
        assert_eq!(next.stream_count, 2);
        assert_eq!(next.preset_mask, 0b011);
    }

    #[test]
    fn method1_percentiles_match_exact_rank_and_bounds() {
        let mut h = Histogram::default();
        for v in [0i64, 249, 250, 1_999_999] {
            assert!(h.add(v));
        }
        assert_eq!(h.median_lower(), Some((0, 250)));
        let _ = h;
        let mut h2 = Histogram::default();
        for v in [0i64, 249, 250, 1_999_999] {
            h2.add(v);
        }
        assert_eq!(h2.lower_bound_at_rank(1), Some(0));
        assert_eq!(h2.lower_bound_at_rank(2), Some(0));
        assert_eq!(h2.lower_bound_at_rank(3), Some(250));
        assert_eq!(h2.lower_bound_at_rank(4), Some(1_999_750));
        assert_eq!(h2.median_value(), Some(125));
        // Exactly 2_000_000 goes to overflow and never becomes last bin.
        assert!(!h2.add(2_000_000));
        assert_eq!(h2.overflow(), 1);
        assert_eq!(h2.lower_bound_at_rank(5), None);
    }

    #[test]
    fn bounds_separated_out_of_range_and_jitter_overflow_are_flagged() {
        let mut a = DirectionAccumulator::new(Mode::Mic);
        a.begin_run(1, 1);
        a.record_position(DueEvent {
            frame_present: true,
            delay_us: Some(12_000),
            boundary: Some(DelayBoundary::App),
            ..Default::default()
        });
        a.record_position(DueEvent {
            frame_present: true,
            delay_us: Some(75_000),
            boundary: Some(DelayBoundary::System),
            ..Default::default()
        });
        a.record_position(DueEvent {
            frame_present: true,
            delay_us: Some(2_000_000),
            boundary: Some(DelayBoundary::App),
            ..Default::default()
        });
        let s = a.snapshot(false);
        assert_eq!(s.app.n, 1);
        assert_eq!(s.system.n, 1);
        assert_eq!(s.app.p50_us, Some(12_000));
        assert_eq!(s.system.p50_us, Some(75_000));
        assert_eq!(s.flags & SUMMARY_FLAG_LOST_OBS, SUMMARY_FLAG_LOST_OBS);
        assert!(s.validate().is_ok());

        let mut j = DirectionAccumulator::new(Mode::Speakers);
        j.begin_run(2, 1);
        j.record_jitter(500);
        j.record_jitter(2_100_000);
        let s = j.snapshot(false);
        assert_eq!(s.jitter_n, 2);
        assert_eq!(s.jitter_p95_us, None);
        assert_eq!(s.flags & SUMMARY_FLAG_LOST_OBS, SUMMARY_FLAG_LOST_OBS);
        assert!(s.validate().is_ok());
    }

    #[test]
    fn targets_rtt_jitter_and_duplex_flags_are_cumulative() {
        let mut a = DirectionAccumulator::new(Mode::Mic);
        a.begin_run(1, 1);
        a.set_duplex(true);
        for (i, target) in [10_000, 10_000, 15_000, 15_000].into_iter().enumerate() {
            a.record_position(DueEvent {
                frame_present: true,
                delay_us: Some(10_000 + i as i64 * 1000),
                boundary: Some(DelayBoundary::App),
                target_us: Some(target),
                fill_us: Some(12_000),
                ..Default::default()
            });
        }
        a.record_jitter(750);
        a.record_jitter(1000);
        a.record_rtt(8_000);
        let s = a.snapshot(false);
        assert_eq!(s.target_changes, 1);
        assert_eq!(s.target_us, Some(15_000));
        assert_eq!(s.fill_us, Some(12_000));
        assert_eq!(s.jitter_n, 2);
        assert_eq!(s.jitter_p95_us, Some(1000));
        assert_eq!((s.rtt_n, s.rtt_sum_us), (1, 8_000));
        assert_eq!(s.flags & SUMMARY_FLAG_DUPLEX, SUMMARY_FLAG_DUPLEX);
        assert!(s.validate().is_ok());
    }
    #[test]
    fn long_session_totals_do_not_depend_on_polling_and_mean_uses_raw_samples() {
        let mut a = DirectionAccumulator::new(Mode::Mic);
        a.begin_run(1, 1);
        // 120 s at 5 ms blocks: 6 missed deadlines only in the first 30 s,
        // then ten raw latency samples (1 x 10 ms and 9 x 30 ms).
        for i in 0..24_000 {
            if i < 6 {
                a.record_position(DueEvent {
                    frame_present: false,
                    ..Default::default()
                });
            } else if i < 16 {
                a.record_position(DueEvent {
                    frame_present: true,
                    delay_us: Some(if i == 6 { 10_000 } else { 30_000 }),
                    boundary: Some(DelayBoundary::App),
                    ..Default::default()
                });
            } else {
                a.record_position(DueEvent {
                    frame_present: true,
                    ..Default::default()
                });
            }
            // Reading snapshots at arbitrary points is side-effect free.
            if i % 3997 == 0 {
                let _ = a.snapshot(false);
            }
        }
        let s = a.snapshot(false);
        assert_eq!(s.expected, 24_000);
        assert_eq!(s.missing, 6);
        assert!((s.loss_pct().unwrap() - 0.025).abs() < 1e-12);
        assert_eq!(s.active_us, 120_000_000);
        assert_eq!(s.app.n, 10);
        assert_eq!(s.app.mean_us(), Some(28_000));
        assert_eq!(s.app.p50_us, Some(30_000));
        assert_eq!(s.app.p95_us, Some(30_000));
        assert_eq!(s.app.max_us, Some(30_000));
        assert!(s.validate().is_ok());
    }
}

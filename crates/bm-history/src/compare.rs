//! A/B comparison of two saved summaries (common direction and boundary).
use crate::model::*;
use bm_domain::{DelayBoundary, DelayStats, Mode, SessionSummary, TransportKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetricKey {
    DelayP50,
    DelayMean,
    DelayP95,
    DelayMax,
    LossPct,
    Underruns,
    UnderrunsPerMinute,
    Overruns,
    OverrunsPerMinute,
    RttMean,
    JitterP95,
    BufferFill,
    BufferTarget,
    Samples,
    Expected,
    Missing,
}
impl MetricKey {
    pub fn is_delay(self) -> bool {
        matches!(
            self,
            Self::DelayP50 | Self::DelayMean | Self::DelayP95 | Self::DelayMax
        )
    }
    pub fn is_quantile(self) -> bool {
        matches!(self, Self::DelayP50 | Self::DelayP95)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompareReason {
    NoCommonDirection,
    BoundaryMismatch,
    BoundaryMissing,
    NoSamples,
    NoDenominator,
    Incomplete,
    MethodMismatch,
    PeerUnsupported,
    MissingValue,
    Unknown,
}
impl CompareReason {
    pub fn code(self) -> &'static str {
        match self {
            Self::NoCommonDirection => "compare.direction",
            Self::BoundaryMismatch => "compare.boundary",
            Self::BoundaryMissing => "compare.boundary",
            Self::NoSamples => "compare.no_samples",
            Self::NoDenominator => "compare.no_denominator",
            Self::Incomplete => "history.incomplete",
            Self::MethodMismatch => "compare.method",
            Self::PeerUnsupported => "history.peer_unsupported",
            Self::MissingValue => "compare.missing",
            Self::Unknown => "compare.unknown",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConditionField {
    AppVersion,
    Os,
    Transport,
    Duplex,
    Capture,
    Preset,
    DurationActiveUs,
    RouteClass,
    SummariesNegotiated,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConditionDiff {
    pub field: ConditionField,
    pub a: String,
    pub b: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MetricValue {
    TimeUs(i64),
    Count(i64),
    Loss { missing: i64, expected: i64 },
    RatePerMinute { count: i64, active_us: i64 },
}
impl MetricValue {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::TimeUs(v) => Some(*v as f64 / 1000.0),
            Self::Count(v) => Some(*v as f64),
            Self::Loss { missing, expected } => {
                (*expected > 0).then(|| 100.0 * *missing as f64 / *expected as f64)
            }
            Self::RatePerMinute { count, active_us } => {
                (*active_us > 0).then(|| *count as f64 * 60_000_000.0 / *active_us as f64)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricRow {
    pub key: MetricKey,
    pub a: Option<MetricValue>,
    pub b: Option<MetricValue>,
    /// B - A in display units: milliseconds for delay/RTT/jitter/buffer,
    /// percentage points for loss, events for counts, events/min for rates.
    pub delta: Option<f64>,
    pub reason: Option<CompareReason>,
    pub approx: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DirectionComparison {
    pub direction: Mode,
    pub boundary: Option<DelayBoundary>,
    pub boundary_a: Option<DelayBoundary>,
    pub boundary_b: Option<DelayBoundary>,
    pub available_boundaries: Vec<DelayBoundary>,
    pub complete_a: bool,
    pub complete_b: bool,
    pub rows: Vec<MetricRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub common_directions: Vec<Mode>,
    pub conditions: Vec<ConditionDiff>,
    pub notes: Vec<CompareReason>,
    pub directions: Vec<DirectionComparison>,
}

fn available(summary: &SessionSummary) -> Vec<DelayBoundary> {
    let mut v = Vec::new();
    if boundary_available(&summary.app) {
        v.push(DelayBoundary::App);
    }
    if boundary_available(&summary.system) {
        v.push(DelayBoundary::System);
    }
    v
}
fn first_boundary(s: &SessionSummary) -> Option<DelayBoundary> {
    available(s).into_iter().next()
}
fn pick_common(
    a: &SessionSummary,
    b: &SessionSummary,
    pref: Option<DelayBoundary>,
) -> (Option<DelayBoundary>, Vec<DelayBoundary>) {
    let aa = available(a);
    let bb = available(b);
    let common: Vec<_> = [DelayBoundary::App, DelayBoundary::System]
        .into_iter()
        .filter(|x| aa.contains(x) && bb.contains(x))
        .collect();
    let chosen = pref
        .filter(|x| common.contains(x))
        .or_else(|| common.first().copied());
    (chosen, common)
}

pub fn compare_sessions(
    a: &SavedSession,
    b: &SavedSession,
    boundary_pref: Option<DelayBoundary>,
) -> Comparison {
    let mut common = Vec::new();
    for mode in [Mode::Mic, Mode::Speakers] {
        if a.payload.direction(mode).is_some() && b.payload.direction(mode).is_some() {
            common.push(mode);
        }
    }
    let mut conditions = Vec::new();
    let ca = &a.payload.conditions;
    let cb = &b.payload.conditions;
    let mut push_diff = |field: ConditionField, va: String, vb: String| {
        if va != vb {
            conditions.push(ConditionDiff {
                field,
                a: va,
                b: vb,
            });
        }
    };
    push_diff(
        ConditionField::AppVersion,
        ca.app_version.clone(),
        cb.app_version.clone(),
    );
    push_diff(
        ConditionField::Os,
        format!("{:?}", ca.os_family),
        format!("{:?}", cb.os_family),
    );
    let transport = |t: Option<TransportKind>| {
        t.map(|v| v.key().to_string())
            .unwrap_or_else(|| "unknown".into())
    };
    push_diff(
        ConditionField::Transport,
        transport(ca.transport),
        transport(cb.transport),
    );
    push_diff(
        ConditionField::Duplex,
        ca.duplex.to_string(),
        cb.duplex.to_string(),
    );
    push_diff(
        ConditionField::Capture,
        format!("{:?}", ca.capture),
        format!("{:?}", cb.capture),
    );
    push_diff(
        ConditionField::SummariesNegotiated,
        ca.summaries_negotiated.to_string(),
        cb.summaries_negotiated.to_string(),
    );
    for &mode in &common {
        let (da, db) = (
            a.payload.direction(mode).unwrap(),
            b.payload.direction(mode).unwrap(),
        );
        let p = |mask: u32| -> String {
            if mask == 0 {
                "none".into()
            } else if mask == 1 {
                "auto".into()
            } else if mask == 2 {
                "fast".into()
            } else if mask == 4 {
                "stable".into()
            } else {
                "mixed".into()
            }
        };
        push_diff(
            ConditionField::Preset,
            p(da.summary.preset_mask),
            p(db.summary.preset_mask),
        );
        push_diff(
            ConditionField::DurationActiveUs,
            da.summary.active_us.to_string(),
            db.summary.active_us.to_string(),
        );
        push_diff(
            ConditionField::RouteClass,
            format!("{:?}", da.route_class),
            format!("{:?}", db.route_class),
        );
    }
    let mut notes = Vec::new();
    let mut directions = Vec::new();
    if common.is_empty() {
        notes.push(CompareReason::NoCommonDirection);
    }
    for &mode in &common {
        let da = a.payload.direction(mode).unwrap();
        let db = b.payload.direction(mode).unwrap();
        directions.push(compare_direction(
            mode,
            da,
            db,
            a.payload.conditions.capture,
            b.payload.conditions.capture,
            boundary_pref,
        ));
    }
    Comparison {
        common_directions: common,
        conditions,
        notes,
        directions,
    }
}

fn compare_direction(
    direction: Mode,
    da: &SavedDirection,
    db: &SavedDirection,
    cap_a: CaptureKind,
    cap_b: CaptureKind,
    pref: Option<DelayBoundary>,
) -> DirectionComparison {
    let sa = &da.summary;
    let sb = &db.summary;
    let complete_a = da.comparable(cap_a);
    let complete_b = db.comparable(cap_b);
    let complete_both = complete_a && complete_b;
    let method_ok = sa.method == sb.method && sa.method == 1;
    let (boundary, common_boundaries) = pick_common(sa, sb, pref);
    let boundary_a = boundary.or_else(|| first_boundary(sa));
    let boundary_b = boundary.or_else(|| first_boundary(sb));
    let boundary_mismatch = boundary.is_none() && (boundary_a.is_some() || boundary_b.is_some());
    let mut rows = Vec::new();

    // Delay rows. When both sides only have different boundaries, show each
    // measured side separately and never compute a difference.
    let delay_sets = boundary.map(|b| (b, b));
    for (key, pick) in [
        (
            MetricKey::DelayP50,
            (|d: &DelayStats| d.p50_us) as fn(&DelayStats) -> Option<i64>,
        ),
        (MetricKey::DelayMean, |d: &DelayStats| d.mean_us()),
        (MetricKey::DelayP95, |d: &DelayStats| d.p95_us),
        (MetricKey::DelayMax, |d: &DelayStats| d.max_us),
    ] {
        let (mut va, mut vb) = (None, None);
        let mut reason = None;
        let mut delta = None;
        if let Some((ba, bb)) = delay_sets {
            va = pick(stats_for(sa, ba)).map(MetricValue::TimeUs);
            vb = pick(stats_for(sb, bb)).map(MetricValue::TimeUs);
            if va.is_none() || vb.is_none() {
                reason = Some(CompareReason::NoSamples);
            } else if !complete_both {
                reason = Some(CompareReason::Incomplete);
            } else if !method_ok {
                reason = Some(CompareReason::MethodMismatch);
            } else if let (Some(a), Some(b)) = (
                va.as_ref().and_then(MetricValue::as_f64),
                vb.as_ref().and_then(MetricValue::as_f64),
            ) {
                delta = Some(b - a);
            }
        } else if boundary_mismatch {
            va = boundary_a
                .and_then(|b| pick(stats_for(sa, b)))
                .map(MetricValue::TimeUs);
            vb = boundary_b
                .and_then(|b| pick(stats_for(sb, b)))
                .map(MetricValue::TimeUs);
            reason = Some(CompareReason::BoundaryMismatch);
        } else {
            reason = Some(CompareReason::NoSamples);
        }
        if !complete_both && reason.is_none() {
            reason = Some(CompareReason::Incomplete);
        }
        rows.push(MetricRow {
            key,
            a: va,
            b: vb,
            delta,
            reason,
            approx: key.is_quantile(),
        });
    }

    // Loss (numerator/denominator stored separately).
    let loss_a = sa.loss_fraction().map(|(m, e)| MetricValue::Loss {
        missing: m as i64,
        expected: e as i64,
    });
    let loss_b = sb.loss_fraction().map(|(m, e)| MetricValue::Loss {
        missing: m as i64,
        expected: e as i64,
    });
    let mut loss_delta = None;
    let mut loss_reason = None;
    if loss_a.is_none() || loss_b.is_none() {
        loss_reason = Some(CompareReason::NoDenominator);
    } else if !complete_both {
        loss_reason = Some(CompareReason::Incomplete);
    } else if let (Some(pa), Some(pb)) = (
        loss_a.as_ref().and_then(MetricValue::as_f64),
        loss_b.as_ref().and_then(MetricValue::as_f64),
    ) {
        loss_delta = Some(pb - pa);
    }
    rows.push(MetricRow {
        key: MetricKey::LossPct,
        a: loss_a,
        b: loss_b,
        delta: loss_delta,
        reason: loss_reason,
        approx: false,
    });

    // Output events: absolute count "per session" and normalized per minute.
    for (count_key, rate_key, va, vb) in [
        (
            MetricKey::Underruns,
            MetricKey::UnderrunsPerMinute,
            sa.underruns,
            sb.underruns,
        ),
        (
            MetricKey::Overruns,
            MetricKey::OverrunsPerMinute,
            sa.overruns,
            sb.overruns,
        ),
    ] {
        let count_row = |key: MetricKey, ca: Option<u64>, cb: Option<u64>| {
            let (a, b) = (
                ca.map(|v| MetricValue::Count(v.min(i64::MAX as u64) as i64)),
                cb.map(|v| MetricValue::Count(v.min(i64::MAX as u64) as i64)),
            );
            let mut reason = None;
            let mut delta = None;
            if a.is_none() || b.is_none() {
                reason = Some(CompareReason::MissingValue);
            } else if !complete_both {
                reason = Some(CompareReason::Incomplete);
            } else if let (Some(x), Some(y)) = (
                a.as_ref().and_then(MetricValue::as_f64),
                b.as_ref().and_then(MetricValue::as_f64),
            ) {
                delta = Some(y - x);
            }
            MetricRow {
                key,
                a,
                b,
                delta,
                reason,
                approx: false,
            }
        };
        rows.push(count_row(count_key, va, vb));
        // Rate row uses the same raw counts but valid only when active_us > 0.
        let rate_a = va.and_then(|c| {
            (sa.active_us > 0).then_some(MetricValue::RatePerMinute {
                count: c.min(i64::MAX as u64) as i64,
                active_us: sa.active_us,
            })
        });
        let rate_b = vb.and_then(|c| {
            (sb.active_us > 0).then_some(MetricValue::RatePerMinute {
                count: c.min(i64::MAX as u64) as i64,
                active_us: sb.active_us,
            })
        });
        let mut reason = None;
        let mut delta = None;
        if rate_a.is_none() || rate_b.is_none() {
            reason = Some(if va.is_none() || vb.is_none() {
                CompareReason::MissingValue
            } else {
                CompareReason::NoDenominator
            });
        } else if !complete_both {
            reason = Some(CompareReason::Incomplete);
        } else if let (Some(x), Some(y)) = (
            rate_a.as_ref().and_then(MetricValue::as_f64),
            rate_b.as_ref().and_then(MetricValue::as_f64),
        ) {
            delta = Some(y - x);
        }
        rows.push(MetricRow {
            key: rate_key,
            a: rate_a,
            b: rate_b,
            delta,
            reason,
            approx: false,
        });
    }

    // RTT mean (separate from latency; never substituted into delay).
    let rtt_a = (sa.rtt_n > 0 && sa.rtt_sum_us >= 0)
        .then(|| MetricValue::TimeUs(sa.rtt_sum_us / sa.rtt_n as i64));
    let rtt_b = (sb.rtt_n > 0 && sb.rtt_sum_us >= 0)
        .then(|| MetricValue::TimeUs(sb.rtt_sum_us / sb.rtt_n as i64));
    let mut reason = None;
    let mut delta = None;
    if rtt_a.is_none() || rtt_b.is_none() {
        reason = Some(CompareReason::NoSamples);
    } else if !complete_both {
        reason = Some(CompareReason::Incomplete);
    } else if !method_ok {
        reason = Some(CompareReason::MethodMismatch);
    } else if let (Some(x), Some(y)) = (
        rtt_a.as_ref().and_then(MetricValue::as_f64),
        rtt_b.as_ref().and_then(MetricValue::as_f64),
    ) {
        delta = Some(y - x);
    }
    rows.push(MetricRow {
        key: MetricKey::RttMean,
        a: rtt_a,
        b: rtt_b,
        delta,
        reason,
        approx: false,
    });

    // Jitter p95.
    let jit_a = (sa.jitter_n > 0)
        .then_some(sa.jitter_p95_us)
        .flatten()
        .map(MetricValue::TimeUs);
    let jit_b = (sb.jitter_n > 0)
        .then_some(sb.jitter_p95_us)
        .flatten()
        .map(MetricValue::TimeUs);
    let mut reason = None;
    let mut delta = None;
    if jit_a.is_none() || jit_b.is_none() {
        reason = Some(if !complete_both {
            CompareReason::Incomplete
        } else {
            CompareReason::MissingValue
        });
    } else if !complete_both {
        reason = Some(CompareReason::Incomplete);
    } else if let (Some(x), Some(y)) = (
        jit_a.as_ref().and_then(MetricValue::as_f64),
        jit_b.as_ref().and_then(MetricValue::as_f64),
    ) {
        delta = Some(y - x);
    }
    rows.push(MetricRow {
        key: MetricKey::JitterP95,
        a: jit_a,
        b: jit_b,
        delta,
        reason,
        approx: true,
    });

    for (key, va, vb) in [
        (MetricKey::BufferFill, sa.fill_us, sb.fill_us),
        (MetricKey::BufferTarget, sa.target_us, sb.target_us),
    ] {
        let a = va.map(MetricValue::TimeUs);
        let b = vb.map(MetricValue::TimeUs);
        let mut reason = None;
        let mut delta = None;
        if a.is_none() || b.is_none() {
            reason = Some(CompareReason::MissingValue);
        } else if !complete_both {
            reason = Some(CompareReason::Incomplete);
        } else if let (Some(x), Some(y)) = (
            a.as_ref().and_then(MetricValue::as_f64),
            b.as_ref().and_then(MetricValue::as_f64),
        ) {
            delta = Some(y - x);
        }
        rows.push(MetricRow {
            key,
            a,
            b,
            delta,
            reason,
            approx: false,
        });
    }

    let measured =
        |s: &SessionSummary| -> i64 { (s.app.n + s.system.n).min(i64::MAX as u64) as i64 };
    for (key, va, vb, delta_ok) in [
        (MetricKey::Samples, measured(sa), measured(sb), false),
        (
            MetricKey::Expected,
            sa.expected.min(i64::MAX as u64) as i64,
            sb.expected.min(i64::MAX as u64) as i64,
            false,
        ),
        (
            MetricKey::Missing,
            sa.missing.min(i64::MAX as u64) as i64,
            sb.missing.min(i64::MAX as u64) as i64,
            false,
        ),
    ] {
        rows.push(MetricRow {
            key,
            a: Some(MetricValue::Count(va)),
            b: Some(MetricValue::Count(vb)),
            delta: delta_ok.then_some((vb - va) as f64),
            reason: None,
            approx: false,
        });
    }

    DirectionComparison {
        direction,
        boundary,
        boundary_a,
        boundary_b,
        available_boundaries: common_boundaries,
        complete_a,
        complete_b,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tests::sample_record;

    #[test]
    fn example_11_3_deltas_and_swap() {
        // A Wi-Fi: 4 missing + 2 late = 6/6000, p50 34, p95 52, RTT 8.
        // B USB network: 13 missing + 2 late = 15/6000, p50 26, p95 39, RTT 4.
        let a = sample_record(TransportKind::WifiLan, 6, 34_000, 52_000, 8_000);
        let b = sample_record(TransportKind::UsbNetwork, 15, 26_000, 39_000, 4_000);
        let c = compare_sessions(&a, &b, None);
        assert_eq!(c.common_directions, vec![Mode::Mic]);
        let d = &c.directions[0];
        let row = |k: MetricKey| d.rows.iter().find(|r| r.key == k).unwrap();
        assert!((row(MetricKey::DelayP50).delta.unwrap() + 8.0).abs() < 1e-9);
        assert!((row(MetricKey::DelayP95).delta.unwrap() + 13.0).abs() < 1e-9);
        assert!((row(MetricKey::LossPct).delta.unwrap() - 0.15).abs() < 1e-9);
        assert!((row(MetricKey::RttMean).delta.unwrap() + 4.0).abs() < 1e-9);
        assert_eq!(row(MetricKey::Underruns).delta, Some(1.0));
        assert_eq!(row(MetricKey::UnderrunsPerMinute).delta, Some(2.0));
        // Swap: signs invert, missing stay missing (no fabricated values).
        let swapped = compare_sessions(&b, &a, None);
        let ds = &swapped.directions[0];
        let srow = |k: MetricKey| ds.rows.iter().find(|r| r.key == k).unwrap();
        assert!((srow(MetricKey::DelayP95).delta.unwrap() - 13.0).abs() < 1e-9);
        assert!((srow(MetricKey::LossPct).delta.unwrap() + 0.15).abs() < 1e-9);
        assert!((srow(MetricKey::RttMean).delta.unwrap() - 4.0).abs() < 1e-9);
    }

    #[test]
    fn missing_direction_boundary_and_incomplete_do_not_fabricate_diffs() {
        let a = sample_record(TransportKind::WifiLan, 6, 34_000, 52_000, 8_000);
        // Only Speakers vs only Mic -> no common direction.
        let mut spk = a.clone();
        let mic = spk.payload.mic.take().unwrap();
        let mut spk_dir = mic;
        spk_dir.direction = Mode::Speakers;
        spk_dir.format = AudioFormat::for_mode(Mode::Speakers);
        spk_dir.summary.direction = Mode::Speakers;
        spk.payload.speakers = Some(spk_dir);
        let c = compare_sessions(&a, &spk, None);
        assert!(c.common_directions.is_empty());
        assert!(c.notes.contains(&CompareReason::NoCommonDirection));

        // App vs System boundary only: no latency diff, loss still comparable.
        let mut sys = a.clone();
        let s = sys.payload.mic.as_mut().unwrap();
        s.summary.system = s.summary.app.clone();
        s.summary.app = Default::default();
        let c2 = compare_sessions(&a, &sys, None);
        let d = &c2.directions[0];
        assert_eq!(d.boundary, None);
        let p95 = d
            .rows
            .iter()
            .find(|r| r.key == MetricKey::DelayP95)
            .unwrap();
        assert!(p95.a.is_some() && p95.b.is_some());
        assert_eq!(p95.delta, None);
        assert_eq!(p95.reason, Some(CompareReason::BoundaryMismatch));
        let loss = d.rows.iter().find(|r| r.key == MetricKey::LossPct).unwrap();
        assert_eq!(loss.delta, Some(0.0));

        // Interrupted/incomplete observation has no differences for affected metrics.
        let mut bad = b_with_incomplete();
        bad.payload.conditions.capture = CaptureKind::Interrupted;
        let c3 = compare_sessions(&a, &bad, None);
        let loss3 = c3.directions[0]
            .rows
            .iter()
            .find(|r| r.key == MetricKey::LossPct)
            .unwrap();
        assert_eq!(loss3.delta, None);
        assert_eq!(loss3.reason, Some(CompareReason::Incomplete));
    }
    fn b_with_incomplete() -> SavedSession {
        let mut b = sample_record(TransportKind::UsbNetwork, 15, 26_000, 39_000, 4_000);
        b.payload.mic.as_mut().unwrap().incomplete_reason = Some(IncompleteReason::FinalMissing);
        b
    }
}

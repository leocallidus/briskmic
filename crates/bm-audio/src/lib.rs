//! Fixed-capacity queues. No network, UI or heap allocation on a device callback.
use bm_domain::{Mode, TransportKind};
use bm_metrics::{Summary, Window};
use bm_wire::{Frame, N};
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use zeroize::Zeroize;

#[derive(Clone, Copy)]
struct Sample {
    epoch: u64,
    l: i16,
    r: i16,
}
/// One independent direction: its own admission gate, queues, levels and
/// route presence flags. Mic and Speakers never share a gate or queue.
struct Path {
    input: ArrayQueue<Sample>,
    output: ArrayQueue<Sample>,
    active: AtomicU64,
    source: AtomicBool,
    stereo: AtomicBool,
    peak: AtomicU32,
    peak_l: AtomicU32,
    peak_r: AtomicU32,
    over: AtomicU32,
    consumer: AtomicBool,
    producer: AtomicBool,
}
impl Default for Path {
    fn default() -> Self {
        Self {
            input: ArrayQueue::new(4096),
            output: ArrayQueue::new(4096),
            active: AtomicU64::new(0),
            source: AtomicBool::new(false),
            stereo: AtomicBool::new(false),
            peak: AtomicU32::new(0),
            peak_l: AtomicU32::new(0),
            peak_r: AtomicU32::new(0),
            over: AtomicU32::new(0),
            consumer: AtomicBool::new(false),
            producer: AtomicBool::new(false),
        }
    }
}
impl Path {
    fn gate(&self) -> u64 {
        self.active.load(Acquire)
    }
    fn shut(&self) {
        self.active.store(0, Release);
        self.peak.store(0, Release);
        self.peak_l.store(0, Release);
        self.peak_r.store(0, Release)
    }
    fn purge(&self) {
        while self.input.pop().is_some() {}
        while self.output.pop().is_some() {}
    }
    fn start(&self, id: u64, source: bool, stereo: bool) {
        self.shut();
        self.purge();
        self.over.store(0, Relaxed);
        self.source.store(source, Release);
        self.stereo.store(stereo, Release);
        self.active.store(id, Release);
    }
    fn take_peaks(&self) -> (f32, f32) {
        let l = self.peak_l.swap(0, AcqRel) as f32 / 32768.;
        let r = self.peak_r.swap(0, AcqRel) as f32 / 32768.;
        let _ = self.peak.swap(0, AcqRel);
        (l, r)
    }
    fn capture(&self, id: u64, data: &[i16], channels: usize) {
        if id == 0
            || self.gate() != id
            || !self.source.load(Acquire)
            || channels != 1 + self.stereo.load(Acquire) as usize
        {
            return;
        }
        let mut level = 0;
        let mut level_l = 0;
        let mut level_r = 0;
        let mut over = false;
        for chunk in data.chunks_exact(channels) {
            let (l, r) = (chunk[0], chunk[channels - 1]);
            level = level.max(l.unsigned_abs().max(r.unsigned_abs()));
            level_l = level_l.max(l.unsigned_abs());
            level_r = level_r.max(r.unsigned_abs());
            over |= self.input.force_push(Sample { epoch: id, l, r }).is_some();
        }
        self.peak.fetch_max(level as u32, Relaxed);
        self.peak_l.fetch_max(level_l as u32, Relaxed);
        self.peak_r.fetch_max(level_r as u32, Relaxed);
        if over {
            self.over.fetch_add(1, Relaxed);
        }
    }
    fn take_frame(&self, id: u64, seq: u64, now_ns: u64) -> Option<Frame> {
        let available = self.input.len();
        if available < N || self.gate() != id || id == 0 {
            return None;
        }
        let stereo = self.stereo.load(Acquire);
        let mut frame = Frame::empty(
            id,
            seq,
            stereo,
            now_ns.saturating_sub((available as u64) * 1_000_000_000 / 48000),
        );
        for chunk in
            frame.samples[..if stereo { 480 } else { 240 }].chunks_exact_mut(1 + stereo as usize)
        {
            let s = self.input.pop()?;
            if s.epoch != id {
                return None;
            }
            chunk[0] = s.l;
            if stereo {
                chunk[1] = s.r
            }
        }
        Some(frame)
    }
    fn enqueue(&self, f: &Frame, positions: usize) {
        if self.gate() != f.stream || f.stream == 0 {
            return;
        }
        let ch = 1 + f.stereo as usize;
        let mut over = false;
        for i in 0..positions {
            let (l, r) = if positions == N {
                (f.samples[i * ch], f.samples[i * ch + ch - 1])
            } else {
                let phase = (i * (N - 1)) as f32 / (positions - 1).max(1) as f32;
                let j = (phase as usize).min(N - 2);
                let interp = |channel: usize| {
                    let a = f.samples[j * ch + channel] as f32;
                    let b = f.samples[(j + 1) * ch + channel] as f32;
                    (a + (b - a) * (phase - j as f32)).round() as i16
                };
                (interp(0), interp(ch - 1))
            };
            over |= self
                .output
                .force_push(Sample {
                    epoch: f.stream,
                    l,
                    r,
                })
                .is_some();
        }
        if over {
            self.over.fetch_add(1, Relaxed);
        }
    }
    fn play(&self, id: u64, data: &mut [i16], channels: usize) {
        data.fill(0);
        if id == 0
            || self.gate() != id
            || self.source.load(Acquire)
            || channels != 1 + self.stereo.load(Acquire) as usize
        {
            return;
        }
        for chunk in data.chunks_exact_mut(channels) {
            let Some(s) = self.output.pop() else { break };
            if s.epoch == id {
                chunk[0] = s.l;
                chunk[channels - 1] = s.r;
            }
        }
        if self.gate() != id {
            data.fill(0)
        }
    }
}
pub struct Audio {
    mic: Path,
    speakers: Path,
    legacy: AtomicU32, // 1 = Mic, 2 = Speakers
}
impl Default for Audio {
    fn default() -> Self {
        Self {
            mic: Path::default(),
            speakers: Path::default(),
            legacy: AtomicU32::new(1),
        }
    }
}
impl Audio {
    fn path(&self, mode: Mode) -> &Path {
        match mode {
            Mode::Mic => &self.mic,
            Mode::Speakers => &self.speakers,
        }
    }
    fn legacy_mode(&self) -> Mode {
        if self.legacy.load(Acquire) == 2 {
            Mode::Speakers
        } else {
            Mode::Mic
        }
    }
    pub fn gate_dir(&self, mode: Mode) -> u64 {
        self.path(mode).gate()
    }
    pub fn shut_dir(&self, mode: Mode) {
        self.path(mode).shut()
    }
    pub fn purge_dir(&self, mode: Mode) {
        self.path(mode).purge()
    }
    pub fn shut_all(&self) {
        self.mic.shut();
        self.speakers.shut();
    }
    pub fn purge_all(&self) {
        self.mic.purge();
        self.speakers.purge();
    }
    pub fn start_dir(&self, mode: Mode, id: u64, source: bool, stereo: bool) {
        self.legacy.store(
            match mode {
                Mode::Mic => 1,
                Mode::Speakers => 2,
            },
            Release,
        );
        self.path(mode).start(id, source, stereo);
    }
    pub fn take_peak_dir(&self, mode: Mode) -> f32 {
        let (l, r) = self.path(mode).take_peaks();
        l.max(r)
    }
    pub fn take_peaks_dir(&self, mode: Mode) -> (f32, f32) {
        self.path(mode).take_peaks()
    }
    pub fn capture_dir(&self, mode: Mode, id: u64, data: &[i16], channels: usize) {
        self.path(mode).capture(id, data, channels)
    }
    pub fn take_frame_dir(&self, mode: Mode, id: u64, seq: u64, now_ns: u64) -> Option<Frame> {
        self.path(mode).take_frame(id, seq, now_ns)
    }
    pub fn enqueue_dir(&self, mode: Mode, f: &Frame, positions: usize) {
        self.path(mode).enqueue(f, positions)
    }
    pub fn fill_dir(&self, mode: Mode) -> usize {
        self.path(mode).output.len()
    }
    pub fn play_dir(&self, mode: Mode, id: u64, data: &mut [i16], channels: usize) {
        self.path(mode).play(id, data, channels)
    }
    pub fn over_dir(&self, mode: Mode) -> u32 {
        self.path(mode).over.load(Acquire)
    }
    pub fn producer_dir(&self, mode: Mode) -> bool {
        self.path(mode).producer.load(Acquire)
    }
    pub fn consumer_dir(&self, mode: Mode) -> bool {
        self.path(mode).consumer.load(Acquire)
    }
    pub fn set_presence_dir(&self, mode: Mode, source: bool, connected: bool) {
        let path = self.path(mode);
        let flag = if source {
            &path.producer
        } else {
            &path.consumer
        };
        flag.store(connected, Release);
    }
    pub fn stereo_dir(&self, mode: Mode) -> bool {
        self.path(mode).stereo.load(Acquire)
    }
    /// Legacy wrappers for single-direction callers and existing tests. New
    /// dual-direction code must use the `_dir` methods explicitly.
    pub fn gate(&self) -> u64 {
        self.path(self.legacy_mode()).gate()
    }
    pub fn shut(&self) {
        self.shut_dir(self.legacy_mode())
    }
    pub fn purge(&self) {
        self.purge_dir(self.legacy_mode())
    }
    pub fn start(&self, id: u64, source: bool, stereo: bool) {
        let mode = if stereo { Mode::Speakers } else { Mode::Mic };
        self.start_dir(mode, id, source, stereo)
    }
    pub fn take_peak(&self) -> f32 {
        self.take_peak_dir(self.legacy_mode())
    }
    pub fn capture(&self, id: u64, data: &[i16], channels: usize) {
        self.capture_dir(self.legacy_mode(), id, data, channels)
    }
    pub fn take_frame(&self, id: u64, seq: u64, now_ns: u64) -> Option<Frame> {
        self.take_frame_dir(self.legacy_mode(), id, seq, now_ns)
    }
    pub fn enqueue(&self, f: &Frame, positions: usize) {
        let mode = if f.stereo { Mode::Speakers } else { Mode::Mic };
        self.enqueue_dir(mode, f, positions)
    }
    pub fn fill(&self) -> usize {
        self.fill_dir(self.legacy_mode())
    }
    pub fn play(&self, id: u64, data: &mut [i16], channels: usize) {
        self.play_dir(self.legacy_mode(), id, data, channels)
    }
}

pub struct Processor {
    gain: f32,
    target: f32,
    remaining: usize,
    limit: f32,
    held: usize,
}
impl Processor {
    pub fn new(amp: f32) -> Self {
        Self {
            gain: amp,
            target: amp,
            remaining: 0,
            limit: 1.,
            held: 0,
        }
    }
    pub fn apply(&mut self, frame: &mut Frame, amp: f32) -> (u16, bool) {
        let (l, r, limited) = self.apply_lr(frame, amp);
        (l.max(r), limited)
    }
    /// Process one frame and return independent L/R peaks and limiter flag.
    pub fn apply_lr(&mut self, frame: &mut Frame, amp: f32) -> (u16, u16, bool) {
        let n = frame.len_samples();
        let ch = if frame.stereo { 2 } else { 1 };
        if self.target != amp {
            self.remaining = 720;
            self.target = amp;
        }
        let step = (amp - self.gain) / self.remaining.max(1) as f32;
        let mut peak_l = 0u16;
        let mut peak_r = 0u16;
        let mut limited = false;
        for block in frame.samples[..n].chunks_exact_mut(ch) {
            if self.remaining > 0 {
                self.gain += step;
                self.remaining -= 1;
                if self.remaining == 0 {
                    self.gain = self.target
                }
            }
            let high = block
                .iter()
                .map(|x| x.unsigned_abs())
                .max()
                .unwrap_or_default() as f32
                * self.gain;
            if !frame.stereo {
                if high * self.limit > 29204. {
                    self.limit = 29204. / high;
                    self.held = 240;
                } else if self.held > 0 {
                    self.held -= 1;
                } else {
                    self.limit += (1. - self.limit) / 4800.;
                }
                limited |= self.limit < 0.999;
            }
            for (ci, x) in block.iter_mut().enumerate() {
                *x = (*x as f32 * self.gain * self.limit).round() as i16;
                if ci == 0 {
                    peak_l = peak_l.max(x.unsigned_abs());
                }
                if ci == ch - 1 {
                    peak_r = peak_r.max(x.unsigned_abs());
                }
            }
        }
        (peak_l, peak_r, limited)
    }
}
pub fn gain(db: i32) -> f32 {
    10f32.powf(db.clamp(-12, 24) as f32 / 20.)
}

pub const BLOCK_NS: i64 = 5_000_000;
/// Start target and adaptation limits separate from the network mechanism.
/// Both USB paths share the wired initial targets; Wi-Fi uses the wireless ones.
pub fn bounds(profile: i32, transport: TransportKind) -> (u32, u32, u32) {
    match profile {
        2 => (5, transport.initial_target_ms(2), 20),
        3 => (20, transport.initial_target_ms(3), 80),
        _ => (5, transport.initial_target_ms(1), 60),
    }
}
/// One slow controller for both channels. Change the deadline and the
/// number of samples together so rate correction cannot accumulate in the output ring.
#[derive(Default)]
struct Drift {
    sum: i64,
    count: i64,
    ppm: i64,
    residue: i64,
}
impl Drift {
    fn adjust(&mut self, queued: u32, target: u32) -> i64 {
        self.sum += i64::from(queued) - i64::from(target);
        self.count += 1;
        if self.count == 1000 {
            let desired = (-self.sum / 20).clamp(-300, 300);
            self.ppm += (desired - self.ppm).clamp(-125, 125);
            self.sum = 0;
            self.count = 0;
        }
        self.residue += self.ppm * 240;
        let extra = self.residue / 1_000_000;
        self.residue -= extra * 1_000_000;
        extra
    }
}
pub struct Playout {
    slots: [Option<Frame>; 32],
    drift: Drift,
    pub positions: usize,
    last_raise: Option<i64>,
    next: u64,
    first: Option<i64>,
    due: i64,
    started: bool,
    empty: bool,
    prev_arrival: Option<(u64, i64, u64)>,
    jitter: Option<u32>,
    pub target: u32,
    pub underruns: u32,
    pub overruns: u32,
    last_dry: Option<i64>,
    stable_since: i64,
    profile: i32,
    transport: TransportKind,
    pub window: Window,
    pending_jitter: [u32; 64],
    pending_jitter_len: usize,
    jitter_observations_lost: bool,
    underrun_events: u32,
    overrun_events: u32,
    seq_jump_events: u32,
}

/// Drained events since the previous tick. Fixed-capacity so a burst never
/// grows an unbounded collection in the realtime worker.
#[derive(Clone, Debug)]
pub struct PlayoutEvents {
    pub jitter: [u32; 64],
    pub jitter_len: usize,
    pub jitter_lost: bool,
    pub underrun_events: u32,
    pub overrun_events: u32,
    pub seq_jump_events: u32,
}
impl Default for PlayoutEvents {
    fn default() -> Self {
        Self {
            jitter: [0; 64],
            jitter_len: 0,
            jitter_lost: false,
            underrun_events: 0,
            overrun_events: 0,
            seq_jump_events: 0,
        }
    }
}
impl PlayoutEvents {
    pub fn jitter_values(&self) -> &[u32] {
        &self.jitter[..self.jitter_len]
    }
}

#[derive(Clone, Debug)]
pub struct PopOutcome {
    pub frame: Option<Frame>,
    pub delay_us: Option<i64>,
    pub fill_ms: u32,
    pub target_ms: u32,
    pub underrun_event: bool,
    pub overrun_event: bool,
}
impl Playout {
    pub fn new(profile: i32, transport: TransportKind) -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            drift: Drift::default(),
            positions: 240,
            last_raise: None,
            next: 0,
            first: None,
            due: 0,
            started: false,
            empty: false,
            prev_arrival: None,
            jitter: None,
            target: bounds(profile, transport).1,
            underruns: 0,
            overruns: 0,
            last_dry: None,
            stable_since: 0,
            profile,
            transport,
            window: Window::default(),
            pending_jitter: [0; 64],
            pending_jitter_len: 0,
            jitter_observations_lost: false,
            underrun_events: 0,
            overrun_events: 0,
            seq_jump_events: 0,
        }
    }
    pub fn profile(&mut self, p: i32) {
        if p != self.profile {
            self.profile = p;
            let target = bounds(p, self.transport).1;
            if self.started {
                self.due += (target as i64 - self.target as i64) * 1_000_000;
            }
            self.target = target;
        }
    }
    pub fn transport(&self) -> TransportKind {
        self.transport
    }
    pub fn take_events(&mut self) -> PlayoutEvents {
        let mut ev = PlayoutEvents {
            jitter: [0; 64],
            jitter_len: self.pending_jitter_len,
            jitter_lost: self.jitter_observations_lost,
            underrun_events: self.underrun_events,
            overrun_events: self.overrun_events,
            seq_jump_events: self.seq_jump_events,
        };
        ev.jitter[..self.pending_jitter_len]
            .copy_from_slice(&self.pending_jitter[..self.pending_jitter_len]);
        self.pending_jitter_len = 0;
        self.jitter_observations_lost = false;
        self.underrun_events = 0;
        self.overrun_events = 0;
        self.seq_jump_events = 0;
        ev
    }
    fn note_jitter(&mut self, value_us: u32) {
        if self.pending_jitter_len < self.pending_jitter.len() {
            self.pending_jitter[self.pending_jitter_len] = value_us;
            self.pending_jitter_len += 1;
        } else {
            self.jitter_observations_lost = true;
        }
    }
    pub fn push(&mut self, f: Frame, now: i64) {
        if f.seq < self.next {
            return;
        }
        if f.seq - self.next >= 32 {
            // Never let an unbounded jump grow the queue. Missing deadlines are
            // not reconstructed by looping over the gap; the discontinuity is
            // reported so the cumulative summary marks incomplete observation.
            self.slots.fill(None);
            self.next = f.seq;
            self.first = None;
            self.started = false;
            self.overruns = self.overruns.saturating_add(1);
            self.overrun_events = self.overrun_events.saturating_add(1);
            self.seq_jump_events = self.seq_jump_events.saturating_add(1);
            self.prev_arrival = None;
        }
        let slot = f.seq as usize % 32;
        if self.slots[slot].is_some() {
            return;
        }
        if let Some((s, t, c)) = self.prev_arrival
            && s + 1 == f.seq
            && f.capture_ns >= c
        {
            let jitter = (((now - t) as i128 - (f.capture_ns - c) as i128).unsigned_abs() / 1000)
                .min(u32::MAX as u128) as u32;
            self.jitter = Some(jitter);
            self.note_jitter(jitter);
        }
        self.prev_arrival = Some((f.seq, now, f.capture_ns));
        self.first.get_or_insert(now);
        self.slots[slot] = Some(f);
    }
    fn queued(&self) -> u32 {
        (0..32)
            .take_while(|i| self.slots[(self.next as usize + i) % 32].is_some())
            .count() as u32
            * 5
    }
    pub fn pop(&mut self, now: i64, offset_ns: Option<i64>) -> Option<Option<Frame>> {
        self.pop_detailed(now, offset_ns).map(|o| o.frame)
    }
    pub fn pop_detailed(&mut self, now: i64, offset_ns: Option<i64>) -> Option<PopOutcome> {
        if !self.started {
            let first = self.first?;
            if now - first < (self.target as i64 * 1_000_000) {
                return None;
            }
            while self.slots[self.next as usize % 32].is_none() {
                self.next += 1;
            }
            self.due = now;
            self.stable_since = now;
            self.started = true;
        }
        if now < self.due {
            return None;
        }
        let extra = self.drift.adjust(self.queued(), self.target + 5);
        self.positions = (240 + extra) as usize;
        self.due += BLOCK_NS + extra * 1_000_000_000 / 48000;
        let f = self.slots[self.next as usize % 32].take();
        self.next += 1;
        // offset_ns is the responder-minus-local clock offset. A frame captured
        // on the source clock A at capture_ns is due at local time capture+offset,
        // so latency at local B time `now` is now - capture - offset.
        let delay = f.as_ref().and_then(|v| {
            let ns = now as i128 - v.capture_ns as i128 - offset_ns? as i128;
            (0..2_000_000_000)
                .contains(&ns)
                .then_some((ns / 1000) as i64)
        });
        self.window.add(now, delay, f.is_none(), self.jitter.take());
        let (min, _, max) = bounds(self.profile, self.transport);
        let mut underrun_event = false;
        let mut overrun_event = false;
        if f.is_none() {
            if !self.empty {
                self.underruns = self.underruns.saturating_add(1);
                self.underrun_events = self.underrun_events.saturating_add(1);
                underrun_event = true;
                self.window.dry(now);
                if self.last_dry.is_some_and(|last| now - last < 2_000_000_000)
                    && self.target < max
                    && self.last_raise.is_none_or(|t| now - t >= 2_000_000_000)
                {
                    self.last_raise = Some(now);
                    self.due += BLOCK_NS;
                    self.target += 5;
                    self.last_dry = None;
                } else {
                    self.last_dry = Some(now)
                }
            }
            self.stable_since = now;
        } else if now - self.stable_since >= 20_000_000_000 && self.target > min {
            self.stable_since = now;
            let jitter_ms = self.window.report(now).jitter.div_ceil(5000) * 5;
            if self.target > min.max(jitter_ms + 5) {
                self.target -= 5;
                self.due -= BLOCK_NS;
            }
        }
        self.empty = f.is_none();
        let _ = &mut overrun_event;
        Some(PopOutcome {
            frame: f,
            delay_us: delay,
            fill_ms: self.queued(),
            target_ms: self.target,
            underrun_event,
            overrun_event,
        })
    }
    pub fn summary(&mut self, now: i64) -> Summary {
        Summary {
            fill: self.queued(),
            target: self.target,
            underruns: self.underruns,
            overruns: self.overruns,
            ..self.window.report(now)
        }
    }
}
#[derive(Default)]
pub struct Probe(Vec<i16>);
impl Probe {
    pub fn record(&mut self, pcm: &[i16]) {
        if self.0.capacity() == 0 {
            self.0.reserve_exact(240000)
        }
        let n = pcm.len().min(240000 - self.0.len());
        self.0.extend_from_slice(&pcm[..n]);
    }
    pub fn clear(&mut self) {
        self.0.zeroize()
    }
    pub fn duration(&self) -> u32 {
        self.0.len() as u32 / 48
    }
    pub fn take(&mut self) -> zeroize::Zeroizing<Vec<i16>> {
        zeroize::Zeroizing::new(std::mem::take(&mut self.0))
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        self.clear()
    }
}
pub fn speaker_test(seq: u64) -> [i16; 480] {
    let mut b = [0; 480];
    for i in 0..N {
        let n = seq as usize * N + i;
        let (ch, t, f) = match n {
            0..14400 => (0, n, 440.),
            21600..36000 => (1, n - 21600, 660.),
            _ => continue,
        };
        let envelope = t.min(14400 - t).min(480) as f32 / 480.;
        b[i * 2 + ch] =
            (2067. * envelope * (std::f32::consts::TAU * f * t as f32 / 48000.).sin()) as i16;
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_ramp() {
        let mut p = Processor::new(1.);
        for seq in 0..3 {
            let mut f = Frame::empty(1, seq, false, 0);
            f.samples.fill(6000);
            p.apply(&mut f, 0.);
            assert!((f.samples[239] - (2 - seq as i16) * 2000).abs() <= 1);
        }
    }
    #[test]
    fn drift_is_bounded() {
        let mut d = Drift::default();
        let mut removed = 0;
        for _ in 0..6000 {
            removed += d.adjust(30, 10);
            assert!(d.ppm.abs() <= 300);
        }
        assert!(removed < 0);
        assert_eq!(d.ppm, -300);
    }
    #[test]
    fn arbitrary_quanta() {
        for n in [64, 128, 192, 240, 256, 480, 512, 1024, 2048] {
            let audio = Audio::default();
            audio.start(1, true, true);
            let pcm: Vec<_> = (0..n * 2).map(|i| i as i16).collect();
            audio.capture(1, &pcm, 2);
            for j in 0..n / N {
                assert_eq!(
                    audio.take_frame(1, j as u64, 0).unwrap().samples,
                    &pcm[j * 480..][..480]
                );
            }
            assert!(audio.take_frame(1, 0, 0).is_none());
        }
    }
    #[test]
    fn silence_after_stop() {
        let a = Audio::default();
        a.start(7, false, false);
        let mut f = Frame::empty(7, 0, false, 0);
        f.samples.fill(1024);
        a.enqueue(&f, N);
        a.shut();
        let mut b = [1; 88];
        a.play(7, &mut b, 1);
        assert_eq!(b, [0; 88]);
        a.start(8, false, false);
        a.enqueue(&f, N);
        a.play(8, &mut b, 1);
        assert_eq!(b, [0; 88]);
    }
    #[test]
    fn levels() {
        for (input, db, expect, clipped) in [(-24, 6, -18., false), (-6, 12, -1., true)] {
            let mut f = Frame::empty(1, 0, false, 0);
            f.samples
                .fill((32768. * 10f32.powf(input as f32 / 20.)) as i16);
            let (p, limited) = Processor::new(gain(db)).apply(&mut f, gain(db));
            assert!((20. * (p as f32 / 32768.).log10() - expect).abs() < 0.1);
            assert_eq!(limited, clipped);
            if clipped {
                assert!(p <= 29205, "limiter ceiling exceeded: {p}");
            }
        }
    }
    #[test]
    fn rechunking_alternating_quanta_preserves_lr() {
        let audio = Audio::default();
        audio.start(9, true, true);
        let expected: Vec<(i16, i16)> = (0..2400)
            .map(|i| ((i * 7) as i16, -((i * 11) as i16)))
            .collect();
        let sizes = [64, 128, 192, 240, 256, 480, 512, 1024, 2048];
        let mut pos = 0;
        let mut seq = 0u64;
        let mut chunk = 0;
        while pos < expected.len() {
            let n = sizes[chunk % sizes.len()].min(expected.len() - pos);
            chunk += 1;
            let mut pcm = Vec::with_capacity(n * 2);
            for &(l, r) in &expected[pos..pos + n] {
                pcm.push(l);
                pcm.push(r);
            }
            audio.capture(9, &pcm, 2);
            while let Some(f) = audio.take_frame(9, seq, 0) {
                let start = seq as usize * 240;
                for i in 0..240 {
                    assert_eq!(f.samples[i * 2], expected[start + i].0);
                    assert_eq!(f.samples[i * 2 + 1], expected[start + i].1);
                }
                seq += 1;
            }
            pos += n;
        }
        assert_eq!(seq, 10);
    }
    #[test]
    fn thirty_minute_plus_100ppm_drift_stays_bounded() {
        let mut p = Playout::new(1, TransportKind::UsbAdb);
        let mut next_seq = 0u64;
        let mut arrival = 0i64;
        let mut max_queued = 0u32;
        let mut played = 0u32;
        // Source clock runs 100 ppm fast over 30 minutes (360 000 blocks).
        for step in 0..360_000i64 {
            let now = step * 5_000_000;
            while arrival <= now {
                p.push(
                    Frame::empty(1, next_seq, false, arrival.max(0) as u64),
                    arrival,
                );
                next_seq += 1;
                arrival += 4_999_500; // 5 ms / 1.0001
            }
            // session tick_media may drain up to four due blocks per 5 ms timer.
            for _ in 0..4 {
                match p.pop(now, None) {
                    Some(Some(_)) => played += 1,
                    Some(None) => {}
                    None => break,
                }
            }
            max_queued = max_queued.max(p.queued());
        }
        assert!(played > 350_000);
        assert!(
            max_queued <= 16,
            "playout queue accumulated over 30 min: {max_queued} blocks"
        );
        assert!(p.drift.ppm.abs() <= 300);
        assert!(p.target >= 5 && p.target <= 60);
    }
    #[test]
    fn directions_have_independent_gates_queues_and_levels() {
        let a = Audio::default();
        a.start_dir(Mode::Mic, 11, true, false);
        a.start_dir(Mode::Speakers, 22, false, true);
        assert_eq!(a.gate_dir(Mode::Mic), 11);
        assert_eq!(a.gate_dir(Mode::Speakers), 22);
        // Mute of Mic never closes Speakers.
        a.shut_dir(Mode::Mic);
        assert_eq!(a.gate_dir(Mode::Mic), 0);
        assert_eq!(a.gate_dir(Mode::Speakers), 22);
        let mut stereo = [0i16; 8];
        let mut f = Frame::empty(22, 0, true, 0);
        for pair in f.samples[..480].as_chunks_mut::<2>().0 {
            pair[0] = 111;
            pair[1] = -111;
        }
        a.enqueue_dir(Mode::Speakers, &f, N);
        a.play_dir(Mode::Speakers, 22, &mut stereo, 2);
        assert_eq!(&stereo[..4], &[111, -111, 111, -111]);
        // Late Mic PCM after mute is rejected and cannot leak into Speakers.
        a.capture_dir(Mode::Mic, 11, &[999; 240], 1);
        assert!(a.take_frame_dir(Mode::Mic, 11, 0, 0).is_none());
        let mut mono = [1i16; 4];
        a.play_dir(Mode::Mic, 11, &mut mono, 1);
        assert_eq!(mono, [0; 4]);
        // Wrong channel count / wrong direction is rejected.
        a.capture_dir(Mode::Mic, 22, &[1; 4], 2);
        assert_eq!(a.fill_dir(Mode::Mic), 0);
    }
    #[test]
    fn muting_mid_block_outputs_only_zeros() {
        let a = Audio::default();
        a.start_dir(Mode::Mic, 5, false, false);
        let mut f = Frame::empty(5, 0, false, 0);
        f.samples[..N].fill(1234);
        a.enqueue_dir(Mode::Mic, &f, N);
        a.shut_dir(Mode::Mic);
        let mut out = [7i16; 240];
        a.play_dir(Mode::Mic, 5, &mut out, 1);
        assert!(out.iter().all(|x| *x == 0));
    }
    #[test]
    fn independent_lr_peaks_and_speaker_test_shape() {
        let a = Audio::default();
        a.start_dir(Mode::Speakers, 3, true, true);
        let mut pcm = [0i16; 480];
        for pair in pcm.as_chunks_mut::<2>().0 {
            pair[0] = 3000;
            pair[1] = -6000;
        }
        a.capture_dir(Mode::Speakers, 3, &pcm, 2);
        let (l, r) = a.take_peaks_dir(Mode::Speakers);
        assert!((l - 3000. / 32768.).abs() < 1e-4);
        assert!((r - 6000. / 32768.).abs() < 1e-4);
        assert_ne!(l, r, "identical L/R amplitude must not be assumed");
        // Speaker test: L 440 Hz 300 ms, silence 150 ms, R 660 Hz 300 ms,
        // 10 ms edges, peak -24 dBFS (2067/32768).
        let mut left = 0usize;
        let mut right = 0usize;
        let mut max = 0i16;
        for seq in 0..150u64 {
            let frame = speaker_test(seq);
            for i in 0..N {
                let l = frame[i * 2];
                let r = frame[i * 2 + 1];
                if l != 0 {
                    left += 1;
                    assert!(r == 0, "left tone leaked into right");
                }
                if r != 0 {
                    right += 1;
                    assert!(l == 0, "right tone leaked into left");
                }
                max = max.max(l.abs()).max(r.abs());
            }
        }
        // Smooth 10 ms edges and sine zero crossings leave only a few zero
        // samples inside the 300 ms spans, but tones never overlap.
        assert!((14000..=14400).contains(&left), "left {left}");
        assert!((14000..=14400).contains(&right), "right {right}");
        assert!(max > 1900 && max <= 2068, "peak {max}");
        let db = 20. * (2067f32 / 32768.).log10();
        assert!((db + 24.).abs() < 0.2, "tone peak {db} dBFS");
    }
    #[test]
    fn probe_caps_at_480000_bytes_and_clears() {
        let mut probe = Probe::default();
        probe.record(&[1234i16; 240]);
        assert_eq!(probe.duration(), 5);
        for _ in 0..3000 {
            probe.record(&[4321i16; 240]);
        }
        assert_eq!(probe.duration(), 5000);
        let taken = probe.take();
        assert_eq!(taken.len(), 240_000);
        assert_eq!(taken.len() * 2, 480_000);
        assert!(probe.take().is_empty());
        probe.record(&[999i16; 48]);
        probe.clear();
        assert_eq!(probe.duration(), 0);
    }
    #[test]
    fn negative_drift_is_bounded_too() {
        let mut p = Playout::new(1, TransportKind::UsbAdb);
        let mut next_seq = 0u64;
        let mut arrival = 0i64;
        let mut max_queued = 0u32;
        let mut played = 0u32;
        // Source clock runs 100 ppm slow (arrival interval 5 ms * 1.0001).
        for step in 0..120_000i64 {
            let now = step * 5_000_000;
            while arrival <= now {
                p.push(
                    Frame::empty(1, next_seq, false, arrival.max(0) as u64),
                    arrival,
                );
                next_seq += 1;
                arrival += 5_000_500;
            }
            for _ in 0..4 {
                match p.pop(now, None) {
                    Some(Some(_)) => played += 1,
                    Some(None) => {}
                    None => break,
                }
            }
            max_queued = max_queued.max(p.queued());
        }
        assert!(played > 110_000);
        assert!(max_queued <= 20, "queue grew to {max_queued} blocks");
        assert!(p.drift.ppm.abs() <= 300);
    }
    #[test]
    fn late_and_duplicate_frames_count_at_most_once() {
        let mut p = Playout::new(1, TransportKind::UsbAdb);
        for seq in [0u64, 1, 1, 3] {
            p.push(
                Frame::empty(1, seq, false, seq * 5_000_000),
                seq as i64 * 5_000_000,
            );
        }
        assert!(p.pop(0, None).is_none());
        // seq 0 at 10ms, seq 1 at 15ms, seq 2 missing at 20ms, seq 3 at 25ms.
        assert!(p.pop(10_000_000, None).is_some());
        assert!(p.pop(15_000_000, None).is_some());
        assert!(matches!(p.pop(20_000_000, None), Some(None)));
        assert!(p.pop(25_000_000, None).unwrap().is_some());
        // Late arrival of seq 2 after its deadline must not add a second loss.
        p.push(Frame::empty(1, 2, false, 10_000_000), 30_000_000);
        let s = p.summary(30_000_000);
        assert_eq!(s.missing, 1);
        assert!(s.expected >= 4);
    }
    #[test]
    fn ordering() {
        let mut p = Playout::new(1, TransportKind::UsbAdb);
        for seq in [1, 1, 0, 3] {
            p.push(Frame::empty(1, seq, false, 0), 0);
        }
        assert!(p.pop(0, None).is_none());
        for i in 0..4 {
            let f = p.pop((2 + i) * BLOCK_NS, None).unwrap();
            assert_eq!(f.map(|f| f.seq), if i == 2 { None } else { Some(i as u64) })
        }
        p.push(Frame::empty(1, 2, false, 0), 30_000_000);
        assert_eq!(p.summary(30_000_000).missing, 1);
    }
}

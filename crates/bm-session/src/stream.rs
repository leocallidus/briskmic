use super::*;
use bm_audio::{Playout, Processor, gain, speaker_test};
use bm_domain::{
    DelayBoundary, DelayStats, Epoch, TIMEOUT_LINK_MS, TIMEOUT_PREPARE_MS, TIMEOUT_REQUEST_MS,
    TIMEOUT_STOP_CONFIRM_MS, TransportKind,
};
use bm_metrics::{Clock, DirectionAccumulator, Summary};
use bm_transport::{ControlTx, Link};
use bm_wire::{Frame, Message as Msg, ModeCode, WireSessionStats, kind::*};
use std::sync::atomic::Ordering::Acquire;
use tokio::{
    task::JoinSet,
    time::{MissedTickBehavior, interval},
};

const DIRS: [Mode; 2] = [Mode::Mic, Mode::Speakers];

struct DirCtx {
    mode: Mode,
    epoch: Epoch,
    id: u64,
    purpose: i64,
    started: bool,
    ack_received: bool,
    stopping: Option<Instant>,
    pending: Option<Instant>,
    review: Option<Instant>,
    consent: Option<(i64, u64, Instant)>,
    pending_stop: Option<(u64, i64, bool, Instant)>,
    cancel: u64,
    output: Playout,
    processor: Processor,
    seq: u64,
    clipped: bool,
    first: bool,
    source_present: bool,
    first_frame: bool,
    close_confirmed: bool,
    authorized: Option<(i64, u64)>,
    requested_at: Option<Instant>,
    /// P1: request id / route generation accepted from an INTENT handshake.
    accepted_request: Option<(u64, i64)>,
    // P2 cumulative summary state (receiver-owned).
    acc: DirectionAccumulator,
    summary_rev: u64,
    summary_final_sent: bool,
    pending_final_summary: Option<Msg>,
    peer_summary_rev: u64,
    peer_summary_final: bool,
    peer_summary_stream: u64,
}
impl DirCtx {
    fn new(mode: Mode, profile: i32, transport: TransportKind, amp: f32) -> Self {
        Self {
            mode,
            epoch: Epoch::default(),
            id: 0,
            purpose: 1,
            started: false,
            ack_received: false,
            stopping: None,
            pending: None,
            review: None,
            consent: None,
            pending_stop: None,
            cancel: 0,
            output: Playout::new(profile, transport),
            processor: Processor::new(amp),
            seq: 0,
            clipped: false,
            first: false,
            source_present: false,
            first_frame: false,
            close_confirmed: false,
            authorized: None,
            requested_at: None,
            accepted_request: None,
            acc: DirectionAccumulator::new(mode),
            summary_rev: 0,
            summary_final_sent: false,
            pending_final_summary: None,
            peer_summary_rev: 0,
            peer_summary_final: false,
            peer_summary_stream: 0,
        }
    }
    fn source(&self, pc: bool) -> bool {
        self.mode.source(pc)
    }
    fn amp(&self, s: &Settings) -> f32 {
        if self.mode == Mode::Mic {
            gain(s.gain)
        } else {
            s.volume as f32 / 100.
        }
    }
}

#[derive(Clone, Debug)]
struct IntentData {
    request: u64,
    mode: Mode,
    purpose: i64,
    operation: i64,
    route_gen: i64,
}
#[derive(Debug)]
struct OutgoingIntent {
    data: IntentData,
    since: Instant,
}
#[derive(Debug)]
struct IncomingIntent {
    data: IntentData,
    msg_id: u64,
    since: Instant,
}

struct Stream {
    dirs: [DirCtx; 2],
    settings: Settings,
    settings_revision: u64,
    clock: Clock,
    rtt: Option<i64>,
    pc: bool,
    transport: TransportKind,
    summaries: bool,
    duplex_capable: bool,
    next_request_id: u64,
    outgoing_intent: Option<OutgoingIntent>,
    incoming_intent: Option<IncomingIntent>,
}
impl Stream {
    fn new(
        pc: bool,
        transport: TransportKind,
        s: &Snapshot,
        link_ext: bool,
        duplex_capable: bool,
        summaries: bool,
    ) -> Self {
        let settings = s.settings;
        let amp_mic = gain(settings.gain);
        let amp_spk = settings.volume as f32 / 100.;
        Self {
            dirs: [
                DirCtx::new(Mode::Mic, settings.profile, transport, amp_mic),
                DirCtx::new(Mode::Speakers, settings.profile, transport, amp_spk),
            ],
            settings,
            settings_revision: s.settings_revision,
            clock: Clock::default(),
            rtt: None,
            pc,
            transport,
            summaries,
            duplex_capable: duplex_capable && link_ext,
            // PC reserves odd request IDs, phone even IDs (P1 В§10.2).
            next_request_id: if pc { 1 } else { 2 },
            outgoing_intent: None,
            incoming_intent: None,
        }
    }
    fn dir(&self, mode: Mode) -> &DirCtx {
        &self.dirs[mode.index()]
    }
    fn dir_mut(&mut self, mode: Mode) -> &mut DirCtx {
        &mut self.dirs[mode.index()]
    }
    fn state(&mut self, selected: Mode) -> Msg {
        self.settings_revision = self.settings_revision.wrapping_add(1);
        let mut m = Msg::new(
            STATE,
            self.dir(selected).id,
            &[
                selected as i64,
                0,
                self.settings.gain as i64,
                self.settings.volume as i64,
                self.settings.profile as i64,
                0,
            ],
        );
        m.revision = self.settings_revision;
        m
    }
    fn halt(&mut self, e: &Engine, mode: Mode) {
        e.audio.shut_dir(mode);
        e.audio.purge_dir(mode);
        let d = self.dir_mut(mode);
        d.acc.end_run();
        d.epoch.close();
        d.started = false;
        d.ack_received = false;
        d.stopping = None;
        d.consent = None;
        d.pending = None;
        d.pending_stop = None;
        d.accepted_request = None;
        d.authorized = None;
        d.requested_at = None;
        d.source_present = false;
        d.first_frame = false;
    }
    /// Stop one direction and leave its confirmed terminal phase.
    fn stop_dir(&mut self, e: &Engine, mode: Mode, review: bool) {
        self.halt(e, mode);
        let d = self.dir_mut(mode);
        d.review = review.then(Instant::now);
        let stream = d.id;
        let _ = stream;
        if !review {
            if mode == Mode::Mic {
                e.probe.lock().unwrap().clear();
            }
            d.review = None;
        }
        let phase = if review {
            Phase::Review
        } else if mode == Mode::Mic {
            Phase::Muted
        } else {
            Phase::Paused
        };
        let keep_route_notice = e
            .snapshot()
            .direction(mode)
            .notice_code
            .starts_with("duplex.route_changed");
        e.revoke_consent();
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.phase = phase;
            d.stream = 0;
            d.test_requested = false;
            d.outgoing = false;
            d.requested = false;
            if !keep_route_notice {
                d.notice_code.clear();
                d.notice_arg.clear();
            }
            d.close_confirmed = true;
            d.clear_meter();
            s.pending_add = None;
            s.pending_intent = None;
        });
    }
    fn request_stop(&mut self, e: &Engine, mode: Mode, reason: i64) -> Msg {
        let review = self.pc && self.dir(mode).purpose == 2 && reason == 6;
        if !review {
            self.queue_final_summary(e, mode);
        }
        self.halt(e, mode);
        self.dir_mut(mode).review = review.then(Instant::now);
        if !review && mode == Mode::Mic {
            e.probe.lock().unwrap().clear();
        }
        let id = self.dir(mode).id;
        let seq = self.dir(mode).seq as i64;
        self.dir_mut(mode).stopping = Some(Instant::now());
        let phase = if review {
            Phase::Review
        } else {
            Phase::Stopping
        };
        e.revoke_consent();
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.phase = phase;
            d.stream = 0;
            d.test_requested = false;
            d.outgoing = false;
            d.requested = false;
            d.close_confirmed = false;
            if !review {
                d.notice_code = "audio.stopping.confirm".into();
                d.notice_arg.clear();
                d.clear_meter();
            }
            s.pending_add = None;
            s.pending_intent = None;
        });
        Msg::new(STOP, id, &[reason, seq, mode.code()])
    }
    #[allow(clippy::too_many_arguments)]
    fn prep(
        &mut self,
        e: &Engine,
        mode: Mode,
        purpose: i64,
        id: u64,
        request_id: u64,
        route_gen: i64,
    ) -> Result<Msg> {
        ensure!(
            id != 0 && self.dir_mut(mode).epoch.prepare(id),
            "control.invalid"
        );
        ensure!(
            purpose == 1
                || (mode == Mode::Mic && purpose == 2)
                || (mode == Mode::Speakers && purpose == 3),
            "control.invalid"
        );
        if mode == Mode::Mic {
            e.platform.cancel_probe();
            e.probe.lock().unwrap().clear();
        }
        e.revoke_consent();
        let cancel = e.cancel.load(Acquire);
        let d = self.dir_mut(mode);
        d.id = id;
        d.purpose = purpose;
        d.seq = 0;
        d.first = false;
        d.first_frame = false;
        d.close_confirmed = false;
        d.review = None;
        d.pending_stop = None;
        d.cancel = cancel;
        d.clipped = false;
        d.pending = Some(Instant::now());
        d.started = false;
        d.ack_received = false;
        d.stopping = None;
        d.consent = None;
        d.authorized = None;
        d.requested_at = None;
        d.source_present = false;
        d.accepted_request = None;
        d.acc.end_run();
        d.summary_final_sent = false;
        d.pending_final_summary = None;
        d.peer_summary_final = false;
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.stream = id;
            d.phase = Phase::Preparing;
            d.purpose = purpose;
            d.request_id = request_id;
            d.notice_code.clear();
            d.notice_arg.clear();
            d.outgoing = false;
            d.requested = false;
            d.test_requested = purpose != 1;
            d.test_ms = 0;
            d.source_ready = true;
            d.receiver_ready = false;
            d.first_frame = false;
            d.close_confirmed = false;
            d.clear_meter();
            s.pending_add = None;
            s.pending_intent = None;
        });
        let mut body = vec![
            mode as i64,
            purpose,
            48000,
            if mode == Mode::Mic { 1 } else { 2 },
            240,
            self.settings.profile as i64,
        ];
        if request_id != 0 {
            body.push(request_id as i64);
            body.push(route_gen);
        }
        Ok(Msg::new(PREPARE, id, &body))
    }
    fn start(&mut self, e: &Engine, mode: Mode) -> Result<()> {
        let (cancel, started, accepted) = {
            let d = self.dir(mode);
            (
                d.cancel == e.cancel.load(Acquire) && d.epoch.accepts(d.id) && !d.started,
                d.started,
                d.epoch.accepts(d.id),
            )
        };
        let _ = started;
        ensure!(cancel && accepted, "audio.cancelled");
        if mode == Mode::Mic && self.dir(mode).purpose == 2 && self.pc {
            // PC probe receiver records into memory, no virtual input gate.
            self.dir_mut(mode).started = true;
            self.dir_mut(mode).pending = None;
            self.dir_mut(mode).processor = Processor::new(self.dir(mode).amp(&self.settings));
            e.edit_dir(mode, |s| {
                let d = s.direction_mut(mode);
                d.phase = Phase::Testing;
                d.receiver_ready = true;
            });
            return Ok(());
        }
        {
            let settings = self.settings;
            let transport = self.transport;
            let d = self.dir_mut(mode);
            d.started = true;
            d.pending = None;
            let profile = settings.profile;
            d.output = Playout::new(profile, transport);
            d.processor = Processor::new(d.amp(&settings));
        }
        let id = self.dir(mode).id;
        let source = self.dir(mode).source(self.pc);
        let stereo = mode == Mode::Speakers;
        e.audio.start_dir(mode, id, source, stereo);
        if self.dir(mode).cancel != e.cancel.load(Acquire) {
            e.audio.shut_dir(mode);
            bail!("audio.cancelled");
        }
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.phase = if d.purpose != 1 {
                Phase::Testing
            } else {
                Phase::Waiting
            };
            d.receiver_ready = true;
        });
        Ok(())
    }
    fn authorize(&mut self, e: &Engine, mode: Mode, purpose: i64) -> Msg {
        {
            let d = self.dir_mut(mode);
            d.consent = Some((purpose, e.cancel.load(Acquire), Instant::now()));
        }
        e.revoke_consent();
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.phase = Phase::Preparing;
            d.purpose = purpose;
            d.outgoing = false;
            d.requested = false;
            d.notice_code = "audio.waiting_pc".into();
            d.notice_arg.clear();
        });
        Msg::new(REQUEST, 0, &[mode as i64, purpose])
    }
    fn publish(&self, e: &Engine, mode: Mode, m: Summary, clipped: bool) {
        e.edit_dir(mode, |s| {
            let rtt_us = self.rtt;
            let d = s.direction_mut(mode);
            d.delay = m.current.map(|v| v as f32 / 1000.);
            d.average = m.mean.map(|v| v as f32 / 1000.);
            d.loss = m.loss();
            d.fill = m.fill;
            d.target = m.target;
            d.jitter = m.jitter as f32 / 1000.;
            d.underruns = m.underruns;
            d.overruns = m.overruns;
            d.expected = m.expected;
            d.missing = m.missing;
            d.elapsed = m.elapsed;
            d.warn = m.warning;
            d.rtt = rtt_us.map(|r| r as f32 / 1000.);
            d.remote_peak = m.peak as f32 / 32768.;
            d.clipping = clipped;
        });
    }
    fn publish_remote(&self, e: &Engine, mode: Mode, m: Summary, clipped: bool) {
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.delay = m.current.map(|v| v as f32 / 1000.);
            d.average = m.mean.map(|v| v as f32 / 1000.);
            d.loss = m.loss();
            d.fill = m.fill;
            d.target = m.target;
            d.jitter = m.jitter as f32 / 1000.;
            d.underruns = m.underruns;
            d.overruns = m.overruns;
            d.expected = m.expected;
            d.missing = m.missing;
            d.elapsed = m.elapsed;
            d.warn = m.warning;
            d.rtt = self.rtt.map(|r| r as f32 / 1000.);
            d.remote_peak = m.peak as f32 / 32768.;
            d.clipping = clipped;
        });
    }
    fn set(&mut self, e: &Engine, k: i64, v: i64) -> Result<()> {
        ensure!(self.settings.update(k, v), "control.invalid");
        for d in &mut self.dirs {
            d.output.profile(self.settings.profile);
            let amp = d.amp(&self.settings);
            if d.mode == Mode::Mic {
                d.processor = Processor::new(amp);
            }
        }
        self.settings_revision = self.settings_revision.wrapping_add(1);
        e.edit(|s| {
            s.settings = self.settings;
            s.settings_revision = self.settings_revision;
        });
        Ok(())
    }
    fn apply_state(&mut self, e: &Engine, m: &Msg) -> Result<()> {
        if m.revision != 0 && m.revision < self.settings_revision {
            return Ok(());
        }
        let gain = m.number(2)?;
        let volume = m.number(3)?;
        let profile = m.number(4)?;
        let mut next = self.settings;
        ensure!(
            next.update(1, gain) && next.update(2, volume) && next.update(3, profile),
            "control.invalid"
        );
        self.settings = next;
        self.settings_revision = m.revision.max(self.settings_revision.wrapping_add(1));
        for d in &mut self.dirs {
            d.output.profile(self.settings.profile);
            let amp = d.amp(&self.settings);
            if d.mode == Mode::Mic {
                d.processor = Processor::new(amp);
            }
        }
        e.edit(|s| {
            s.settings = self.settings;
            s.settings_revision = self.settings_revision;
        });
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn tick_media(
        &mut self,
        e: &Engine,
        mode: Mode,
        audio: &mpsc::Sender<Frame>,
        now: i64,
    ) -> Option<Msg> {
        let (started, cancel, source, purpose, id, ack) = {
            let d = self.dir(mode);
            (
                d.started,
                d.cancel,
                d.source(self.pc),
                d.purpose,
                d.id,
                d.ack_received,
            )
        };
        if !started || cancel != e.cancel.load(Acquire) {
            return None;
        }
        if source {
            if purpose == 3 {
                let seq = self.dir(mode).seq;
                if seq >= 150 {
                    self.dir_mut(mode).seq += 1;
                    return None;
                }
                let mut frame = Frame::empty(id, seq, true, now as u64);
                frame.samples = speaker_test(seq);
                self.dir_mut(mode).seq += 1;
                let _ = audio.try_send(frame);
            } else {
                if self.pc && mode == Mode::Speakers && !ack {
                    return None;
                }
                for _ in 0..4 {
                    let seq = self.dir(mode).seq;
                    let Some(f) = e.audio.take_frame_dir(mode, id, seq, now as u64) else {
                        break;
                    };
                    self.dir_mut(mode).seq += 1;
                    let _ = audio.try_send(f);
                }
            }
            return None;
        }
        let mut first = None;
        let deliver = !self.pc || e.platform.has_consumer(mode, &e.audio);
        if !deliver && e.audio.fill_dir(mode) > 0 {
            e.audio.purge_dir(mode);
        }
        let duplex_active = self.dirs[0].started && self.dirs[1].started;
        for _ in 0..4 {
            let offset = self.clock.offset(now).map(|d| -d);
            let popped = self.dirs[mode.index()].output.pop_detailed(now, offset);
            let Some(outcome) = popped else { break };
            let mut f = outcome.frame;
            let settings = self.settings;
            let idx = mode.index();
            let purpose = self.dirs[idx].purpose;
            if purpose == 1 {
                let d = &mut self.dirs[idx];
                // Open the cumulative interval on the receiver only when the
                // first normal frame is actually being issued. Waiting/ready
                // and missing primes never create fake active time.
                if !d.acc.is_interval_active() && f.is_some() && d.id != 0 {
                    d.acc.begin_run(d.id, settings.profile);
                }
                let boundary = Some(DelayBoundary::App);
                d.acc.record_position(bm_metrics::DueEvent {
                    boundary,
                    delay_us: outcome.delay_us,
                    frame_present: f.is_some(),
                    underrun_event: outcome.underrun_event,
                    overrun_events: outcome.overrun_event as u32,
                    fill_us: Some(outcome.fill_ms as i64 * 1000),
                    target_us: Some(outcome.target_ms as i64 * 1000),
                    duplex_active,
                    route_changed: false,
                });
            }
            match f.as_mut() {
                Some(frame) => {
                    let amp = self.dirs[idx].amp(&settings);
                    let (peak_l, peak_r, clipped) = self.dirs[idx].processor.apply_lr(frame, amp);
                    let level = peak_l.max(peak_r);
                    self.dirs[idx].clipped |= clipped;
                    let dir_mode = self.dirs[idx].mode;
                    let purpose = self.dirs[idx].purpose;
                    let is_first = !self.dirs[idx].first;
                    let seq = frame.seq;
                    let dir_id = self.dirs[idx].id;
                    let positions = self.dirs[idx].output.positions;
                    e.edit_dir(dir_mode, |s| {
                        let snap = s.direction_mut(dir_mode);
                        snap.peak = snap.peak.max(level as f32 / 32768.);
                        snap.peak_l = snap.peak_l.max(peak_l as f32 / 32768.);
                        snap.peak_r = snap.peak_r.max(peak_r as f32 / 32768.);
                        snap.clipping |= clipped;
                    });
                    if is_first {
                        self.dirs[idx].first = true;
                        self.dirs[idx].first_frame = true;
                        e.edit_dir(mode, |s| {
                            let snap = s.direction_mut(mode);
                            snap.first_frame = true;
                            if purpose == 1 {
                                snap.phase = Phase::Live;
                            }
                        });
                        first = Some(Msg::new(FIRST, dir_id, &[seq as i64, 1]));
                    }
                    if purpose == 2 {
                        let mut probe = e.probe.lock().unwrap();
                        probe.record(&frame.samples[..240]);
                        let time = probe.duration();
                        e.edit_dir(mode, |s| {
                            let snap = s.direction_mut(mode);
                            snap.test_ms = time;
                            s.probe_ready = time > 0;
                        });
                    } else if deliver {
                        e.audio.enqueue_dir(mode, frame, positions);
                    }
                }
                None => {
                    let purpose = self.dirs[idx].purpose;
                    if purpose == 2 {
                        let mut probe = e.probe.lock().unwrap();
                        probe.record(&[0; 240]);
                        let time = probe.duration();
                        e.edit_dir(mode, |s| {
                            let snap = s.direction_mut(mode);
                            snap.test_ms = time;
                        });
                    } else if deliver {
                        let mode_stereo = self.dirs[idx].mode == Mode::Speakers;
                        let id = self.dirs[idx].id;
                        let pos = self.dirs[idx].output.positions;
                        e.audio
                            .enqueue_dir(mode, &Frame::empty(id, 0, mode_stereo, 0), pos);
                    }
                }
            }
        }
        // Drain bounded playout observations after pops; never accumulate
        // unbounded event history in the worker.
        let ev = self.dirs[mode.index()].output.take_events();
        let acc = &mut self.dirs[mode.index()].acc;
        if ev.jitter_lost || ev.seq_jump_events > 0 {
            acc.mark_lost_observation();
        }
        for &j in ev.jitter_values() {
            acc.record_jitter(j as i64);
        }
        first
    }
    /// Update the local receiver snapshot (and optionally encode SESSION_STATS)
    /// at most once per periodic tick or at stream finalization. The message has
    /// no queue/backlog: one latest snapshot replaces the previous revision.
    fn publish_local_summary(
        &mut self,
        e: &Engine,
        mode: Mode,
        final_stream: bool,
        periodic: bool,
    ) -> Option<Msg> {
        let idx = mode.index();
        if self.dirs[idx].source(self.pc) {
            return None;
        }
        if self.dirs[idx].summary_final_sent {
            return None;
        }
        if final_stream {
            self.dirs[idx].acc.end_run();
        }
        let snap = self.dirs[idx].acc.snapshot(final_stream);
        if snap.stream_count == 0 || snap.expected == 0 {
            return None;
        }
        let boundary = summary_boundary_code(&snap);
        e.edit_dir(mode, |s| {
            let d = s.direction_mut(mode);
            d.summary = Some(snap.clone());
            d.summary_from_peer = false;
            d.summary_final = final_stream;
            d.boundary = boundary;
        });
        if !self.summaries || (!final_stream && !periodic) {
            return None;
        }
        let stream = self.dirs[idx].id;
        if stream == 0 {
            return None;
        }
        if final_stream {
            self.dirs[idx].summary_final_sent = true;
        }
        self.dirs[idx].summary_rev = self.dirs[idx].summary_rev.wrapping_add(1).max(1);
        let rev = self.dirs[idx].summary_rev;
        let wire = summary_to_wire(&snap);
        match wire.encode_body(stream) {
            Ok(mut m) => {
                m.revision = rev;
                Some(m)
            }
            Err(_) => None,
        }
    }
    fn queue_final_summary(&mut self, e: &Engine, mode: Mode) {
        let idx = mode.index();
        if self.dirs[idx].source(self.pc) || self.dirs[idx].pending_final_summary.is_some() {
            return;
        }
        if let Some(m) = self.publish_local_summary(e, mode, true, false) {
            self.dirs[idx].pending_final_summary = Some(m);
        }
    }
    fn flush_pending_summaries(&mut self, outbox: &mut Vec<Msg>) {
        for mode in DIRS {
            if let Some(m) = self.dirs[mode.index()].pending_final_summary.take() {
                outbox.push(m);
            }
        }
    }
}

fn mode_from_code(code: i64) -> Option<Mode> {
    match ModeCode::from_code(code)? {
        ModeCode::Mic => Some(Mode::Mic),
        ModeCode::Speakers => Some(Mode::Speakers),
    }
}
fn mode_to_code(mode: Mode) -> ModeCode {
    match mode {
        Mode::Mic => ModeCode::Mic,
        Mode::Speakers => ModeCode::Speakers,
    }
}
fn summary_boundary_code(s: &SessionSummary) -> u8 {
    if s.app.n == 0 && s.system.n == 0 {
        0
    } else if s.app.n >= s.system.n {
        DelayBoundary::App.code() as u8
    } else {
        DelayBoundary::System.code() as u8
    }
}
fn summary_to_wire(s: &SessionSummary) -> WireSessionStats {
    WireSessionStats {
        schema: s.schema as i64,
        direction: mode_to_code(s.direction),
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
fn wire_to_summary(w: &WireSessionStats) -> SessionSummary {
    let direction = match w.direction {
        ModeCode::Mic => Mode::Mic,
        ModeCode::Speakers => Mode::Speakers,
    };
    SessionSummary {
        schema: w.schema as u16,
        direction,
        final_stream: w.final_stream,
        active_us: w.active_us,
        expected: w.expected as u64,
        missing: w.missing as u64,
        underruns: w.underruns.map(|v| v as u64),
        overruns: w.overruns.map(|v| v as u64),
        fill_us: w.fill_us,
        target_us: w.target_us,
        jitter_n: w.jitter_n as u64,
        jitter_p95_us: w.jitter_p95_us,
        target_changes: w.target_changes as u64,
        preset_mask: w.preset_mask as u32,
        flags: w.flags as u32,
        stream_count: w.stream_count as u32,
        app: DelayStats {
            n: w.app_n as u64,
            sum_us: w.app_sum_us,
            p50_us: w.app_p50_us,
            p95_us: w.app_p95_us,
            max_us: w.app_max_us,
        },
        system: DelayStats {
            n: w.system_n as u64,
            sum_us: w.system_sum_us,
            p50_us: w.system_p50_us,
            p95_us: w.system_p95_us,
            max_us: w.system_max_us,
        },
        rtt_n: w.rtt_n as u64,
        rtt_sum_us: w.rtt_sum_us,
        method: w.method as u32,
    }
}
async fn send(tx: &mut ControlTx, m: Msg) -> Result<()> {
    timeout(Duration::from_secs(1), tx.send(m)).await??;
    Ok(())
}
async fn send_id(tx: &mut ControlTx, m: Msg) -> Result<u64> {
    timeout(Duration::from_secs(1), tx.send_id(m)).await?
}

fn intent_data(m: &Msg) -> Result<IntentData> {
    let request = m.number(0)?;
    ensure!(request > 0, "control.invalid");
    let mode = ModeCode::from_code(m.number(1)?).context("control.invalid")?;
    let mode = match mode {
        ModeCode::Mic => Mode::Mic,
        ModeCode::Speakers => Mode::Speakers,
    };
    let purpose = m.number(2)?;
    let operation = m.number(3)?;
    let route_gen = m.number(4)?;
    ensure!(
        matches!(purpose, 1..=3) && matches!(operation, 1 | 2),
        "control.invalid"
    );
    Ok(IntentData {
        request: request as u64,
        mode,
        purpose,
        operation,
        route_gen,
    })
}
fn intent_msg(data: &IntentData, reply_to: u64) -> Msg {
    let mut m = Msg::intent(
        data.request as i64,
        match data.mode {
            Mode::Mic => ModeCode::Mic,
            Mode::Speakers => ModeCode::Speakers,
        },
        data.purpose,
        data.operation,
        data.route_gen,
    );
    m.reply = reply_to;
    m
}

fn dir_of_stream(st: &Stream, stream: u64) -> Option<Mode> {
    if stream != 0 {
        for d in &st.dirs {
            if d.id == stream {
                return Some(d.mode);
            }
        }
    }
    None
}
fn dir_of_stop(st: &Stream, m: &Msg) -> Mode {
    if let Some(mode) = dir_of_stream(st, m.stream) {
        return mode;
    }
    if let Ok(code) = m.number(2)
        && let Some(c) = ModeCode::from_code(code)
    {
        return match c {
            ModeCode::Mic => Mode::Mic,
            ModeCode::Speakers => Mode::Speakers,
        };
    }
    Mode::Mic
}

pub(super) async fn run(
    e: &Arc<Engine>,
    pc: bool,
    transport: TransportKind,
    link: Link,
    rx: &mut Commands,
    leases: &mut [Option<Box<dyn Send>>; 2],
) -> Result<()> {
    let mut ctrl = link.rx;
    let mut tx = link.tx;
    let mut input = link.audio_in;
    let mut output = link.audio_out;
    let link_ext = link.extension;
    let summaries = link.summaries;
    if link.transport != transport {
        bail!("incompatible transport");
    }
    let duplex_capable = link.extension && link.max_live >= 2;
    let (messages, mut incoming) = mpsc::channel(64);
    let (audio, mut frames) = mpsc::channel::<Frame>(4);
    let (media, mut received) = mpsc::channel(32);
    let mut tasks = JoinSet::<Result<()>>::new();
    tasks.spawn(async move {
        loop {
            let m = ctrl.recv().await?;
            messages.send(m).await?;
        }
    });
    tasks.spawn(async move {
        loop {
            let f = input.recv().await?;
            let _ = media.try_send(f);
        }
    });
    let gate = e.audio.clone();
    tasks.spawn(async move {
        while let Some(f) = frames.recv().await {
            let mode = if f.stereo { Mode::Speakers } else { Mode::Mic };
            if f.stream != 0 && f.stream == gate.gate_dir(mode) {
                timeout(Duration::from_millis(200), output.send(&f)).await??;
            }
        }
        Ok(())
    });
    let snapshot = e.snapshot();
    let mut selected = snapshot.mode;
    let mut st = Stream::new(
        pc,
        transport,
        &snapshot,
        link_ext,
        duplex_capable,
        summaries,
    );
    if pc {
        let state = st.state(selected);
        send(&mut tx, state).await?;
    }
    // Phone reports its local route periodically/before add begins. Sending it
    // right after confirm lets the PC enable duplex on verified wired routes.
    if !pc && link_ext {
        let s = e.snapshot();
        send(
            &mut tx,
            Msg::route(s.route_generation, s.route_eligible, s.route_reason),
        )
        .await?;
    }
    let mut clock = interval(Duration::from_millis(100));
    let mut heart = Instant::now();
    let mut ticks: u64 = 0;
    let mut report = interval(Duration::from_millis(250));
    let mut pcm = interval(Duration::from_millis(5));
    for timer in [&mut pcm, &mut report, &mut clock] {
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    }
    let mut last_ping = 0i64;
    let mut report_ticks: u32 = 0;

    let handle_route = |st: &mut Stream,
                        e: &Arc<Engine>,
                        generation: i64,
                        eligible: bool,
                        reason: i64,
                        outbox: &mut Vec<Msg>,
                        from_peer: bool| {
        e.set_route(generation, eligible, reason);
        if !from_peer && !pc && link_ext {
            outbox.push(Msg::route(generation, eligible, reason));
        }
        let snap = e.snapshot();
        let duplex_active = snap.mic.phase.active() && snap.speakers.phase.active();
        if duplex_active && !eligible {
            // Route lost during duplex: close both dangerous flows immediately,
            // never silently fall back to the built-in speaker.
            for mode in DIRS {
                let d = st.dir(mode);
                if d.started || d.epoch.current().is_some() || d.pending_stop.is_some() {
                    let id = d.id;
                    let seq = d.seq as i64;
                    st.dir_mut(mode).acc.mark_route_change();
                    st.halt(e, mode);
                    st.dir_mut(mode).review = None;
                    e.edit_dir(mode, |s| {
                        let d = s.direction_mut(mode);
                        d.phase = if mode == Mode::Mic {
                            Phase::Muted
                        } else {
                            Phase::Paused
                        };
                        d.stream = 0;
                        d.outgoing = false;
                        d.requested = false;
                        d.test_requested = false;
                        d.close_confirmed = true;
                        d.notice_code = "duplex.route_changed".into();
                        d.notice_arg.clear();
                        d.clear_meter();
                        s.pending_add = None;
                        s.pending_intent = None;
                    });
                    outbox.push(Msg::new(STOP, id, &[7, seq, mode.code()]));
                }
            }
            if !pc {
                e.probe.lock().unwrap().clear();
            }
        }
    };

    loop {
        let mut outbox: Vec<Msg> = Vec::new();
        tokio::select! {
        _ = tasks.join_next() => bail!("link.closed"),
        action = rx.recv() => {
            let Some(action) = action else { return Ok(()) };
            match action {
                Action::Disconnect | Action::Forget => {
                    let forget = matches!(action, Action::Forget);
                    // Stop every active direction and ask the peer to close both.
                    let mut close_ids = Vec::new();
                    for mode in DIRS {
                        let active = st.dir(mode).epoch.current().is_some()
                            || st.dir(mode).started
                            || st.dir(mode).pending_stop.is_some();
                        if active {
                            let id = st.dir(mode).id;
                            close_ids.push((mode, id));
                        }
                    }
                    for mode in DIRS {
                        st.queue_final_summary(e, mode);
                    }
                    for mode in DIRS {
                        st.stop_dir(e, mode, false);
                    }
                    st.flush_pending_summaries(&mut outbox);
                    if forget {
                        outbox.push(Msg::new(FORGET, 0, &[]));
                    } else if close_ids.is_empty() {
                        outbox.push(Msg::new(STOP, 0, &[3, st.dir(selected).seq as i64, selected.code()]));
                    } else {
                        for (mode, id) in close_ids {
                            outbox.push(Msg::new(STOP, id, &[3, st.dir(mode).seq as i64, mode.code()]));
                        }
                    }
                    for msg in outbox.drain(..) {
                        if send(&mut tx, msg).await.is_err() {
                            break;
                        }
                        let _ = timeout(Duration::from_millis(450), async {
                            while let Some(m) = incoming.recv().await {
                                if matches!(m.kind, STOPPED | ACK | FORGET) {
                                    break;
                                }
                            }
                        })
                        .await;
                    }
                    return Ok(());
                }
                Action::Fault(code) => {
                    let mode = selected;
                    let m = st.request_stop(e, mode, 7);
                    outbox.push(m);
                    e.edit_dir(mode, |s| {
                        let d = s.direction_mut(mode);
                        d.notice_code = "audio.fault".into();
                        d.notice_arg = code.chars().take(48).collect();
                    });
                }
                Action::Stop | Action::StopDirection(_) | Action::StopAll | Action::FinishTest => {
                    // Determine affected directions. Legacy Stop affects the
                    // selected direction only when it is the active one, else
                    // the sole active direction.
                    let mut targets: Vec<Mode> = Vec::new();
                    let finish = matches!(action, Action::FinishTest);
                    match action {
                        Action::StopAll => targets.extend(DIRS),
                        Action::StopDirection(m) => targets.push(m),
                        Action::FinishTest => {
                            if st.dir(selected).epoch.current().is_some()
                                || st.dir(selected).started
                                || st.dir(selected).consent.is_some()
                            {
                                targets.push(selected);
                            } else {
                                for m in DIRS {
                                    if st.dir(m).purpose == 2 && st.dir(m).epoch.current().is_some() {
                                        targets.push(m);
                                    }
                                }
                            }
                        }
                        Action::Stop => {
                            let sel_active = st.dir(selected).epoch.current().is_some()
                                || st.dir(selected).started
                                || st.dir(selected).pending.is_some()
                                || st.dir(selected).consent.is_some()
                                || st.dir(selected).review.is_some()
                                || e.snapshot().direction(selected).phase == Phase::Review;
                            if sel_active {
                                targets.push(selected);
                            } else {
                                for m in DIRS {
                                    if st.dir(m).epoch.current().is_some()
                                        || st.dir(m).started
                                        || st.dir(m).pending.is_some()
                                        || st.dir(m).consent.is_some()
                                        || st.dir(m).review.is_some()
                                    {
                                        targets.push(m);
                                        break;
                                    }
                                }
                            }
                        }
                        _ => {
                            targets.push(selected);
                        }
                    }
                    if matches!(action, Action::StopAll) {
                        // Clear pending adds/intents and cancel attempts too.
                        if let Some(out) = st.outgoing_intent.take() {
                            outbox.push(Msg::cancel(out.data.request as i64, match out.data.mode { Mode::Mic => ModeCode::Mic, Mode::Speakers => ModeCode::Speakers }, 1));
                        }
                        if let Some(inc) = st.incoming_intent.take() {
                            outbox.push(Msg::cancel(inc.data.request as i64, match inc.data.mode { Mode::Mic => ModeCode::Mic, Mode::Speakers => ModeCode::Speakers }, 1));
                        }
                        e.edit(|s| {
                            s.pending_add = None;
                            s.pending_intent = None;
                        });
                        e.probe.lock().unwrap().clear();
                    }
                    let mut handled = false;
                    for mode in targets {
                        let d = st.dir(mode);
                        let active = d.epoch.current().is_some()
                            || d.started
                            || d.consent.is_some()
                            || d.pending_stop.is_some()
                            || d.authorized.is_some()
                            || d.pending.is_some();
                        if active {
                            handled = true;
                            let review_needed = finish
                                && pc
                                && mode == Mode::Mic
                                && d.purpose == 2
                                && (e.snapshot().direction(mode).test_ms > 0 || d.started);
                            let reason = if review_needed {
                                6
                            } else if mode == Mode::Speakers {
                                2
                            } else {
                                1
                            };
                            let m = st.request_stop(e, mode, reason);
                            outbox.push(m);
                        } else if st.dir(mode).review.is_some() || e.snapshot().direction(mode).phase == Phase::Review {
                            // Discard probe/review state without touching link.
                            handled = true;
                            let review = st.dir(mode).review.is_some();
                            let _ = review;
                            st.stop_dir(e, mode, false);
                        }
                    }
                    if !handled && !matches!(action, Action::StopAll) {
                        // A pending attempt without accepted stream is cancelled
                        // locally and the peer is notified via CANCEL.
                        let mode = match action {
                            Action::StopDirection(m) => m,
                            _ => selected,
                        };
                        let request = if let Some(inc) = st.incoming_intent.take() {
                            if inc.data.mode == mode {
                                let r = inc.data.request as i64;
                                let code = match mode { Mode::Mic => ModeCode::Mic, Mode::Speakers => ModeCode::Speakers };
                                Some((r, code))
                            } else {
                                st.incoming_intent = Some(inc);
                                None
                            }
                        } else if let Some(out) = st.outgoing_intent.take() {
                            if out.data.mode == mode {
                                let r = out.data.request as i64;
                                let code = match mode { Mode::Mic => ModeCode::Mic, Mode::Speakers => ModeCode::Speakers };
                                Some((r, code))
                            } else {
                                st.outgoing_intent = Some(out);
                                None
                            }
                        } else {
                            None
                        };
                        if let Some((r, code)) = request {
                            outbox.push(Msg::cancel(r, code, 1));
                        }
                        let d = st.dir_mut(mode);
                        d.consent = None;
                        d.authorized = None;
                        d.requested_at = None;
                        d.pending = None;
                        d.accepted_request = None;
                        e.edit_dir(mode, |s| {
                            {
                                let d = s.direction_mut(mode);
                                d.outgoing = false;
                                d.requested = false;
                                d.test_requested = false;
                                d.notice_code.clear();
                                d.notice_arg.clear();
                                if !d.phase.active() {
                                    d.phase = if mode == Mode::Mic { Phase::Muted } else { Phase::Paused };
                                }
                            }
                            if s.pending_add == Some(mode) { s.pending_add = None; }
                            if s.pending_intent == Some(mode) { s.pending_intent = None; }
                        });
                    }
                }
                Action::ResourceClosed(id) => {
                    let mut found = None;
                    for mode in DIRS {
                        if st.dir(mode).pending_stop.is_some() {
                            let (stream, reason, review, _) = st.dir(mode).pending_stop.unwrap();
                            if id == stream || id == 0 || id == st.dir(mode).id {
                                found = Some((mode, stream, reason, review, id));
                                break;
                            }
                        }
                    }
                    if let Some((mode, stream, reason, review, id)) = found {
                        st.dir_mut(mode).pending_stop = None;
                        if id == 0 || id != stream {
                            outbox.push(Msg::new(STOPPED, stream, &[reason, st.dir(mode).seq as i64, 0, mode.code()]));
                            bail!("resource.close_rejected");
                        }
                        st.stop_dir(e, mode, review);
                        outbox.push(Msg::new(STOPPED, stream, &[reason, st.dir(mode).seq as i64, 1, mode.code()]));
                    }
                }
                Action::Replay if pc => {
                    let mode = if e.snapshot().direction(Mode::Mic).phase == Phase::Review {
                        Mode::Mic
                    } else {
                        selected
                    };
                    if st.dir(mode).review.is_some() || e.snapshot().direction(mode).phase == Phase::Review {
                        let data = e.probe.lock().unwrap().take();
                        let pcm = Zeroizing::new(data.iter().flat_map(|x| x.to_le_bytes()).collect());
                        st.stop_dir(e, mode, false);
                        if let Err(err) = e.platform.listen_probe(pcm) {
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.notice_code = match err {
                                    RouteError::Missing => "probe.no_output".into(),
                                    RouteError::AccessDenied => "probe.denied".into(),
                                    _ => "probe.failed".into(),
                                };
                            });
                        }
                    }
                }
                Action::Change(mode) | Action::SelectSingle(mode) => {
                    if mode != selected || st.dir(mode).started {
                        // Ordinary single-mode switch closes all active flows first.
                        // The peer stops its local resources when it receives MODE;
                        // never use STOP reason=3 here (that means full disconnect).
                        for m in DIRS {
                            st.stop_dir(e, m, false);
                        }
                        st.review_clear(e);
                        let old = selected;
                        selected = mode;
                        if pc {
                            leases[old.index()] = None;
                            leases[mode.index()] = None;
                            match e.platform.route(mode, e.audio.clone()) {
                                Ok(owner) => leases[mode.index()] = Some(owner),
                                Err(err) => {
                                    e.edit(|s| {
                                        s.mode = mode;
                                        s.phase = Phase::Ready;
                                        s.notice_code = err.code().into();
                                        s.notice_arg.clear();
                                    });
                                }
                            }
                        }
                        e.edit(|s| {
                            s.mode = mode;
                            let m = s.direction_mut(mode);
                            m.phase = Phase::Ready;
                            m.notice_code.clear();
                            m.notice_arg.clear();
                            let other = s.direction_mut(mode.other());
                            if !other.phase.active() {
                                other.phase = if mode.other() == Mode::Mic { Phase::Muted } else { Phase::Paused };
                            }
                            s.notice_code.clear();
                            s.notice_arg.clear();
                        });
                        outbox.push(Msg::new(MODE, 0, &[mode as i64]));
                    }
                }
                Action::AddDirection(mode) => {
                    // Explicit second-direction action. Single mode stays the default.
                    let snap = e.snapshot();
                    let other = snap.direction(mode.other());
                    let target = snap.direction(mode);
                    let issue = if !duplex_capable {
                        Some("duplex.incompatible")
                    } else if !snap.route_eligible {
                        Some("duplex.not_eligible")
                    } else if st.outgoing_intent.is_some() || st.incoming_intent.is_some() {
                        Some("duplex.busy")
                    } else if !matches!(other.phase, Phase::Live | Phase::Waiting)
                    {
                        Some("duplex.no_primary")
                    } else if other.purpose != 1
                        || other.phase == Phase::Review
                        || st.dir(mode.other()).stopping.is_some()
                        || st.dir(mode.other()).pending_stop.is_some()
                    {
                        Some("duplex.busy")
                    } else if target.phase.active()
                        || target.stream != 0
                        || target.phase == Phase::Review
                        || target.test_requested
                    {
                        Some("duplex.target_busy")
                    } else {
                        None
                    };
                    if let Some(code) = issue {
                        e.edit_dir(mode, |s| {
                            let d = s.direction_mut(mode);
                            d.notice_code = code.into();
                            d.notice_arg.clear();
                        });
                    } else if pc {
                        // PC initiates an explicit add and waits for phone consent.
                        let request = st.next_request_id;
                        st.next_request_id += 2;
                        let data = IntentData {
                            request,
                            mode,
                            purpose: 1,
                            operation: 2,
                            route_gen: snap.route_generation,
                        };
                        let msg = intent_msg(&data, 0);
                        let id = send_id(&mut tx, msg).await?;
                        let _ = id;
                        st.outgoing_intent = Some(OutgoingIntent {
                            data: data.clone(),
                            since: Instant::now(),
                        });
                        e.edit(|s| {
                            s.pending_add = Some(mode);
                            let d = s.direction_mut(mode);
                            d.request_id = request;
                            d.purpose = 1;
                            d.outgoing = true;
                            d.notice_code = "duplex.wait_phone".into();
                            d.notice_arg.clear();
                        });
                    } else {
                        // Phone-side add is initiated through start_authorized.
                        e.edit_dir(mode, |s| {
                            let d = s.direction_mut(mode);
                            d.notice_code = "duplex.use_consent".into();
                        });
                    }
                }
                Action::IntentReply { request, direction, purpose } => {
                    let _ = (request, direction, purpose);
                }
                Action::CancelDirection(mode) => {
                    let mut cancel_req = None;
                    if let Some(inc) = st.incoming_intent.take() {
                        if inc.data.mode == mode {
                            let code = mode_code(mode);
                            cancel_req = Some((inc.data.request as i64, code, 1));
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.requested = false;
                                d.outgoing = false;
                                d.notice_code = "duplex.cancelled".into();
                                s.pending_intent = None;
                            });
                        } else {
                            st.incoming_intent = Some(inc);
                        }
                    }
                    if cancel_req.is_none()
                        && let Some(out) = st.outgoing_intent.take()
                    {
                        if out.data.mode == mode {
                            cancel_req = Some((out.data.request as i64, mode_code(mode), 1));
                            let d = st.dir_mut(mode);
                            d.consent = None;
                            d.accepted_request = None;
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.outgoing = false;
                                d.requested = false;
                                d.notice_code = "duplex.cancelled".into();
                                s.pending_add = None;
                            });
                        } else {
                            st.outgoing_intent = Some(out);
                        }
                    }
                    if let Some((r, code, reason)) = cancel_req {
                        outbox.push(Msg::cancel(r, code, reason));
                    } else if st.dir(mode).epoch.current().is_some() || st.dir(mode).started {
                        let reason = if mode == Mode::Speakers { 2 } else { 1 };
                        let m = st.request_stop(e, mode, reason);
                        outbox.push(m);
                    } else {
                        let d = st.dir_mut(mode);
                        d.consent = None;
                        d.authorized = None;
                        d.requested_at = None;
                        d.pending = None;
                        e.edit_dir(mode, |s| {
                            {
                                let d = s.direction_mut(mode);
                                d.outgoing = false;
                                d.requested = false;
                                d.test_requested = false;
                                d.notice_code.clear();
                                d.notice_arg.clear();
                                if d.phase.active() && d.phase != Phase::Live {
                                    d.phase = if mode == Mode::Mic { Phase::Muted } else { Phase::Paused };
                                }
                            }
                            if s.pending_add == Some(mode) { s.pending_add = None; }
                            if s.pending_intent == Some(mode) { s.pending_intent = None; }
                        });
                    }
                }
                Action::RouteChanged { generation, eligible, reason } => {
                    handle_route(&mut st, e, generation, eligible, reason, &mut outbox, false);
                }
                Action::DirectionLifecycle(_) => {}
                Action::Test => {
                    let snap = e.snapshot();
                    let other = snap.direction(selected.other());
                    if st.dir(selected).phase_busy(&e.snapshot()) || other.phase.active() {
                        e.edit_dir(selected, |s| {
                            let d = s.direction_mut(selected);
                            d.notice_code = "test.stop_all_first".into();
                            d.notice_arg.clear();
                        });
                    } else if !st.dir(selected).started && st.dir(selected).pending.is_none() && st.dir(selected).stopping.is_none() {
                        let purpose = if selected == Mode::Mic { 2 } else { 3 };
                        if pc {
                            let d = st.dir_mut(selected);
                            d.authorized = (selected == Mode::Speakers).then_some((purpose, e.cancel.load(Acquire)));
                            d.requested_at = Some(Instant::now());
                            e.edit_dir(selected, |s| {
                                let d = s.direction_mut(selected);
                                d.notice_code = "audio.waiting_phone".into();
                                d.notice_arg.clear();
                                d.test_requested = true;
                                d.outgoing = true;
                                d.requested = false;
                            });
                            outbox.push(Msg::new(REQUEST, 0, &[selected as i64, purpose]));
                        } else if selected == Mode::Mic || e.snapshot().direction(selected).requested {
                            outbox.push(st.authorize(e, selected, purpose));
                        } else {
                            outbox.push(Msg::new(REQUEST, 0, &[selected as i64, 1]));
                            e.edit_dir(selected, |s| {
                                let d = s.direction_mut(selected);
                                d.outgoing = true;
                                d.notice_code = "audio.waiting_pc".into();
                            });
                        }
                    }
                }
                Action::Request | Action::Start => {
                    // Android start is only accepted through a bound one-shot
                    // grant queued as StartGranted; legacy Action::Start on the
                    // phone must never open a capture request.
                    if !pc && matches!(action, Action::Start) {
                        continue;
                    }
                    let snap = e.snapshot();
                    let other = snap.direction(selected.other());
                    if other.phase.active() {
                        // Legacy single-direction start cannot create duplex.
                        e.edit_dir(selected, |s| {
                            let d = s.direction_mut(selected);
                            d.notice_code = "duplex.use_add".into();
                            d.notice_arg.clear();
                        });
                    } else if !st.dir(selected).started && st.dir(selected).pending.is_none() && st.dir(selected).stopping.is_none() {
                        let test = e.snapshot().direction(selected).test_requested;
                        let purpose = if test { if selected == Mode::Mic { 2 } else { 3 } } else { 1 };
                        if matches!(action, Action::Request) && pc {
                            // PC "ask phone" for Mic.
                            let d = st.dir_mut(selected);
                            d.authorized = None;
                            d.requested_at = Some(Instant::now());
                            e.edit_dir(selected, |s| {
                                let d = s.direction_mut(selected);
                                d.outgoing = true;
                                d.requested = false;
                                d.notice_code = "audio.waiting_phone".into();
                            });
                            outbox.push(Msg::new(REQUEST, 0, &[selected as i64, purpose]));
                        } else if pc {
                            let d = st.dir_mut(selected);
                            d.authorized = (selected == Mode::Speakers).then_some((purpose, e.cancel.load(Acquire)));
                            d.requested_at = Some(Instant::now());
                            e.edit_dir(selected, |s| {
                                let d = s.direction_mut(selected);
                                d.notice_code = "audio.waiting_phone".into();
                                d.outgoing = true;
                                d.requested = false;
                                d.test_requested = test;
                            });
                            outbox.push(Msg::new(REQUEST, 0, &[selected as i64, purpose]));
                        } else if selected == Mode::Mic || e.snapshot().direction(selected).requested {
                            outbox.push(st.authorize(e, selected, purpose));
                        } else {
                            outbox.push(Msg::new(REQUEST, 0, &[selected as i64, 1]));
                            e.edit_dir(selected, |s| {
                                let d = s.direction_mut(selected);
                                d.outgoing = true;
                                d.notice_code = "audio.waiting_pc".into();
                            });
                        }
                    }
                }
                Action::StartGranted(mode, purpose) => {
                    if !pc && e.consume_start_grant(mode, purpose) {
                        let snap = e.snapshot();
                        let mc = mode_code(mode);
                        // Incoming PC INTENT awaiting this precise user action.
                        let matches_incoming = st.incoming_intent.as_ref().is_some_and(|inc| {
                            inc.data.mode == mode
                                && inc.data.purpose == purpose
                                && inc.since.elapsed() < Duration::from_secs(30)
                        });
                        if matches_incoming {
                            let inc = st.incoming_intent.take().unwrap();
                            let cancel = e.cancel.load(Acquire);
                            let d = st.dir_mut(mode);
                            d.consent = Some((purpose, cancel, Instant::now()));
                            d.accepted_request = Some((inc.data.request, inc.data.route_gen));
                            st.outgoing_intent = None;
                            outbox.push(intent_msg(&inc.data, inc.msg_id));
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.requested = false;
                                d.outgoing = true;
                                d.test_requested = purpose != 1;
                                d.notice_code = "duplex.wait_pc".into();
                                d.notice_arg.clear();
                                s.pending_intent = None;
                                s.pending_add = Some(mode);
                            });
                        } else {
                            // Phone-initiated add while the other direction is
                            // already active: explicit INTENT handshake.
                            let other = snap.direction(mode.other());
                            if other.phase.active() {
                                if !st.duplex_capable || !snap.route_eligible {
                                    let code = if !st.duplex_capable { "duplex.incompatible" } else { "duplex.not_eligible" };
                                    e.edit_dir(mode, |s| {
                                        let d = s.direction_mut(mode);
                                        d.notice_code = code.into();
                                        d.notice_arg.clear();
                                    });
                                    e.revoke_direction_consent(mode);
                                } else {
                                    let request = st.next_request_id;
                                    st.next_request_id += 2;
                                    let data = IntentData {
                                        request,
                                        mode,
                                        purpose,
                                        operation: 2,
                                        route_gen: snap.route_generation,
                                    };
                                    let msg = intent_msg(&data, 0);
                                    let sent = send_id(&mut tx, msg).await?;
                                    let _ = sent;
                                    let cancel = e.cancel.load(Acquire);
                                    let d = st.dir_mut(mode);
                                    d.consent = Some((purpose, cancel, Instant::now()));
                                    d.accepted_request = Some((data.request, data.route_gen));
                                    st.outgoing_intent = Some(OutgoingIntent {
                                        data: data.clone(),
                                        since: Instant::now(),
                                    });
                                    e.edit_dir(mode, |s| {
                                        let d = s.direction_mut(mode);
                                        d.request_id = request;
                                        d.purpose = purpose;
                                        d.test_requested = purpose != 1;
                                        d.outgoing = true;
                                        d.notice_code = "duplex.wait_pc".into();
                                        d.notice_arg.clear();
                                        s.pending_add = Some(mode);
                                    });
                                }
                            } else {
                                // Ordinary single-direction consent path.
                                let _ = mc;
                                if mode == Mode::Mic || snap.direction(mode).requested {
                                    outbox.push(st.authorize(e, mode, purpose));
                                } else {
                                    // Speakers requires the desktop-side start.
                                    outbox.push(Msg::new(REQUEST, 0, &[mode as i64, 1]));
                                    let now = Instant::now();
                                    st.dir_mut(mode).requested_at = Some(now);
                                    e.edit_dir(mode, |s| {
                                        let d = s.direction_mut(mode);
                                        d.outgoing = true;
                                        d.requested = false;
                                        d.notice_code = "audio.waiting_pc".into();
                                    });
                                }
                            }
                        }
                    }
                }
                Action::Gain(_) | Action::Volume(_) | Action::Profile(_) => {
                    let (k, v) = match action {
                        Action::Gain(v) => (1, v as i64),
                        Action::Volume(v) => (2, v as i64),
                        Action::Profile(v) => (3, v as i64),
                        _ => unreachable!(),
                    };
                    if pc {
                        st.set(e, k, v)?;
                        outbox.push(st.state(selected));
                    } else {
                        let mut m = Msg::new(SET, st.dir(selected).id, &[k, v]);
                        m.revision = st.settings_revision;
                        outbox.push(m);
                    }
                }
                _ => {}
            }
        }
        item = incoming.recv() => {
            let m = item.context("link.closed")?;
            let now = e.ns();
            heart = Instant::now();
            match m.kind {
                PING => {
                    let mut r = Msg::new(PONG, 0, &[m.number(0)?, now, e.ns()]);
                    r.reply = m.id;
                    outbox.push(r);
                }
                PONG => {
                    let t = m.number(0)?;
                    if t == last_ping
                        && let Some(rtt_ns) =
                            st.clock.sample([t, m.number(1)?, m.number(2)?, now])
                    {
                        st.rtt = Some(rtt_ns / 1000);
                        for mode in DIRS {
                            if !st.dir(mode).source(pc) {
                                st.dir_mut(mode).acc.record_rtt(rtt_ns / 1000);
                            }
                        }
                    }
                }
                ROUTE => {
                    let generation = m.number(0)?;
                    let eligible = m.number(1)? != 0;
                    let reason = m.number(2)?;
                    handle_route(
                        &mut st,
                        e,
                        generation,
                        eligible,
                        reason,
                        &mut outbox,
                        true,
                    );
                }
                FORGET => {
                    for mode in DIRS { st.stop_dir(e, mode, false); }
                    e.remove_selected_profile_record();
                    e.set_trust(None);
                    e.settings(Settings::initial());
                    e.edit(|s| {
                        s.profile_id.clear();
                        s.profile_alias.clear();
                        s.profile_revision = 0;
                    });
                    outbox.push(Msg::new(ACK, 0, &[]));
                    // Reply is sent below before returning by yielding once.
                    for msg in outbox.drain(..) { let _ = send(&mut tx, msg).await; }
                    return Ok(());
                }
                MODE => {
                    let mode = match m.number(0)? {
                        1 => Mode::Mic,
                        2 => Mode::Speakers,
                        _ => bail!("control.invalid"),
                    };
                    if mode != selected {
                        if pc {
                            if selected == Mode::Speakers && e.audio.producer_dir(Mode::Speakers) {
                                // A player still owns the virtual output; refuse the
                                // mode switch until the user stops it or confirms.
                                e.edit(|s| s.notice_code = "audio.held".into());
                                outbox.push(Msg::new(MODE, 0, &[selected as i64]));
                            } else {
                                for mdir in DIRS {
                                    st.stop_dir(e, mdir, false);
                                }
                                let old = selected;
                                selected = mode;
                                leases[old.index()] = None;
                                leases[mode.index()] = None;
                                match e.platform.route(mode, e.audio.clone()) {
                                    Ok(owner) => leases[mode.index()] = Some(owner),
                                    Err(err) => {
                                        e.edit(|s| s.notice_code = err.code().into());
                                    }
                                }
                                e.edit(|s| {
                                    s.mode = mode;
                                    let d = s.direction_mut(mode);
                                    d.phase = Phase::Ready;
                                    d.notice_code.clear();
                                    d.notice_arg.clear();
                                    let other = s.direction_mut(mode.other());
                                    if !other.phase.active() {
                                        other.phase = if mode.other() == Mode::Mic {
                                            Phase::Muted
                                        } else {
                                            Phase::Paused
                                        };
                                    }
                                });
                                outbox.push(Msg::new(MODE, 0, &[mode as i64]));
                            }
                        } else {
                            for mdir in DIRS {
                                st.stop_dir(e, mdir, false);
                            }
                            selected = mode;
                            e.edit(|s| {
                                s.mode = mode;
                                let d = s.direction_mut(mode);
                                d.phase = Phase::Ready;
                                d.notice_code.clear();
                                d.notice_arg.clear();
                                let other = s.direction_mut(mode.other());
                                if !other.phase.active() {
                                    other.phase = if mode.other() == Mode::Mic {
                                        Phase::Muted
                                    } else {
                                        Phase::Paused
                                    };
                                }
                            });
                        }
                    }
                }
                SET if pc => {
                    if m.revision == 0 || m.revision >= st.settings_revision {
                        st.set(e, m.number(0)?, m.number(1)?)?;
                        outbox.push(st.state(selected));
                    }
                }
                STATE if !pc => {
                    st.apply_state(e, &m)?;
                }
                REQUEST => {
                    let mode = match m.number(0)? {
                        1 => Mode::Mic,
                        2 => Mode::Speakers,
                        _ => bail!("control.invalid"),
                    };
                    let purpose = m.number(1)?;
                    if !st.dir(mode).started && st.dir(mode).pending.is_none() && st.dir(mode).stopping.is_none() {
                        let snap_other = e.snapshot();
                        let other = snap_other.direction(mode.other());
                        if other.phase.active() {
                            // Legacy REQUEST must not create a second flow; P1 uses INTENT.
                            let mut c = Msg::cancel(0, mode_code(mode), 9);
                            c.reply = m.id;
                            outbox.push(c);
                        } else {
                            let now = Instant::now();
                            let authorized = {
                                let d = st.dir_mut(mode);
                                let ok = pc && (mode == Mode::Mic
                                    || d.authorized == Some((purpose, e.cancel.load(Acquire)))
                                        && d.requested_at.is_some_and(|t| t.elapsed() < Duration::from_secs(30)));
                                if ok { d.authorized = None; d.requested_at = None; }
                                ok
                            };
                            if authorized {
                                let id = e.next_stream.fetch_add(1, Ordering::Relaxed);
                                let route_gen = e.snapshot().route_generation;
                                let reply = st.prep(e, mode, purpose, id, 0, route_gen)?;
                                outbox.push(reply);
                            } else {
                                st.dir_mut(mode).requested_at = Some(now);
                                e.revoke_direction_consent(mode);
                                e.edit_dir(mode, |s| {
                                    let d = s.direction_mut(mode);
                                    d.outgoing = false;
                                    d.requested = true;
                                    d.test_requested = purpose != 1;
                                    d.notice_code = if pc {
                                        if mode == Mode::Speakers { "speakers.phone_requests".into() } else { "audio.phone_requests".into() }
                                    } else if purpose == 2 {
                                        "test.confirm_phone".into()
                                    } else {
                                        "audio.confirm_launch".into()
                                    };
                                    d.notice_arg.clear();
                                });
                            }
                        }
                    }
                }
                INTENT => {
                    let data = intent_data(&m)?;
                    let dir_code = mode_code(data.mode);
                    if !link_ext {
                        let mut c = Msg::cancel(data.request as i64, dir_code, 9);
                        c.reply = m.id;
                        outbox.push(c);
                        continue;
                    }
                    if m.reply != 0 {
                        // Response to our pending outgoing intent.
                        let matches = st.outgoing_intent.as_ref().is_some_and(|out| {
                            out.data.request == data.request
                                && out.data.mode == data.mode
                                && out.data.purpose == data.purpose
                                && out.data.operation == data.operation
                                && out.data.route_gen == data.route_gen
                                && out.since.elapsed() < Duration::from_secs(30)
                        });
                        if matches {
                            let _out = st.outgoing_intent.take().unwrap();
                            if pc {
                                // PC issues the stream ID and extended PREPARE.
                                let snap = e.snapshot();
                                let route_ok = snap.route_eligible && snap.route_generation == data.route_gen;
                                if !route_ok {
                                    outbox.push(Msg::cancel(data.request as i64, dir_code, 4));
                                    e.edit_dir(data.mode, |s| {
                                        let d = s.direction_mut(data.mode);
                                        d.notice_code = "duplex.not_eligible".into();
                                        d.outgoing = false;
                                        s.pending_add = None;
                                    });
                                } else {
                                    // Open the target route before committing the add;
                                    // a refusal leaves the first flow untouched.
                                    let route_opened = if leases[data.mode.index()].is_some() {
                                        Ok(())
                                    } else {
                                        match e.platform.route(data.mode, e.audio.clone()) {
                                            Ok(owner) => { leases[data.mode.index()] = Some(owner); Ok(()) }
                                            Err(err) => Err(err),
                                        }
                                    };
                                    match route_opened {
                                        Ok(()) => {
                                            let id = e.next_stream.fetch_add(1, Ordering::Relaxed);
                                            let msg = st.prep(e, data.mode, data.purpose, id, data.request, data.route_gen)?;
                                            e.edit(|s| {
                                                s.pending_add = None;
                                                let d = s.direction_mut(data.mode);
                                                d.request_id = data.request;
                                                d.outgoing = false;
                                                d.requested = false;
                                                d.notice_code.clear();
                                            });
                                            outbox.push(msg);
                                        }
                                        Err(err) => {
                                            outbox.push(Msg::cancel(data.request as i64, dir_code, 4));
                                            e.edit(|s| {
                                                s.pending_add = None;
                                                let d = s.direction_mut(data.mode);
                                                d.notice_code = err.code().into();
                                                d.outgoing = false;
                                                d.notice_arg.clear();
                                            });
                                        }
                                    }
                                }
                            } else {
                                // Phone waits for PREPARE from PC; nothing else now.
                                e.edit_dir(data.mode, |s| {
                                    let d = s.direction_mut(data.mode);
                                    d.outgoing = true;
                                    d.requested = false;
                                    d.notice_code = "duplex.wait_pc".into();
                                });
                            }
                        } else {
                            // Stale or conflicting response: ignore safely, do not
                            // affect any live stream.
                            continue;
                        }
                    } else {
                        // Incoming INTENT request from peer.
                        let snap = e.snapshot();
                        let other = snap.direction(data.mode.other());
                        let target = snap.direction(data.mode);
                        let valid = st.duplex_capable
                            && snap.route_eligible
                            && snap.route_generation == data.route_gen
                            && matches!(other.phase, Phase::Live | Phase::Waiting)
                            && other.purpose == 1
                            && other.phase != Phase::Review
                            && st.dir(data.mode.other()).stopping.is_none()
                            && st.dir(data.mode.other()).pending_stop.is_none()
                            && !target.phase.active()
                            && target.stream == 0
                            && target.phase != Phase::Review
                            && st.outgoing_intent.is_none()
                            && st.incoming_intent.is_none();
                        if !valid {
                            outbox.push(Msg::cancel(data.request as i64, dir_code, 4));
                        } else if pc {
                            if data.mode != Mode::Mic {
                                // Speakers are always started by the PC user.
                                outbox.push(Msg::cancel(data.request as i64, dir_code, 9));
                            } else {
                                // Phone initiated add Mic; PC confirms receiver readiness,
                                // opens its route and sends PREPARE.
                                let mut reply = intent_msg(&data, m.id);
                                reply.id = 0;
                                outbox.push(reply);
                                let route_ok = if leases[Mode::Mic.index()].is_some() {
                                    Ok(())
                                } else {
                                    match e.platform.route(Mode::Mic, e.audio.clone()) {
                                        Ok(owner) => { leases[Mode::Mic.index()] = Some(owner); Ok(()) }
                                        Err(err) => Err(err),
                                    }
                                };
                                match route_ok {
                                    Ok(()) => {
                                        let id = e.next_stream.fetch_add(1, Ordering::Relaxed);
                                        let msg = st.prep(e, Mode::Mic, data.purpose, id, data.request, data.route_gen)?;
                                        e.edit(|s| {
                                            s.pending_add = None;
                                            let d = s.direction_mut(Mode::Mic);
                                            d.request_id = data.request;
                                        });
                                        outbox.push(msg);
                                    }
                                    Err(err) => {
                                        outbox.push(Msg::cancel(data.request as i64, dir_code, 4));
                                        e.edit_dir(Mode::Mic, |s| {
                                            let d = s.direction_mut(Mode::Mic);
                                            d.notice_code = err.code().into();
                                            d.outgoing = false;
                                        });
                                    }
                                }
                            }
                        } else {
                            // Phone receives explicit PC add request. Source/user
                            // confirmation is still required in the visible app.
                            st.incoming_intent = Some(IncomingIntent {
                                data: data.clone(),
                                msg_id: m.id,
                                since: Instant::now(),
                            });
                            e.edit(|s| {
                                s.pending_intent = Some(data.mode);
                                let d = s.direction_mut(data.mode);
                                d.request_id = data.request;
                                d.purpose = data.purpose;
                                d.requested = true;
                                d.outgoing = false;
                                d.test_requested = data.purpose != 1;
                                d.notice_code = if data.mode == Mode::Mic {
                                    "audio.waiting_phone".into()
                                } else {
                                    "speakers.confirm_phone".into()
                                };
                                d.notice_arg.clear();
                            });
                        }
                    }
                }
                CANCEL => {
                    let request = m.number(0)?;
                    let mode = ModeCode::from_code(m.number(1)?).map(|c| match c {
                        ModeCode::Mic => Mode::Mic,
                        ModeCode::Speakers => Mode::Speakers,
                    });
                    let reason = m.number(2).unwrap_or(1);
                    let mut matched = false;
                    if st.outgoing_intent.as_ref().is_some_and(|o| o.data.request == request as u64) {
                        st.outgoing_intent = None;
                        matched = true;
                    }
                    if st.incoming_intent.as_ref().is_some_and(|i| i.data.request == request as u64) {
                        st.incoming_intent = None;
                        matched = true;
                    }
                    if let Some(mode) = mode {
                        if e.snapshot().direction(mode).request_id == request as u64 && st.dir(mode).consent.is_some() {
                            let d = st.dir_mut(mode);
                            d.consent = None;
                            d.accepted_request = None;
                            matched = true;
                        }
                        if st.dir(mode).epoch.current().is_some() || st.dir(mode).started {
                            let m = st.request_stop(e, mode, reason);
                            outbox.push(m);
                        } else {
                            let d = st.dir_mut(mode);
                            d.consent = None;
                            d.authorized = None;
                            d.pending = None;
                            e.edit_dir(mode, |s| {
                                {
                                    let d = s.direction_mut(mode);
                                    d.requested = false;
                                    d.outgoing = false;
                                    d.test_requested = false;
                                    if matched || d.notice_code.starts_with("duplex.") {
                                        d.notice_code = "duplex.cancelled".into();
                                    }
                                    if d.phase.active() && d.phase != Phase::Preparing && d.phase != Phase::Waiting {
                                        d.phase = if mode == Mode::Mic { Phase::Muted } else { Phase::Paused };
                                    }
                                }
                                if s.pending_add == Some(mode) { s.pending_add = None; }
                                if s.pending_intent == Some(mode) { s.pending_intent = None; }
                            });
                        }
                    }
                }
                PREPARE if !pc => {
                    let mode = match m.number(0)? {
                        1 => Mode::Mic,
                        2 => Mode::Speakers,
                        _ => bail!("control.invalid"),
                    };
                    let purpose = m.number(1)?;
                    let channels = m.number(3)?;
                    let rate = m.number(2)?;
                    let samples = m.number(4)?;
                    if rate != 48000 || samples != 240 || channels != if mode == Mode::Mic { 1 } else { 2 } {
                        outbox.push(Msg::new(STOP, m.stream, &[7, 0, mode.code()]));
                        continue;
                    }
                    let extended = m.body.len() >= 8;
                    let (req_match, req_id, route_gen) = if extended {
                        let request = m.number(6)? as u64;
                        let route_gen = m.number(7)?;
                        let snap = e.snapshot();
                        let ok = snap.route_eligible
                            && snap.route_generation == route_gen
                            && st.dir(mode).accepted_request == Some((request, route_gen))
                            && st.dir(mode).consent.is_some_and(|(p, g, t)| {
                                p == purpose && g == e.cancel.load(Acquire) && t.elapsed() < Duration::from_secs(30)
                            });
                        (ok, request, route_gen)
                    } else {
                        let ok = st.dir_mut(mode).consent.take().is_some_and(|(purpose_ok, g, t)| {
                            purpose_ok == purpose && g == e.cancel.load(Acquire) && t.elapsed() < Duration::from_secs(30)
                        });
                        (ok, 0, e.snapshot().route_generation)
                    };
                    if !req_match {
                        outbox.push(Msg::new(STOP, m.stream, &[7, 0, mode.code()]));
                    } else {
                        // The consent was validated above; prep clears it.
                        let msg = st.prep(e, mode, purpose, m.stream, req_id, route_gen)?;
                        let _ = msg;
                        e.edit(|s| {
                            s.pending_add = None;
                            s.pending_intent = None;
                        });
                        outbox.push(Msg::new(PREPARED, m.stream, &[48000, mode as i64, 1]));
                    }
                }
                PREPARED if pc => {
                    let Some(mode) = dir_of_stream(&st, m.stream) else { continue };
                    if st.dir(mode).pending.is_some() && st.dir(mode).epoch.accepts(m.stream) {
                        st.start(e, mode)?;
                        outbox.push(Msg::new(START, m.stream, &[0, 0, 1]));
                    }
                }
                START if !pc => {
                    let Some(mode) = dir_of_stream(&st, m.stream) else { continue };
                    if st.dir(mode).pending.is_some() && st.dir(mode).epoch.accepts(m.stream) {
                        st.start(e, mode)?;
                        outbox.push(Msg::new(ACK, m.stream, &[]));
                    }
                }
                ACK if pc => {
                    if let Some(mode) = dir_of_stream(&st, m.stream) {
                        st.dir_mut(mode).ack_received = true;
                        e.edit_dir(mode, |s| {
                            s.direction_mut(mode).receiver_ready = true;
                        });
                    }
                }
                SOURCE if !pc => {
                    let Some(mode) = dir_of_stream(&st, m.stream) else { continue };
                    if mode == Mode::Speakers && st.dir(mode).epoch.accepts(m.stream) {
                        let profile = st.settings.profile;
                        let transport = st.transport;
                        let d = st.dir_mut(mode);
                        d.first = false;
                        d.source_present = false;
                        d.output = Playout::new(profile, transport);
                        d.acc.mark_source_interrupt();
                        e.audio.purge_dir(mode);
                        if m.number(0).ok() == Some(0) {
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.phase = Phase::Waiting;
                                d.clear_meter();
                            });
                        }
                    }
                }
                FIRST => {
                    let Some(mode) = dir_of_stream(&st, m.stream) else { continue };
                    if st.dir(mode).epoch.accepts(m.stream) {
                        st.dir_mut(mode).first_frame = true;
                        e.edit_dir(mode, |s| {
                            let d = s.direction_mut(mode);
                            d.first_frame = true;
                            if d.purpose == 1 {
                                d.phase = Phase::Live;
                            }
                        });
                    }
                }
                STOP => {
                    let reason = m.number(0)?;
                    let mode = dir_of_stop(&st, &m);
                    if reason == 3 {
                        for mdir in DIRS { st.queue_final_summary(e, mdir); }
                        for mdir in DIRS { st.stop_dir(e, mdir, false); }
                        st.flush_pending_summaries(&mut outbox);
                        outbox.push(Msg::new(STOPPED, m.stream, &[3, st.dir(mode).seq as i64, 1, mode.code()]));
                        for msg in outbox.drain(..) { let _ = send(&mut tx, msg).await; }
                        return Ok(());
                    }
                    let target = if m.stream == 0 {
                        // STOP stream=0 targets only this direction in P1; legacy
                        // clients used stream=0 for the selected single mode.
                        Some(mode)
                    } else if st.dir(mode).id == m.stream && dir_of_stream(&st, m.stream).is_some() {
                        Some(mode)
                    } else {
                        None
                    };
                    if let Some(mode) = target {
                        let review = pc && st.dir(mode).purpose == 2 && reason == 6;
                        if !review {
                            st.queue_final_summary(e, mode);
                            st.flush_pending_summaries(&mut outbox);
                        }
                        let android_resource = !pc && e.audio.gate_dir(mode) != 0;
                        let stream = if m.stream == 0 { st.dir(mode).id } else { m.stream };
                        if android_resource {
                            st.halt(e, mode);
                            st.dir_mut(mode).pending_stop = Some((stream, reason, review, Instant::now()));
                            e.revoke_consent();
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.phase = Phase::Stopping;
                                d.stream = 0;
                                d.notice_code = "audio.stopping.release".into();
                                d.notice_arg.clear();
                            });
                        } else if !pc && (st.dir(mode).started || st.dir(mode).pending_stop.is_some()) && e.audio.gate_dir(mode) == 0 {
                            // No resource was opened yet on phone: confirm immediately.
                            st.stop_dir(e, mode, review);
                            outbox.push(Msg::new(STOPPED, stream, &[reason, st.dir(mode).seq as i64, 1, mode.code()]));
                        } else {
                            st.stop_dir(e, mode, review);
                            outbox.push(Msg::new(STOPPED, m.stream, &[reason, st.dir(mode).seq as i64, 1, mode.code()]));
                        }
                    } else if m.stream != 0 {
                        // Late STOP for an old stream: isolate; never touch the new stream.
                        outbox.push(Msg::new(STOPPED, m.stream, &[reason, 0, 1, mode.code()]));
                    }
                }
                STOPPED => {
                    let mode = if let Some(mode) = dir_of_stream(&st, m.stream) {
                        mode
                    } else if let Ok(code) = m.number(3)
                        && let Some(c) = ModeCode::from_code(code)
                    {
                        match c { ModeCode::Mic => Mode::Mic, ModeCode::Speakers => Mode::Speakers }
                    } else {
                        continue;
                    };
                    if st.dir(mode).stopping.is_some() && m.stream == st.dir(mode).id {
                        let closed = m.number(2).unwrap_or(0);
                        if closed == 0 {
                            bail!("resource.close_rejected");
                        }
                        let review = st.dir(mode).review.is_some();
                        st.stop_dir(e, mode, review);
                    }
                }
                STATS => {
                    let Some(mode) = dir_of_stream(&st, m.stream) else { continue };
                    if st.dir(mode).epoch.accepts(m.stream) && st.dir(mode).source(pc) {
                        let v = |i: usize| m.number(i).unwrap_or_default();
                        let val = |i: usize| m.number(i).ok().filter(|x| *x >= 0);
                        let clipped = v(13) != 0;
                        st.dir_mut(mode).clipped = clipped;
                        let summary = Summary {
                            current: val(1),
                            mean: val(2),
                            rtt: val(3),
                            expected: v(4) as u32,
                            missing: v(5) as u32,
                            fill: v(6) as u32,
                            target: v(7) as u32,
                            jitter: v(8) as u32,
                            underruns: v(9) as u32,
                            overruns: v(10) as u32,
                            elapsed: v(11) as u32,
                            peak: v(12) as i32,
                            warning: v(14) != 0,
                            ..Default::default()
                        };
                        st.publish_remote(e, mode, summary, clipped);
                    }
                }
                DIR_STATE => {
                    let mode = ModeCode::from_code(m.number(0).unwrap_or(0)).map(|c| match c {
                        ModeCode::Mic => Mode::Mic,
                        ModeCode::Speakers => Mode::Speakers,
                    });
                    if let Some(mode) = mode {
                        let phase = m.number(1).unwrap_or_default();
                        let request = m.number(3).unwrap_or_default();
                        e.edit_dir(mode, |s| {
                            let d = s.direction_mut(mode);
                            if request >= 0 && d.request_id == 0 {
                                d.request_id = request as u64;
                            }
                            d.close_confirmed = d.close_confirmed || phase == 9;
                        });
                    }
                }
                DIR_STATS => {
                    let mode = mode_from_code(m.number(0).unwrap_or(0));
                    let Some(mode) = mode else { continue };
                    if st.dir(mode).epoch.accepts(m.stream) && st.dir(mode).source(pc) {
                        let opt = |i: usize| match m.body.get(i) {
                            Some(bm_wire::Field::Number(v)) if *v >= 0 => Some(*v),
                            _ => None,
                        };
                        let u = |i: usize| opt(i).unwrap_or(0).min(u32::MAX as i64) as u32;
                        let clipped = matches!(m.body.get(15), Some(bm_wire::Field::Flag(true)));
                        let warn = matches!(m.body.get(16), Some(bm_wire::Field::Flag(true)));
                        let peak = opt(13).unwrap_or(0) as i32;
                        // Wire fields: current/mean/rtt/max are microseconds;
                        // fill/target are microseconds on wire but Summary keeps
                        // milliseconds; jitter is microseconds.
                        let boundary = opt(1).and_then(|v| u8::try_from(v).ok()).unwrap_or(0);
                        let summary = Summary {
                            current: opt(2),
                            mean: opt(3),
                            rtt: opt(4),
                            expected: u(5),
                            missing: u(6),
                            fill: (opt(7).unwrap_or(0) / 1000).min(u32::MAX as i64) as u32,
                            target: (opt(8).unwrap_or(0) / 1000).min(u32::MAX as i64) as u32,
                            jitter: u(9),
                            underruns: u(10),
                            overruns: u(11),
                            elapsed: u(12),
                            peak,
                            maximum: opt(17),
                            warning: warn,
                        };
                        st.dir_mut(mode).clipped = clipped;
                        st.publish_remote(e, mode, summary, clipped);
                        e.edit_dir(mode, |s| {
                            s.direction_mut(mode).boundary = boundary;
                        });
                    }
                }
                SESSION_STATS => {
                    if !st.summaries {
                        continue;
                    }
                    let Ok(wire) = WireSessionStats::decode_message(&m) else {
                        // Invalid statistics never overwrite state with zeros.
                        continue;
                    };
                    let mode = match wire.direction {
                        ModeCode::Mic => Mode::Mic,
                        ModeCode::Speakers => Mode::Speakers,
                    };
                    // Only the source receives the receiver's cumulative totals.
                    if !st.dir(mode).source(pc) {
                        continue;
                    }
                    if m.stream == 0
                        || m.stream != st.dir(mode).id
                        || m.revision == 0
                        || m.revision <= st.dir(mode).peer_summary_rev
                        || st.dir(mode).peer_summary_final
                    {
                        continue;
                    }
                    let summary = wire_to_summary(&wire);
                    if summary.validate().is_err() {
                        continue;
                    }
                    let boundary = summary_boundary_code(&summary);
                    {
                        let d = st.dir_mut(mode);
                        d.peer_summary_rev = m.revision;
                        d.peer_summary_final = summary.final_stream;
                        d.peer_summary_stream = m.stream;
                    }
                    e.edit_dir(mode, |s| {
                        let d = s.direction_mut(mode);
                        d.summary = Some(summary.clone());
                        d.summary_final = summary.final_stream;
                        d.summary_from_peer = true;
                        d.boundary = boundary;
                    });
                }
                _ => {}
            }
            if let Some(mut r) = None::<Msg> { r.reply = m.id; }
        }
        f = received.recv() => {
            if let Some(frame) = f {
                let mode = if frame.stereo { Mode::Speakers } else { Mode::Mic };
                let d = &mut st.dirs[mode.index()];
                if d.started
                    && !d.source(pc)
                    && d.epoch.accepts(frame.stream)
                    && frame.stereo == (mode == Mode::Speakers)
                {
                    d.output.push(frame, e.ns());
                }
            }
        }
        _ = pcm.tick() => {
            let now = e.ns();
            for mode in DIRS {
                if st.dir(mode).started {
                    if let Some(first) = st.tick_media(e, mode, &audio, now) {
                        outbox.push(first);
                    }
                    let snap = e.snapshot();
                    let d = snap.direction(mode);
                    let ended = (pc && mode == Mode::Mic && d.purpose == 2 && d.test_ms >= 5000)
                        || (pc && mode == Mode::Speakers && d.purpose == 3 && st.dir(mode).seq >= 170);
                    if ended {
                        let stop = st.request_stop(e, mode, 6);
                        outbox.push(stop);
                    }
                }
            }
        }
        _ = clock.tick() => {
            ticks += 1;
            if heart.elapsed() >= Duration::from_millis(TIMEOUT_LINK_MS)
                || DIRS.iter().any(|m| st.dir(*m).stopping.is_some_and(|t| t.elapsed() >= Duration::from_millis(TIMEOUT_STOP_CONFIRM_MS)))
            {
                bail!("control.timeout");
            }
            if ticks <= 5 || ticks.is_multiple_of(5) {
                last_ping = e.ns();
                outbox.push(Msg::new(PING, 0, &[last_ping]));
            }
            for mode in DIRS {
                if st.dir(mode).review.is_some_and(|t| t.elapsed() > Duration::from_secs(30)) {
                    st.stop_dir(e, mode, false);
                }
                let expired_pending = st.dir(mode).pending_stop;
                if expired_pending.is_some_and(|(_, _, _, t)| t.elapsed() >= Duration::from_millis(TIMEOUT_STOP_CONFIRM_MS)) {
                    let (stream, reason, review, _) = st.dir_mut(mode).pending_stop.take().unwrap();
                    let seq = st.dir(mode).seq as i64;
                    st.stop_dir(e, mode, review);
                    outbox.push(Msg::new(STOPPED, stream, &[reason, seq, 0, mode.code()]));
                    // Resource close timeout/timeout must close the link after silence.
                    for msg in outbox.drain(..) { let _ = send(&mut tx, msg).await; }
                    bail!("resource.close_rejected");
                }
                let now = Instant::now();
                if st.dir(mode).pending.is_some_and(|t| t.elapsed() > Duration::from_millis(TIMEOUT_PREPARE_MS))
                    || st.dir(mode).consent.is_some_and(|(_, _, t)| t.elapsed() > Duration::from_millis(TIMEOUT_PREPARE_MS))
                {
                    if st.dir(mode).epoch.current().is_some() || st.dir(mode).started {
                        let stop = st.request_stop(e, mode, 7);
                        outbox.push(stop);
                    } else {
                        st.dir_mut(mode).pending = None;
                        st.dir_mut(mode).consent = None;
                        st.dir_mut(mode).accepted_request = None;
                        e.edit_dir(mode, |s| {
                            let d = s.direction_mut(mode);
                            d.notice_code = "audio.prepare_timeout".into();
                            d.outgoing = false;
                            d.requested = false;
                            s.pending_add = None;
                            s.pending_intent = None;
                        });
                    }
                }
                if st.dir(mode).requested_at.is_some_and(|t| t.elapsed() > Duration::from_millis(TIMEOUT_REQUEST_MS)) {
                    st.dir_mut(mode).requested_at = None;
                    st.dir_mut(mode).authorized = None;
                    e.edit_dir(mode, |s| {
                        let d = s.direction_mut(mode);
                        d.outgoing = false;
                        d.requested = false;
                        d.test_requested = false;
                        d.notice_code = "audio.request_timeout".into();
                    });
                }
                if st.dir(mode).started && pc && mode == Mode::Speakers && st.dir(mode).purpose == 1 {
                    let connected = e.platform.has_producer(Mode::Speakers, &e.audio);
                    if st.dir(mode).source_present != connected {
                        st.dir_mut(mode).source_present = connected;
                        if !connected {
                            e.edit_dir(mode, |s| {
                                let d = s.direction_mut(mode);
                                d.phase = Phase::Waiting;
                                d.clear_meter();
                            });
                            outbox.push(Msg::new(SOURCE, st.dir(mode).id, &[0, st.dir(mode).seq as i64]));
                        }
                    }
                }
                if st.dir(mode).started {
                    let (level_l, level_r) = e.audio.take_peaks_dir(mode);
                    let source = st.dir(mode).source(pc);
                    e.edit_dir(mode, |s| {
                        let d = s.direction_mut(mode);
                        if source {
                            d.peak_l = level_l;
                            d.peak_r = level_r;
                            d.peak = level_l.max(level_r);
                        } else {
                            d.peak_l *= 0.68;
                            d.peak_r *= 0.68;
                            d.peak *= 0.68;
                        }
                    });
                }
                let _ = now;
            }
            if let Some(inc) = &st.incoming_intent
                && inc.since.elapsed() > Duration::from_secs(30)
            {
                let inc = st.incoming_intent.take().unwrap();
                let mode = inc.data.mode;
                outbox.push(Msg::cancel(inc.data.request as i64, mode_code(mode), 5));
                e.edit(|s| {
                    s.pending_intent = None;
                    let d = s.direction_mut(mode);
                    d.requested = false;
                    d.outgoing = false;
                    d.notice_code = "duplex.request_timeout".into();
                });
            }
            if let Some(out) = &st.outgoing_intent
                && out.since.elapsed() > Duration::from_secs(30)
            {
                let out = st.outgoing_intent.take().unwrap();
                let mode = out.data.mode;
                outbox.push(Msg::cancel(out.data.request as i64, mode_code(mode), 5));
                st.dir_mut(mode).consent = None;
                st.dir_mut(mode).accepted_request = None;
                e.edit(|s| {
                    if s.pending_add == Some(mode) { s.pending_add = None; }
                    if s.pending_intent == Some(mode) { s.pending_intent = None; }
                    let d = s.direction_mut(mode);
                    d.outgoing = false;
                    d.requested = false;
                    d.notice_code = "duplex.request_timeout".into();
                });
            }
            if let Some(out) = st.outgoing_intent.as_ref()
                && out.data.mode != Mode::Mic && false
            {
                outbox.push(Msg::new(ACK, 0, &[]));
            }
        }
        _ = report.tick() => {
            let now = e.ns();
            report_ticks = report_ticks.wrapping_add(1);
            for mode in DIRS {
                let d = &mut st.dirs[mode.index()];
                if d.started && !d.source(pc) {
                    let mut r = d.output.summary(now);
                    r.rtt = st.rtt;
                    let fill = e.audio.fill_dir(mode) as u32 / 48;
                    r.fill += fill;
                    r.overruns += e.audio.over_dir(mode);
                    let peak = (e.snapshot().direction(mode).peak * 32768.) as i32;
                    r.peak = peak;
                    let clipped = d.clipped;
                    let id = d.id;
                    let dir = d.mode;
                    st.publish(e, dir, r, clipped);
                    st.dir_mut(dir).clipped = false;
                    if link_ext {
                        let boundary =
                            summary_boundary_code(&st.dir(dir).acc.snapshot(false)) as i64;
                        let msg = Msg::dir_stats(
                            id,
                            mode_code(dir),
                            boundary,
                            r.current,
                            r.mean,
                            r.rtt,
                            r.expected,
                            r.missing,
                            r.fill * 1000,
                            r.target * 1000,
                            r.jitter * 1000,
                            r.underruns,
                            r.overruns,
                            r.elapsed,
                            Some(peak - 32768 * 4), // approximate hundredths of dBFS below
                            if dir == Mode::Speakers { Some(peak - 32768 * 4) } else { None },
                            clipped,
                            r.warning,
                            r.maximum,
                        );
                        outbox.push(msg);
                    } else {
                        outbox.push(Msg::new(
                            STATS,
                            id,
                            &[
                                1,
                                r.current.unwrap_or(-1),
                                r.mean.unwrap_or(-1),
                                r.rtt.unwrap_or(-1),
                                r.expected as i64,
                                r.missing as i64,
                                r.fill as i64,
                                r.target as i64,
                                r.jitter as i64,
                                r.underruns as i64,
                                r.overruns as i64,
                                r.elapsed as i64,
                                peak as i64,
                                clipped as i64,
                                r.warning as i64,
                            ],
                        ));
                    }
                }
            }
            if report_ticks.is_multiple_of(4) {
                for mode in DIRS {
                    if let Some(msg) = st.publish_local_summary(e, mode, false, true) {
                        outbox.push(msg);
                    }
                }
            }
        }
        }
        st.flush_pending_summaries(&mut outbox);
        if pc && link_ext && ticks.is_multiple_of(10) && ticks != 0 {
            let snap = e.snapshot();
            for mode in DIRS {
                let d = snap.direction(mode);
                outbox.push(Msg::dir_state(
                    mode_code(mode),
                    d.phase.code(),
                    d.purpose,
                    d.request_id as i64,
                    snap.route_generation,
                    0,
                ));
            }
        }
        for msg in outbox {
            send(&mut tx, msg).await?;
        }
    }
}

impl DirCtx {
    fn phase_busy(&self, s: &Snapshot) -> bool {
        s.direction(self.mode).phase.busy()
    }
}
impl Stream {
    fn review_clear(&mut self, e: &Engine) {
        for d in &mut self.dirs {
            if d.review.take().is_some() {
                e.probe.lock().unwrap().clear();
            }
        }
    }
}

fn mode_code(mode: Mode) -> ModeCode {
    match mode {
        Mode::Mic => ModeCode::Mic,
        Mode::Speakers => ModeCode::Speakers,
    }
}

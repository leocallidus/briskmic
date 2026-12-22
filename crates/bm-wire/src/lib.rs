//! BM1. Header fields are big-endian. Only interleaved audio is little-endian.
use anyhow::{Result, bail, ensure};
use minicbor::{Decoder, Encoder, data::Type};

pub const N: usize = 240;
pub const MAX_PACKET: usize = 1000;
pub const MAX_CONTROL: usize = 16384;
pub const HEADER: usize = 40;

#[derive(Clone, Debug)]
pub struct Frame {
    pub stream: u64,
    pub seq: u64,
    pub capture_ns: u64,
    pub stereo: bool,
    pub system_ts: bool,
    pub discontinuity: bool,
    pub samples: [i16; 2 * N],
}
impl Frame {
    pub fn empty(stream: u64, seq: u64, stereo: bool, capture_ns: u64) -> Self {
        Self {
            stream,
            seq,
            stereo,
            system_ts: false,
            discontinuity: false,
            capture_ns,
            samples: [0; 2 * N],
        }
    }
    pub fn len_samples(&self) -> usize {
        if self.stereo { N * 2 } else { N }
    }
    pub fn encode<'a>(&self, out: &'a mut [u8; MAX_PACKET]) -> Result<&'a [u8]> {
        let bytes = self.len_samples() * 2;
        ensure!(self.stream != 0);
        let flags =
            self.stereo as u8 | ((self.system_ts as u8) << 1) | ((self.discontinuity as u8) << 2);
        out[..4].copy_from_slice(&[0x42, 0x4d, 1, flags]);
        out[4..12].copy_from_slice(&self.stream.to_be_bytes());
        out[12..20].copy_from_slice(&self.seq.to_be_bytes());
        out[20..28].copy_from_slice(
            &self
                .seq
                .checked_mul(N as u64)
                .ok_or_else(|| anyhow::anyhow!("sample index overflow"))?
                .to_be_bytes(),
        );
        out[28..36].copy_from_slice(&self.capture_ns.to_be_bytes());
        out[36..38].copy_from_slice(&(N as u16).to_be_bytes());
        out[38..40].copy_from_slice(&(bytes as u16).to_be_bytes());
        for (d, x) in out[HEADER..][..bytes]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(&self.samples)
        {
            d.copy_from_slice(&x.to_le_bytes());
        }
        Ok(&out[..HEADER + bytes])
    }
    pub fn decode(data: &[u8]) -> Result<Self> {
        ensure!(
            matches!(data.len(), 520 | 1000)
                && data[..3] == [0x42, 0x4d, 1]
                && data[3] & !0b111 == 0,
            "invalid BM1 media header"
        );
        let word = |i: usize| u64::from_be_bytes(data[i..i + 8].try_into().unwrap());
        let mut frame = Self::empty(word(4), word(12), data[3] & 1 == 1, word(28));
        frame.system_ts = data[3] & 2 != 0;
        frame.discontinuity = data[3] & 4 != 0;
        let size = frame.len_samples() * 2;
        ensure!(
            frame.stream != 0
                && frame.seq.checked_mul(240) == Some(word(20))
                && data.len() == HEADER + size
                && data[36..38] == 240u16.to_be_bytes()
                && data[38..40] == (size as u16).to_be_bytes(),
            "inconsistent block"
        );
        for (x, b) in frame
            .samples
            .iter_mut()
            .zip(data[HEADER..].as_chunks::<2>().0)
        {
            *x = i16::from_le_bytes(*b)
        }
        Ok(frame)
    }
}
pub mod kind {
    pub const HELLO: u8 = 1;
    pub const PAIR: u8 = 2;
    pub const DECISION: u8 = 3;
    pub const READY: u8 = 4;
    pub const BIND: u8 = 5;
    pub const REQUEST: u8 = 10;
    pub const PREPARE: u8 = 11;
    pub const PREPARED: u8 = 12;
    pub const START: u8 = 13;
    pub const FIRST: u8 = 14;
    pub const STOP: u8 = 15;
    pub const STOPPED: u8 = 16;
    pub const MODE: u8 = 17;
    pub const SET: u8 = 18;
    pub const STATE: u8 = 19;
    pub const PING: u8 = 20;
    pub const PONG: u8 = 21;
    pub const STATS: u8 = 22;
    pub const SOURCE: u8 = 23;
    pub const FORGET: u8 = 24;
    pub const ACK: u8 = 25;
    pub const ERROR: u8 = 26;
    pub const CLOCK: u8 = 27;
    // P1 extension, only valid after mutual HELLO extension bit and CAPS/ACK.
    pub const CAPS: u8 = 28;
    pub const ROUTE: u8 = 29;
    pub const INTENT: u8 = 30;
    pub const CANCEL: u8 = 31;
    pub const DIR_STATE: u8 = 32;
    pub const DIR_STATS: u8 = 33;
    // P2 cumulative summary (keys 0..28), only after mutual HELLO bit 1 and CAPS/ACK.
    pub const SESSION_STATS: u8 = 34;
}
pub const EXT_P1: i64 = 1;
/// Bit 1 of HELLO.body[7] and CAPS.features: cumulative summaries enabled.
pub const EXT_SUMMARIES: i64 = 2;
pub const EXT_P2_MASK: i64 = EXT_P1 | EXT_SUMMARIES;
pub const EXT_VERSION: i64 = 1;
pub const MAX_LIVE_STREAMS: i64 = 2;
pub const MAX_SESSION_STATS_KEYS: usize = 29;
pub fn is_extension_kind(kind: u8) -> bool {
    (kind::CAPS..=kind::SESSION_STATS).contains(&kind)
}
impl Message {
    /// P1 HELLO appends the extension mask as the eighth body field (`body[7]`).
    /// Old P0 decoders ignore fields beyond the seven they read, so this stays
    /// wire-compatible while an absent field means mask 0.
    pub fn extension_mask(&self) -> i64 {
        self.body
            .get(7)
            .and_then(|f| match f {
                Field::Number(n) => Some(*n),
                _ => None,
            })
            .unwrap_or(0)
    }
    pub fn p1_supported(&self) -> bool {
        self.extension_mask() & EXT_P1 != 0
    }
    pub fn summaries_supported(&self) -> bool {
        self.extension_mask() & EXT_SUMMARIES != 0
    }
    pub fn caps(version: i64, features: i64, max_live: i64) -> Self {
        Self::new(kind::CAPS, 0, &[version, features, max_live])
    }
    pub fn route(generation: i64, eligible: bool, reason: i64) -> Self {
        Self::new(kind::ROUTE, 0, &[generation, i64::from(eligible), reason])
    }
    #[allow(clippy::too_many_arguments)]
    pub fn intent(
        request: i64,
        direction: ModeCode,
        purpose: i64,
        operation: i64,
        route_generation: i64,
    ) -> Self {
        Self::new(
            kind::INTENT,
            0,
            &[
                request,
                direction.code(),
                purpose,
                operation,
                route_generation,
            ],
        )
    }
    pub fn cancel(request: i64, direction: ModeCode, reason: i64) -> Self {
        Self::new(kind::CANCEL, 0, &[request, direction.code(), reason])
    }
    pub fn dir_state(
        direction: ModeCode,
        phase: i64,
        purpose: i64,
        request: i64,
        route_generation: i64,
        reason: i64,
    ) -> Self {
        Self::new(
            kind::DIR_STATE,
            0,
            &[
                direction.code(),
                phase,
                purpose,
                request,
                route_generation,
                reason,
            ],
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn dir_stats(
        stream: u64,
        direction: ModeCode,
        boundary: i64,
        current_us: Option<i64>,
        mean_us: Option<i64>,
        rtt_us: Option<i64>,
        expected: u32,
        missing: u32,
        fill_us: u32,
        target_us: u32,
        jitter_us: u32,
        underruns: u32,
        overruns: u32,
        window_ms: u32,
        peak_l: Option<i32>,
        peak_r: Option<i32>,
        clipped: bool,
        warn: bool,
        max_us: Option<i64>,
    ) -> Self {
        let opt = |v: Option<i64>| match v {
            Some(n) => Field::Number(n),
            None => Field::Empty,
        };
        let mut m = Self::new(kind::DIR_STATS, stream, &[direction.code(), boundary]);
        m.body.extend([
            opt(current_us),
            opt(mean_us),
            opt(rtt_us),
            Field::Number(expected as i64),
            Field::Number(missing as i64),
            Field::Number(fill_us as i64),
            Field::Number(target_us as i64),
            Field::Number(jitter_us as i64),
            Field::Number(underruns as i64),
            Field::Number(overruns as i64),
            Field::Number(window_ms as i64),
            opt(peak_l.map(i64::from)),
            opt(peak_r.map(i64::from)),
            Field::Flag(clipped),
            Field::Flag(warn),
            opt(max_us),
        ]);
        m
    }
}
/// Validated body of `SESSION_STATS` version 1 (29 keys 0..28). All values are
/// non-negative i64 except `final_stream` (bool) and absent optional values
/// (null). Invalid input never becomes zero: decoding fails explicitly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireSessionStats {
    pub schema: i64,
    pub direction: ModeCode,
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
impl WireSessionStats {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.schema == 1, "session stats schema");
        ensure!(self.method == 1, "session stats method");
        ensure!(
            self.active_us >= 0 && self.expected >= 0 && self.missing >= 0,
            "session stats negative"
        );
        ensure!(self.missing <= self.expected, "session stats missing");
        ensure!(
            self.expected == 0 || self.active_us > 0,
            "session stats active"
        );
        ensure!(
            self.jitter_n >= 0 && self.target_changes >= 0,
            "session stats jitter"
        );
        ensure!(
            self.preset_mask >= 0 && self.preset_mask & !0b111 == 0,
            "session stats presets"
        );
        ensure!(
            self.flags >= 0 && self.flags & !0b1111 == 0,
            "session stats flags"
        );
        ensure!(self.stream_count >= 1, "session stats stream count");
        for opt in [
            self.underruns,
            self.overruns,
            self.fill_us,
            self.target_us,
            self.jitter_p95_us,
        ] {
            ensure!(opt.is_none_or(|v| v >= 0), "session stats optional");
        }
        ensure!(
            self.jitter_n > 0 || self.jitter_p95_us.is_none(),
            "session stats jitter empty"
        );
        if self.jitter_n > 0 && self.jitter_p95_us.is_none() {
            ensure!(self.flags & 1 != 0, "session stats jitter partial flag");
        }
        for (n, sum, p50, p95, max) in [
            (
                self.app_n,
                self.app_sum_us,
                self.app_p50_us,
                self.app_p95_us,
                self.app_max_us,
            ),
            (
                self.system_n,
                self.system_sum_us,
                self.system_p50_us,
                self.system_p95_us,
                self.system_max_us,
            ),
        ] {
            ensure!(n >= 0 && sum >= 0, "session stats delay negative");
            if n == 0 {
                ensure!(
                    sum == 0 && p50.is_none() && p95.is_none() && max.is_none(),
                    "session stats delay empty"
                );
            } else {
                let (Some(a), Some(b), Some(c)) = (p50, p95, max) else {
                    bail!("session stats delay quantiles");
                };
                ensure!(a >= 0 && b >= a && c >= b, "session stats delay order");
            }
        }
        let measured = self
            .app_n
            .checked_add(self.system_n)
            .ok_or_else(|| anyhow::anyhow!("session stats overflow"))?;
        ensure!(
            measured <= self.expected - self.missing,
            "session stats coverage"
        );
        ensure!(
            self.rtt_n >= 0 && self.rtt_sum_us >= 0,
            "session stats rtt negative"
        );
        if self.rtt_n == 0 {
            ensure!(self.rtt_sum_us == 0, "session stats rtt empty");
        }
        Ok(())
    }
    pub fn encode_body(&self, stream: u64) -> Result<Message> {
        self.validate()?;
        let n = |v: i64| Field::Number(v);
        let o = |v: Option<i64>| match v {
            Some(v) => Field::Number(v),
            None => Field::Empty,
        };
        let mut m = Message::new(kind::SESSION_STATS, stream, &[]);
        m.body = vec![
            n(self.schema),
            n(self.direction.code()),
            Field::Flag(self.final_stream),
            n(self.active_us),
            n(self.expected),
            n(self.missing),
            o(self.underruns),
            o(self.overruns),
            o(self.fill_us),
            o(self.target_us),
            n(self.jitter_n),
            o(self.jitter_p95_us),
            n(self.target_changes),
            n(self.preset_mask),
            n(self.flags),
            n(self.stream_count),
            n(self.app_n),
            n(self.app_sum_us),
            o(self.app_p50_us),
            o(self.app_p95_us),
            o(self.app_max_us),
            n(self.system_n),
            n(self.system_sum_us),
            o(self.system_p50_us),
            o(self.system_p95_us),
            o(self.system_max_us),
            n(self.rtt_n),
            n(self.rtt_sum_us),
            n(self.method),
        ];
        Ok(m)
    }
    pub fn decode_message(m: &Message) -> Result<Self> {
        ensure!(m.kind == kind::SESSION_STATS, "session stats kind");
        ensure!(m.reply == 0, "session stats reply");
        ensure!(
            m.body.len() == MAX_SESSION_STATS_KEYS,
            "session stats key count"
        );
        let num = |i: usize| -> Result<i64> {
            match &m.body[i] {
                Field::Number(v) => Ok(*v),
                _ => bail!("session stats type"),
            }
        };
        let opt = |i: usize| -> Result<Option<i64>> {
            match &m.body[i] {
                Field::Number(v) => Ok(Some(*v)),
                Field::Empty => Ok(None),
                _ => bail!("session stats optional type"),
            }
        };
        let flag = |i: usize| -> Result<bool> {
            match &m.body[i] {
                Field::Flag(v) => Ok(*v),
                _ => bail!("session stats bool type"),
            }
        };
        let direction = ModeCode::from_code(num(1)?)
            .ok_or_else(|| anyhow::anyhow!("session stats direction"))?;
        let s = Self {
            schema: num(0)?,
            direction,
            final_stream: flag(2)?,
            active_us: num(3)?,
            expected: num(4)?,
            missing: num(5)?,
            underruns: opt(6)?,
            overruns: opt(7)?,
            fill_us: opt(8)?,
            target_us: opt(9)?,
            jitter_n: num(10)?,
            jitter_p95_us: opt(11)?,
            target_changes: num(12)?,
            preset_mask: num(13)?,
            flags: num(14)?,
            stream_count: num(15)?,
            app_n: num(16)?,
            app_sum_us: num(17)?,
            app_p50_us: opt(18)?,
            app_p95_us: opt(19)?,
            app_max_us: opt(20)?,
            system_n: num(21)?,
            system_sum_us: num(22)?,
            system_p50_us: opt(23)?,
            system_p95_us: opt(24)?,
            system_max_us: opt(25)?,
            rtt_n: num(26)?,
            rtt_sum_us: num(27)?,
            method: num(28)?,
        };
        s.validate()?;
        Ok(s)
    }
}
/// Direction codes on the wire: 1 = Mic, 2 = Speakers (same as BM1 Mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeCode {
    Mic,
    Speakers,
}
impl ModeCode {
    pub fn code(self) -> i64 {
        match self {
            Self::Mic => 1,
            Self::Speakers => 2,
        }
    }
    pub fn from_code(v: i64) -> Option<Self> {
        match v {
            1 => Some(Self::Mic),
            2 => Some(Self::Speakers),
            _ => None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    Number(i64),
    Blob(Vec<u8>),
    Flag(bool),
    Empty,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub kind: u8,
    pub session: [u8; 16],
    pub id: u64,
    pub reply: u64,
    pub stream: u64,
    pub revision: u64,
    pub body: Vec<Field>,
}
impl Message {
    pub fn new(kind: u8, stream: u64, nums: &[i64]) -> Self {
        Self {
            kind,
            stream,
            session: [0; 16],
            id: 0,
            reply: 0,
            revision: 0,
            body: nums.iter().copied().map(Field::Number).collect(),
        }
    }
    pub fn bytes(kind: u8, step: i64, blob: &[u8]) -> Self {
        let mut m = Self::new(kind, 0, &[step]);
        m.body.push(Field::Blob(blob.to_vec()));
        m
    }
    pub fn number(&self, i: usize) -> Result<i64> {
        match self.body.get(i) {
            Some(Field::Number(v)) => Ok(*v),
            _ => bail!("missing integer"),
        }
    }
    pub fn blob(&self, i: usize) -> Result<&[u8]> {
        match self.body.get(i) {
            Some(Field::Blob(v)) => Ok(v),
            _ => bail!("missing bytes"),
        }
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut e = Encoder::new(Vec::with_capacity(96));
        e.map(8)?
            .u8(0)?
            .u8(1)?
            .u8(1)?
            .u8(self.kind)?
            .u8(2)?
            .bytes(&self.session)?
            .u8(3)?
            .u64(self.id)?
            .u8(4)?
            .u64(self.reply)?
            .u8(5)?
            .u64(self.stream)?
            .u8(6)?
            .u64(self.revision)?
            .u8(7)?
            .map(self.body.len() as u64)?;
        for (i, f) in self.body.iter().enumerate() {
            e.u32(i as u32)?;
            match f {
                Field::Number(n) => e.i64(*n)?,
                Field::Blob(b) => {
                    ensure!(b.len() <= 4096);
                    e.bytes(b)?
                }
                Field::Flag(b) => e.bool(*b)?,
                Field::Empty => e.null()?,
            };
        }
        let bytes = e.into_writer();
        ensure!(bytes.len() <= MAX_CONTROL);
        Ok(bytes)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        ensure!((1..=MAX_CONTROL).contains(&bytes.len()));
        let mut d = Decoder::new(bytes);
        ensure!(d.map()? == Some(8) && d.u8()? == 0 && d.u8()? == 1 && d.u8()? == 1);
        let kind = d.u8()?;
        ensure!(matches!(kind, 1..=5 | 10..=34));
        ensure!(d.u8()? == 2);
        let session = d.bytes()?.try_into()?;
        let mut next = |key| -> Result<u64> {
            ensure!(d.u8()? == key);
            Ok(d.u64()?)
        };
        let (id, reply, stream, revision) = (next(3)?, next(4)?, next(5)?, next(6)?);
        ensure!(id != 0 && d.u8()? == 7);
        let Some(len @ 0..=32) = d.map()? else {
            bail!("invalid map")
        };
        let mut body = Vec::with_capacity(len as usize);
        for k in 0..len {
            ensure!(d.u64()? == k);
            body.push(match d.datatype()? {
                Type::Bytes => {
                    let b = d.bytes()?;
                    ensure!(b.len() <= 4096);
                    Field::Blob(b.to_vec())
                }
                Type::Null => {
                    d.null()?;
                    Field::Empty
                }
                Type::Bool => Field::Flag(d.bool()?),
                _ => Field::Number(d.i64()?),
            });
        }
        ensure!(d.position() == bytes.len());
        let m = Self {
            kind,
            session,
            id,
            reply,
            stream,
            revision,
            body,
        };
        ensure!(m.encode()? == bytes, "noncanonical CBOR");
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_vectors() {
        for stereo in [true, false] {
            let mut f = Frame::empty(1, 2, stereo, 1_000_000_000);
            f.system_ts = true;
            f.discontinuity = stereo;
            f.samples[..3].copy_from_slice(&[-32768, -1, 32767]);
            let mut buf = [0; MAX_PACKET];
            let data = f.encode(&mut buf).unwrap();
            assert_eq!(data.len(), if stereo { 1000 } else { 520 });
            assert_eq!(&data[40..46], &[0, 128, 255, 255, 255, 127]);
            let decoded = Frame::decode(data).unwrap();
            assert_eq!(decoded.samples, f.samples);
            assert_eq!(decoded.system_ts, f.system_ts);
            assert_eq!(decoded.discontinuity, f.discontinuity);
            for n in 0..data.len() {
                assert!(Frame::decode(&data[..n]).is_err());
            }
            for i in [0, 2, 3, 20, 37, 38] {
                let mut b = data.to_vec();
                b[i] ^= 128;
                assert!(Frame::decode(&b).is_err());
            }
            // Reserved flag bits must be rejected even with valid sizes.
            let mut b = data.to_vec();
            b[3] |= 8;
            assert!(Frame::decode(&b).is_err());
        }
    }
    #[test]
    fn reference_mic_header_and_tcp_prefix() {
        let mut f = Frame::empty(1, 2, false, 1_000_000_000);
        f.system_ts = true;
        let mut buf = [0; MAX_PACKET];
        let data = f.encode(&mut buf).unwrap();
        let expected = [
            0x42, 0x4d, 0x01, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0xe0,
            0x00, 0x00, 0x00, 0x00, 0x3b, 0x9a, 0xca, 0x00, 0x00, 0xf0, 0x01, 0xe0,
        ];
        assert_eq!(&data[..40], &expected);
        assert!(data[40..].iter().all(|b| *b == 0));
        assert_eq!(data.len(), 520);
        assert_eq!((data.len() as u16).to_be_bytes(), [0x02, 0x08]);
        assert_eq!(Frame::decode(data).unwrap().capture_ns, 1_000_000_000);
        let stereo = Frame::empty(1, 2, true, 1_000_000_000);
        let mut sbuf = [0; MAX_PACKET];
        let sdata = stereo.encode(&mut sbuf).unwrap();
        assert_eq!(sdata.len(), 1000);
        assert_eq!((sdata.len() as u16).to_be_bytes(), [0x03, 0xe8]);
        assert!(Frame::decode(&sdata[..999]).is_err());
    }
    #[test]
    fn canonical() {
        let mut m = Message::bytes(kind::PAIR, 1, &[9; 32]);
        m.id = 1;
        let mut b = m.encode().unwrap();
        assert_eq!(Message::decode(&b).unwrap(), m);
        b.push(0);
        assert!(Message::decode(&b).is_err());
        b.truncate(6);
        assert!(Message::decode(&b).is_err());
        // Unknown kind, invalid length, and oversized blobs fail before use.
        let mut bad = m.clone();
        bad.kind = 99;
        bad.id = 2;
        let raw = bad.encode().unwrap();
        assert!(Message::decode(&raw).is_err());
        assert!(Message::decode(&[0xff; MAX_CONTROL + 1]).is_err());
        assert!(Message::bytes(kind::PAIR, 1, &[0; 4097]).encode().is_err());
        // Every control message must carry canonical deterministic CBOR.
        let mut noncanonical = b"".to_vec();
        noncanonical.extend_from_slice(&[0xa8, 0x00, 0x01]);
        assert!(Message::decode(&noncanonical).is_err());
    }
    #[test]
    fn protocol_reference_vectors_match_files() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/bm1");
        let mut hello_p0 = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1]);
        hello_p0.id = 1;
        hello_p0.session = [0x11; 16];
        let mut hello_p1 = hello_p0.clone();
        hello_p1.body.push(Field::Number(EXT_P1));
        let mut caps = Message::caps(EXT_VERSION, 1, 2);
        caps.id = 1;
        let mut intent = Message::intent(1, ModeCode::Mic, 1, 2, 1);
        intent.id = 1;
        let mut route = Message::route(1, true, 0);
        route.id = 1;
        let mut state = Message::dir_state(ModeCode::Mic, 8, 1, 1, 1, 0);
        state.id = 1;
        let mut stats = Message::dir_stats(
            7,
            ModeCode::Mic,
            2,
            Some(35_000),
            None,
            Some(8_000),
            6000,
            6,
            12_000,
            15_000,
            900,
            0,
            1,
            30_000,
            Some(-1200),
            None,
            true,
            false,
            Some(52_000),
        );
        stats.id = 1;
        stats.session = [0x11; 16];
        let mut hello_p2 = hello_p0.clone();
        hello_p2.body.push(Field::Number(EXT_P2_MASK));
        let mut caps_p2 = Message::caps(EXT_VERSION, EXT_P2_MASK, 2);
        caps_p2.id = 1;
        let sstats = WireSessionStats {
            schema: 1,
            direction: ModeCode::Mic,
            final_stream: true,
            active_us: 30_000_000,
            expected: 6000,
            missing: 6,
            underruns: Some(1),
            overruns: Some(0),
            fill_us: Some(12_000),
            target_us: Some(15_000),
            jitter_n: 10,
            jitter_p95_us: Some(750),
            target_changes: 1,
            preset_mask: 1,
            flags: 0,
            stream_count: 1,
            app_n: 5994,
            app_sum_us: 203_796_000,
            app_p50_us: Some(34_000),
            app_p95_us: Some(52_000),
            app_max_us: Some(60_000),
            system_n: 0,
            system_sum_us: 0,
            system_p50_us: None,
            system_p95_us: None,
            system_max_us: None,
            rtt_n: 10,
            rtt_sum_us: 80_000,
            method: 1,
        };
        let mut session_stats = sstats.encode_body(7).unwrap();
        session_stats.id = 1;
        session_stats.session = [0x11; 16];
        session_stats.revision = 3;
        for (name, msg) in [
            ("hello-p0.hex", hello_p0),
            ("hello-p1.hex", hello_p1),
            ("caps.hex", caps),
            ("intent-add-mic.hex", intent),
            ("route-eligible.hex", route),
            ("dir-state-live.hex", state),
            ("dir-stats-example.hex", stats),
            ("hello-p2.hex", hello_p2),
            ("caps-p2.hex", caps_p2),
            ("session-stats-example.hex", session_stats),
        ] {
            let expected: String = std::fs::read_to_string(dir.join(name)).unwrap();
            let encoded = msg.encode().unwrap();
            let actual = encoded
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            assert_eq!(expected.trim(), actual, "vector {name}");
            assert_eq!(Message::decode(&encoded).unwrap(), msg);
        }
        // The P0 media header reference must stay byte-identical.
        let reference = std::fs::read_to_string(dir.join("reference-mic-header.hex")).unwrap();
        assert!(reference.trim_start().starts_with("424d0102"));
    }
    #[test]
    fn p1_extension_messages_and_optional_fields() {
        let mut hello = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1, EXT_P1]);
        hello.id = 1;
        let decoded = Message::decode(&hello.encode().unwrap()).unwrap();
        assert!(decoded.p1_supported());
        assert_eq!(decoded.extension_mask(), 1);
        // Old seven-field HELLO has mask 0.
        let mut old = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1]);
        old.id = 1;
        assert_eq!(
            Message::decode(&old.encode().unwrap())
                .unwrap()
                .extension_mask(),
            0
        );

        let mut caps = Message::caps(EXT_VERSION, 1, 2);
        caps.id = 1;
        assert_eq!(
            Message::decode(&caps.encode().unwrap()).unwrap().body,
            caps.body
        );
        let mut stats = Message::dir_stats(
            7,
            ModeCode::Mic,
            2,
            Some(35_000),
            None,
            Some(8_000),
            6000,
            6,
            12_000,
            15_000,
            900,
            0,
            1,
            30_000,
            Some(-1200),
            None,
            true,
            false,
            Some(52_000),
        );
        stats.id = 1;
        let s = Message::decode(&stats.encode().unwrap()).unwrap();
        assert_eq!(s.kind, kind::DIR_STATS);
        assert_eq!(s.body[2], Field::Number(35_000));
        assert_eq!(s.body[3], Field::Empty);
        assert_eq!(s.body[4], Field::Number(8_000));
        assert_eq!(s.body[15], Field::Flag(true));
        assert_eq!(s.body[16], Field::Flag(false));
        // Unknown direction code rejected by helper.
        assert!(ModeCode::from_code(3).is_none());
    }
    #[test]
    fn p2_hello_caps_and_session_stats_positive_and_negative_vectors() {
        let session = [0x11u8; 16];
        let mut hello_p2 = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1, EXT_P2_MASK]);
        hello_p2.id = 1;
        hello_p2.session = session;
        assert_eq!(hello_p2.extension_mask(), 3);
        assert!(hello_p2.p1_supported());
        assert!(hello_p2.summaries_supported());
        let decoded = Message::decode(&hello_p2.encode().unwrap()).unwrap();
        assert!(decoded.summaries_supported());
        let mut p0 = Message::new(kind::HELLO, 0, &[1, 2, 3, 1, 1000, 1, 1]);
        p0.id = 1;
        let p0 = Message::decode(&p0.encode().unwrap()).unwrap();
        assert_eq!(p0.extension_mask(), 0);
        assert!(!p0.p1_supported());

        let wire = WireSessionStats {
            schema: 1,
            direction: ModeCode::Mic,
            final_stream: true,
            active_us: 30_000_000,
            expected: 6000,
            missing: 6,
            underruns: Some(1),
            overruns: Some(0),
            fill_us: Some(12_000),
            target_us: Some(15_000),
            jitter_n: 10,
            jitter_p95_us: Some(750),
            target_changes: 1,
            preset_mask: 1,
            flags: 0,
            stream_count: 1,
            app_n: 5994,
            app_sum_us: 203_796_000,
            app_p50_us: Some(34_000),
            app_p95_us: Some(52_000),
            app_max_us: Some(60_000),
            system_n: 0,
            system_sum_us: 0,
            system_p50_us: None,
            system_p95_us: None,
            system_max_us: None,
            rtt_n: 10,
            rtt_sum_us: 80_000,
            method: 1,
        };
        let mut msg = wire.encode_body(7).unwrap();
        msg.id = 1;
        msg.session = session;
        msg.revision = 3;
        assert_eq!(msg.body.len(), MAX_SESSION_STATS_KEYS);
        let decoded = Message::decode(&msg.encode().unwrap()).unwrap();
        assert_eq!(WireSessionStats::decode_message(&decoded).unwrap(), wire);
        // Negative bodies are rejected, never converted to zeros.
        let mut bad = msg.clone();
        bad.body[1] = Field::Number(3);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[2] = Field::Number(1);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[5] = Field::Number(6001);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[13] = Field::Number(8);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[14] = Field::Number(16);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[19] = Field::Number(33_000);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[16] = Field::Number(5995);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[28] = Field::Number(2);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[15] = Field::Number(0);
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body.push(Field::Number(0));
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[27] = Field::Number(0);
        bad.body[26] = Field::Number(0);
        assert!(WireSessionStats::decode_message(&bad).is_ok());
        let mut bad = msg.clone();
        bad.body[10] = Field::Number(0);
        bad.body[11] = Field::Empty;
        assert!(WireSessionStats::decode_message(&bad).is_ok());
        let mut bad = msg.clone();
        bad.body[11] = Field::Empty;
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.reply = 5;
        assert!(WireSessionStats::decode_message(&bad).is_err());
        let mut bad = msg.clone();
        bad.body[3] = Field::Number(-1);
        assert!(WireSessionStats::decode_message(&bad).is_err());
    }
    #[test]
    fn historical_vectors_are_byte_unchanged_and_p2_vectors_present() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../protocol/bm1");
        let expected = [
            (
                "reference-mic-header.hex",
                "88bb460767d108209279307ca7a2fecb05c6f558a17d2d03271cd669445e53e8",
            ),
            (
                "hello-p0.hex",
                "40da519f4e9d58a2a91b3a17c92ab78c6cb8b0f9e564b4ed0645e54ecf1dc3e8",
            ),
            (
                "hello-p1.hex",
                "9c125bb3c99090196a81ae0239078303a76439f87f498b0d1bed8de12b2c3ce4",
            ),
            (
                "caps.hex",
                "18522bef17ee3cfef9995d17bf99a375401d613648115b9f5d5540aa32a2fe38",
            ),
            (
                "intent-add-mic.hex",
                "f4202e5ea382528b722fbe5d3ade9518e3f58ecb7d2faa803a1ec872a5140aea",
            ),
            (
                "route-eligible.hex",
                "80dcc8b69652119eecb8baa4b535aa6d6bd6c95ccd1fd39769c26434104e3bc9",
            ),
            (
                "dir-state-live.hex",
                "359543b863939dc94398033cfadd8a55385cdc9ac6262d30cda61df18a77a730",
            ),
            (
                "dir-stats-example.hex",
                "687c394fa4c54eb986e46b11fe21fb1dba0796e17ed1665e7c25f2ac578b95f1",
            ),
            (
                "hello-p2.hex",
                "e2df5db02ca5b4deca4e0ef73b52afaccb558a46bcac1f2f576971e6cf783186",
            ),
            (
                "caps-p2.hex",
                "5c84c52b8150bba7e5fa7587d5affd58b1b6b438aab7bf5ea1d648b5bb62c4e0",
            ),
            (
                "session-stats-example.hex",
                "21fdc3ed22fd3da15db4c8a00153e04ee266ff00b22d5ad99c36f4d66d1f2322",
            ),
        ];
        for (name, want) in expected {
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let got = ring::digest::digest(&ring::digest::SHA256, &bytes);
            let hex: String = got.as_ref().iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, want, "reference vector changed: {name}");
        }
    }
}

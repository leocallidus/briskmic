//! Versioned contract between the ordinary user-mode client and the isolated
//! Windows audio component. The signed system component is external to the
//! build tree; this module validates geometry, directions and versions before
//! any PCM pointer or shared-memory region is touched.
use bm_session::{Mode, RouteError};

pub const CONTRACT_VERSION: u32 = 1;
pub const MIC_ENDPOINT_NAME: &str = "briskmic Microphone";
pub const SPEAKERS_ENDPOINT_NAME: &str = "briskmic Speakers";
pub const SAMPLE_RATE: u32 = 48_000;
pub const FRAME_SAMPLES: u32 = 240;
pub const MAX_FRAME_BYTES: usize = 960;
pub const MAX_QUEUE_FRAMES: usize = 64;
/// Fixed ring budget per direction (frames * max frame bytes). Two directions
/// plus the conversion scratch stay well below the 2 MiB client limit.
pub const RING_BYTES_PER_DIRECTION: usize = MAX_QUEUE_FRAMES * MAX_FRAME_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointDirection {
    Capture,
    Render,
}
impl EndpointDirection {
    pub fn endpoint_name(self) -> &'static str {
        match self {
            Self::Capture => MIC_ENDPOINT_NAME,
            Self::Render => SPEAKERS_ENDPOINT_NAME,
        }
    }
    pub fn mode(self) -> Mode {
        match self {
            Self::Capture => Mode::Mic,
            Self::Render => Mode::Speakers,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameGeometry {
    pub sample_rate: u32,
    pub samples_per_channel: u32,
    pub channels: u16,
    pub bytes_per_sample: u16,
}
impl FrameGeometry {
    pub fn for_mode(mode: Mode) -> Self {
        Self {
            sample_rate: SAMPLE_RATE,
            samples_per_channel: FRAME_SAMPLES,
            channels: if mode == Mode::Mic { 1 } else { 2 },
            bytes_per_sample: 2,
        }
    }
    pub fn frame_bytes(self) -> Result<usize, RouteError> {
        let samples = (self.samples_per_channel as usize)
            .checked_mul(self.channels as usize)
            .ok_or(RouteError::Other("contract.geometry".into()))?;
        let bytes = samples
            .checked_mul(self.bytes_per_sample as usize)
            .ok_or(RouteError::Other("contract.geometry".into()))?;
        if self.sample_rate != SAMPLE_RATE
            || self.samples_per_channel != FRAME_SAMPLES
            || !matches!(self.channels, 1 | 2)
            || self.bytes_per_sample != 2
            || bytes > MAX_FRAME_BYTES
        {
            return Err(RouteError::Other("contract.geometry".into()));
        }
        Ok(bytes)
    }
    pub fn validate_chunk(
        self,
        frames: u32,
        byte_len: usize,
        offset: usize,
    ) -> Result<(), RouteError> {
        let frame = self.frame_bytes()?;
        if frames == 0 || frames as usize > MAX_QUEUE_FRAMES {
            return Err(RouteError::Other("contract.frames".into()));
        }
        let total = (frames as usize)
            .checked_mul(frame)
            .ok_or(RouteError::Other("contract.overflow".into()))?;
        let end = offset
            .checked_add(byte_len)
            .ok_or(RouteError::Other("contract.overflow".into()))?;
        if byte_len > total || end > RING_BYTES_PER_DIRECTION {
            return Err(RouteError::Other("contract.bounds".into()));
        }
        Ok(())
    }
}

/// Check that an installed component speaks the exact version and exposes the
/// expected endpoint identity. Mismatch keeps PCM closed.
pub fn verify_component(
    found_version: Option<u32>,
    endpoint_matches: bool,
    direction: EndpointDirection,
) -> Result<FrameGeometry, RouteError> {
    if !endpoint_matches {
        return Err(RouteError::Missing);
    }
    match found_version {
        Some(v) if v == CONTRACT_VERSION => {
            FrameGeometry::for_mode(direction.mode()).frame_bytes()?;
            Ok(FrameGeometry::for_mode(direction.mode()))
        }
        Some(v) => Err(RouteError::IncompatibleVersion {
            found: v.to_string(),
            want: CONTRACT_VERSION.to_string(),
        }),
        None => Err(RouteError::ServiceStopped),
    }
}

/// System endpoints must remain permanently present so a playing application
/// never silently falls back to another output. The render endpoint returns
/// zeros while no session is admitted.
pub fn is_silent_render_valid(mode: Mode, frames: &[i16], channels: usize) -> bool {
    mode == Mode::Speakers && channels == 2 && frames.iter().all(|s| *s == 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_matches_bm1_frames() {
        assert_eq!(
            FrameGeometry::for_mode(Mode::Mic).frame_bytes().unwrap(),
            480
        );
        assert_eq!(
            FrameGeometry::for_mode(Mode::Speakers)
                .frame_bytes()
                .unwrap(),
            960
        );
        const { assert!(RING_BYTES_PER_DIRECTION * 2 < 2 * 1024 * 1024) };
    }
    #[test]
    fn rejects_overflow_bounds_and_wrong_version() {
        let g = FrameGeometry::for_mode(Mode::Speakers);
        assert!(g.validate_chunk(1, 960, 0).is_ok());
        assert!(g.validate_chunk(1, 961, 0).is_err());
        assert!(g.validate_chunk(1, 960, usize::MAX).is_err());
        assert!(g.validate_chunk(0, 0, 0).is_err());
        assert!(
            g.validate_chunk(MAX_QUEUE_FRAMES as u32 + 1, 960, 0)
                .is_err()
        );
        assert_eq!(
            verify_component(Some(1), true, EndpointDirection::Capture).unwrap(),
            FrameGeometry::for_mode(Mode::Mic)
        );
        assert_eq!(
            verify_component(Some(2), true, EndpointDirection::Capture),
            Err(RouteError::IncompatibleVersion {
                found: "2".into(),
                want: "1".into()
            })
        );
        assert_eq!(
            verify_component(Some(1), false, EndpointDirection::Render),
            Err(RouteError::Missing)
        );
        assert_eq!(
            verify_component(None, true, EndpointDirection::Render),
            Err(RouteError::ServiceStopped)
        );
    }
    #[test]
    fn silent_render_is_mono_to_stereo_safe() {
        assert!(is_silent_render_valid(Mode::Speakers, &[0; 480], 2));
        assert!(!is_silent_render_valid(Mode::Speakers, &[1; 480], 2));
        assert!(!is_silent_render_valid(Mode::Mic, &[0; 480], 2));
    }
}

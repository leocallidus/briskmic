use anyhow::{Context, Result};
use bm_audio::Audio;
use bm_session::Mode;
use std::{ffi::c_void, ptr::NonNull, sync::Arc};

unsafe extern "C" {
    fn bm_open(q: *const c_void, speakers: bool) -> *mut c_void;
    fn bm_close(handle: *mut c_void);
}
/// SAFETY: C callbacks operate on the queue held by the device until the
/// thread loop has stopped. A PW buffer is only borrowed for one callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn bm_pcm(q: *const Audio, data: *mut i16, count: usize, speakers: bool) {
    let audio = unsafe { &*q };
    if speakers {
        let id = audio.gate_dir(Mode::Speakers);
        audio.capture_dir(
            Mode::Speakers,
            id,
            unsafe { std::slice::from_raw_parts(data, count) },
            2,
        )
    } else {
        let id = audio.gate_dir(Mode::Mic);
        audio.play_dir(
            Mode::Mic,
            id,
            unsafe { std::slice::from_raw_parts_mut(data, count) },
            1,
        )
    }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn bm_connected(q: *const Audio, connected: bool, speakers: bool) {
    let audio = unsafe { &*q };
    if speakers {
        audio.set_presence_dir(Mode::Speakers, true, connected)
    } else {
        audio.set_presence_dir(Mode::Mic, false, connected)
    }
}
pub struct Device {
    handle: NonNull<c_void>,
    _queue: Arc<Audio>,
}
// Only the thread loop touches the stream. Drop may stop it from any other thread.
unsafe impl Send for Device {}
impl Device {
    pub fn open(queue: Arc<Audio>, direction: Mode) -> Result<Self> {
        let speakers = direction == Mode::Speakers;
        let handle = NonNull::new(unsafe { bm_open(Arc::as_ptr(&queue).cast(), speakers) })
            .context("route.failed")?;
        Ok(Self {
            handle,
            _queue: queue,
        })
    }
}
impl Drop for Device {
    fn drop(&mut self) {
        unsafe { bm_close(self.handle.as_ptr()) }
    }
}

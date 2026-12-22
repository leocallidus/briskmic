//! Windows 11 x64 platform adapter. Almost all code is compiled only on
//! Windows; the audio contract module is portable and unit-tested everywhere.
pub mod audio_contract;
#[cfg(windows)]
pub mod host;
#[cfg(windows)]
pub mod platform;
#[cfg(windows)]
pub mod store;
#[cfg(windows)]
pub mod usbpath;

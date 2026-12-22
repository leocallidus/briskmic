//! Platform-independent desktop plumbing shared by Linux and Windows:
//! ADB discovery/ownership, DNS-SD publishing, preferences schema 2 and
//! cross-platform data locations. No UI, event loop or audio code lives here.
pub mod adb;
pub mod net;
pub mod paths;
pub mod prefs;
pub mod shortcuts;

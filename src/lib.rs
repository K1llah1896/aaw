//! Platform-independent pieces of the `aim-anywhere` overlay PoC.
//!
//! Everything in this library is deterministic logic that can be tested on any
//! platform. Native Win32 code lives in [`win`] and is compiled on Windows only.

pub mod geometry;
pub mod hotkeys;
pub mod state;

#[cfg(windows)]
pub mod win;

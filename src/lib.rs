//! Platform-independent pieces of the `aim-anywhere` overlay PoC.
//!
//! Everything in this library is deterministic logic that can be tested on any
//! platform. Native Win32 code lives in [`win`] and is compiled on Windows only.

pub mod blur;
pub mod display;
pub mod geometry;
pub mod history;
pub mod hotkeys;
pub mod hud;
pub mod log;
pub mod mode;
pub mod paths;
pub mod placement;
pub mod resilience;
pub mod sensitivity;
pub mod session;
pub mod settings;
pub mod store;

#[cfg(windows)]
pub mod win;

//! Small Win32 helpers shared by the overlay and the PoC verification probe.

pub mod history;
pub mod overlay;
pub mod sys;
pub mod tray;

pub use crate::log::EventLog;

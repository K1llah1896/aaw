//! Small Win32 helpers shared by the overlay and the PoC verification probe.

pub mod log;
pub mod overlay;
pub mod sys;

pub use log::EventLog;

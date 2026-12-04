//! Locations for the files this application keeps on the local machine.
//!
//! Everything lives under one profile directory so a user can find, back up, or
//! delete all of it in one place. `AIM_ANYWHERE_DATA_DIR` overrides the
//! directory, which the acceptance probe uses to keep a run away from the real
//! profile and to exercise preference combinations.

use std::path::PathBuf;

/// Environment variable that replaces the profile directory.
pub const DATA_DIR_ENV: &str = "AIM_ANYWHERE_DATA_DIR";

/// The profile directory, or `None` when the platform does not expose one.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(DATA_DIR_ENV) {
        let dir = PathBuf::from(dir);
        return if dir.as_os_str().is_empty() {
            None
        } else {
            Some(dir)
        };
    }
    // Windows keeps per-user application data in `%LOCALAPPDATA%`. Anything
    // else (a Linux unit-test run) has no profile directory to speak of.
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("aim-anywhere"))
}

/// `config.json` inside the profile directory.
pub fn config_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("config.json"))
}

/// `sessions.db` inside the profile directory.
pub fn database_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("sessions.db"))
}

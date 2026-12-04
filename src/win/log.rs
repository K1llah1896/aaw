//! Line-oriented event log used as PoC evidence.
//!
//! Both the overlay and the probe write to the same file so a run leaves one
//! chronological record of overlay events and probe actions. The application
//! itself has no console, so this file is the only place its diagnostics
//! survive.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A log larger than this is emptied once, at startup, so an installation that
/// runs for months does not grow without bound. The check never happens on the
/// write path.
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

pub struct EventLog {
    path: PathBuf,
    file: File,
    start: Instant,
    last_error: Option<String>,
    /// Also write every line to stderr. Meaningful only for the application
    /// itself: with no console attached the write is a no-op, but a debugger or
    /// a redirected shell still sees it.
    mirror_stderr: bool,
}

impl EventLog {
    /// Create (truncate) the log file.
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        // Truncate first, then keep every handle in append mode: a plain write
        // handle keeps its own file position and would silently overwrite the
        // lines another process (the overlay) appended in the meantime.
        std::fs::write(&path, b"")?;
        Self::open_append(path)
    }

    /// Open an existing file for appending (creating it if needed).
    pub fn open_append(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self {
            path,
            file,
            start: Instant::now(),
            last_error: None,
            mirror_stderr: false,
        })
    }

    /// Open the log for an application run: keep previous lines, but empty the
    /// file first when it grew past [`MAX_LOG_BYTES`]. Every line is mirrored to
    /// stderr as well.
    pub fn open_for_startup(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let oversized = std::fs::metadata(&path)
            .map(|metadata| metadata.len() > MAX_LOG_BYTES)
            .unwrap_or(false);
        if oversized {
            if let Some(parent) = path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            std::fs::write(&path, b"")?;
        }
        let mut log = Self::open_append(path)?;
        log.mirror_stderr = true;
        Ok(log)
    }

    /// Resolve the log path from `AIM_ANYWHERE_POC_LOG`, else the profile
    /// directory, else the temp dir (a machine with no profile at all).
    pub fn default_path() -> PathBuf {
        if let Some(path) = std::env::var_os("AIM_ANYWHERE_POC_LOG") {
            return PathBuf::from(path);
        }
        crate::paths::data_dir()
            .map(|dir| dir.join("aim-anywhere.log"))
            .unwrap_or_else(|| std::env::temp_dir().join("aim-anywhere.log"))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Confirm the log is actually writable (a network/UNC path can accept
    /// `open` yet drop every subsequent write) and that the first line landed.
    pub fn verify_written(&self) -> io::Result<()> {
        if let Some(error) = &self.last_error {
            return Err(io::Error::other(format!(
                "log file {} rejected writes: {error}",
                self.path.display()
            )));
        }
        let length = std::fs::metadata(&self.path)
            .map_err(|error| {
                io::Error::other(format!(
                    "log file {} is missing after writing: {error}",
                    self.path.display()
                ))
            })?
            .len();
        if length == 0 {
            return Err(io::Error::other(format!(
                "log file {} accepted no writes",
                self.path.display()
            )));
        }
        Ok(())
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    pub fn event(&mut self, message: &str) {
        let elapsed = self.start.elapsed().as_millis();
        if let Err(error) = writeln!(self.file, "t={elapsed} {message}") {
            self.last_error = Some(error.to_string());
            return;
        }
        if let Err(error) = self.file.flush() {
            self.last_error = Some(error.to_string());
        }
        if self.mirror_stderr {
            // A GUI binary has no console; this write is then a silent no-op.
            eprintln!("t={elapsed} {message}");
        }
    }
}

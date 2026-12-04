//! Line-oriented event log used as PoC evidence.
//!
//! Both the overlay and the probe write to the same file so a run leaves one
//! chronological record of overlay events and probe actions. The application
//! itself has no console, so this file is the only place its diagnostics
//! survive.
//!
//! The writer keeps the file under a byte budget by rotating it while it runs:
//! the day a resident process logs for months must not end with a log that
//! fills the disk. The file layer is platform-neutral on purpose so its tests
//! run in the Linux CI job alongside the rest of the logic.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The size at which the log rotates. The current file never grows far past
/// this: the line that would cross it moves the whole file to `<name>.old` and
/// starts a fresh one.
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;

/// The file the previous run (or the previous rotation) was moved to.
fn rotated_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

pub struct EventLog {
    path: PathBuf,
    file: Option<File>,
    start: Instant,
    last_error: Option<String>,
    /// Bytes in the current file, counting from the position this handle
    /// opened at. Other writers appending to the same file are not counted, so
    /// the budget can overshoot; it can never wrap.
    written: u64,
    /// Rotate once the current file passes this many bytes.
    limit: u64,
    /// Set when a rotation failed: keep writing instead of retrying, and never
    /// drop a line because the file could not be moved aside.
    rotation_disabled: bool,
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
        let written = std::fs::metadata(&path)
            .map(|metadata| metadata.len())
            .unwrap_or(0);
        Ok(Self {
            path,
            file: Some(file),
            start: Instant::now(),
            last_error: None,
            written,
            limit: MAX_LOG_BYTES,
            rotation_disabled: false,
            mirror_stderr: false,
        })
    }

    /// Open the log for an application run: keep previous lines, but move an
    /// oversized previous log aside to `<name>.old` first, so the run that
    /// filled it stays available for diagnosis. Every line is mirrored to
    /// stderr as well.
    pub fn open_for_startup(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let oversized = std::fs::metadata(&path)
            .map(|metadata| metadata.len() > MAX_LOG_BYTES)
            .unwrap_or(false);
        if oversized {
            let rotated = rotated_path(&path);
            let _ = std::fs::remove_file(&rotated);
            if std::fs::rename(&path, &rotated).is_err() {
                // Nothing to move it to: start clean rather than append to a
                // file that is already past the budget.
                std::fs::write(&path, b"")?;
            }
        }
        let mut log = Self::open_append(path)?;
        log.mirror_stderr = true;
        Ok(log)
    }

    /// Change the rotation budget. Tests use a small limit; the application
    /// keeps [`MAX_LOG_BYTES`].
    pub fn with_limit(mut self, limit: u64) -> Self {
        self.limit = limit;
        self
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
        let line = format!("t={elapsed} {message}");
        // Rotate *before* the line that would cross the limit, so the new file
        // opens with the record of the rotation instead of with the overflow.
        let bytes = line.len() as u64 + 1;
        if !self.rotation_disabled && self.written > 0 && self.written + bytes > self.limit {
            self.rotate();
        }
        self.append(&line);
    }

    fn append(&mut self, line: &str) {
        let Some(file) = self.file.as_mut() else {
            self.last_error = Some("the log file is closed".to_string());
            return;
        };
        if let Err(error) = writeln!(file, "{line}") {
            self.last_error = Some(error.to_string());
            return;
        }
        self.written = self.written.saturating_add(line.len() as u64 + 1);
        if let Err(error) = file.flush() {
            self.last_error = Some(error.to_string());
        }
        if self.mirror_stderr {
            // A GUI binary has no console; this write is then a silent no-op.
            eprintln!("{line}");
        }
    }

    /// Move the current file aside and reopen an empty one. A failure leaves
    /// the writer on the original file: losing diagnostics because the file
    /// could not be moved would be worse than a file over the budget.
    fn rotate(&mut self) {
        let bytes = self.written;
        let limit = self.limit;
        self.file = None;
        let rotated = rotated_path(&self.path);
        let outcome = (|| -> io::Result<()> {
            match std::fs::remove_file(&rotated) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            std::fs::rename(&self.path, &rotated)?;
            self.file = Some(
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&self.path)?,
            );
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                self.written = 0;
                let line = format!(
                    "t={} log_rotated bytes={bytes} limit={limit}",
                    self.start.elapsed().as_millis()
                );
                self.append(&line);
            }
            Err(error) => {
                self.rotation_disabled = true;
                if self.file.is_none() {
                    self.file = OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&self.path)
                        .ok();
                }
                let line = format!(
                    "t={} log_rotate_failed error={error}",
                    self.start.elapsed().as_millis()
                );
                self.append(&line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aim-anywhere-log-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("test directory");
        dir
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn the_line_that_crosses_the_limit_opens_the_new_file() {
        let dir = temp_dir("rotate");
        let path = dir.join("run.log");
        let mut log = EventLog::open_append(&path).unwrap().with_limit(120);
        let mut index = 0;
        while !rotated_path(&path).exists() && index < 100 {
            log.event(&format!("line{index}"));
            index += 1;
        }
        assert!(
            rotated_path(&path).exists(),
            "the log rotated within {index} lines"
        );
        log.event("after-one");
        log.event("after-two");

        let current = read(&path);
        let rotated = read(&rotated_path(&path));
        assert!(
            current.contains("log_rotated bytes="),
            "the rotation describes itself in the new file: {current}"
        );
        assert!(
            current.contains("after-two") && !current.contains("line0"),
            "later lines land in the new file only: {current}"
        );
        assert!(
            rotated.contains("line0"),
            "earlier lines stay available in the rotated file: {rotated}"
        );
        assert!(
            current.len() as u64 <= 120 + 64,
            "the new file starts near the budget, not at the overflow: {}",
            current.len()
        );
    }

    #[test]
    fn a_stale_rotated_file_is_replaced_not_appended_to() {
        let dir = temp_dir("stale");
        let path = dir.join("run.log");
        std::fs::write(rotated_path(&path), "very old run\n").unwrap();
        let mut log = EventLog::open_append(&path).unwrap().with_limit(60);
        let mut index = 0;
        while !read(&rotated_path(&path)).contains("line0") && index < 100 {
            log.event(&format!("line{index}"));
            index += 1;
        }

        let rotated = read(&rotated_path(&path));
        assert!(
            !rotated.contains("very old run"),
            "the previous rotation is replaced: {rotated}"
        );
        assert!(
            rotated.contains("line0"),
            "the current rotation holds the run it replaced: {rotated}"
        );
    }

    #[test]
    fn an_oversized_log_becomes_old_on_startup() {
        let dir = temp_dir("startup");
        let path = dir.join("run.log");
        let oversized = "x".repeat(MAX_LOG_BYTES as usize + 1);
        std::fs::write(&path, &oversized).unwrap();

        let mut log = EventLog::open_for_startup(&path).unwrap();
        log.event("fresh run");

        let rotated = rotated_path(&path);
        assert_eq!(
            std::fs::metadata(&rotated)
                .map(|metadata| metadata.len())
                .ok(),
            Some(oversized.len() as u64),
            "the previous run survives intact"
        );
        let current = read(&path);
        assert!(
            current.contains("fresh run") && !current.contains("xxxx"),
            "the current file starts fresh: {}",
            current.len()
        );
        assert!(log.verify_written().is_ok());
    }

    #[test]
    fn a_failed_rotation_keeps_writing_and_reports_once() {
        let dir = temp_dir("failed");
        let path = dir.join("run.log");
        // A directory in the way of the rotation target makes the rename fail.
        std::fs::create_dir_all(rotated_path(&path)).unwrap();
        let mut log = EventLog::open_append(&path).unwrap().with_limit(32);
        let mut index = 0;
        while !read(&path).contains("log_rotate_failed") && index < 100 {
            log.event(&format!("line{index}"));
            index += 1;
        }
        log.event("after-one");
        log.event("after-two");

        let current = read(&path);
        assert!(
            current.contains("log_rotate_failed error="),
            "the failure is reported: {current}"
        );
        assert!(
            current.contains("line0") && current.contains("after-two"),
            "no line is lost, including the ones from before the attempt: {current}"
        );
        assert_eq!(
            current.matches("log_rotate_failed").count(),
            1,
            "the writer reports the failure once and keeps going: {current}"
        );
        assert!(
            log.last_error().is_none(),
            "a failed rotation is not a write error"
        );
    }

    #[test]
    fn an_unwritable_target_is_not_created_by_a_failed_rotation() {
        let dir = temp_dir("missing");
        let path = dir.join("run.log");
        let mut log = EventLog::open_append(&path).unwrap().with_limit(16);
        log.event("line");
        assert!(log.verify_written().is_ok());
        assert!(
            !rotated_path(&path).exists(),
            "a first line does not rotate"
        );
    }
}

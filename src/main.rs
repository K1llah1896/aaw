//! `aim-anywhere` — desktop overlay aim trainer (PoC stage).
//!
//! This binary owns the overlay window and its global shortcuts. It runs
//! without a console window when built for Windows.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    if let Err(error) = aim_anywhere::win::overlay::run() {
        aim_anywhere::win::overlay::report_fatal(error.as_ref());
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!(
        "aim-anywhere overlay PoC requires Windows. \
         Build with --target x86_64-pc-windows-gnu (see docs/poc/build.md)."
    );
    std::process::exit(2);
}

//! Which monitor the overlay occupies, and how its DPI affects training scale.
//!
//! The Windows layer enumerates monitors and reports their work areas and DPI;
//! this module decides which one the overlay belongs to and turns that monitor's
//! DPI into a scale factor. Keeping both here means the rule and the correction
//! are testable on a machine with no monitors at all.

use crate::geometry::Rect;

/// DPI at which Windows reports one pointer count as one physical pixel.
pub const REFERENCE_DPI: u32 = 96;

/// The narrowest and widest DPI factor treated as plausible. Anything outside
/// is a reported value that cannot be right (a driver returning 0, or a decimal
/// DPI read as an integer), and clamping keeps it from collapsing the geometry.
pub const MIN_DPI_FACTOR: f64 = 0.5;
/// See [`MIN_DPI_FACTOR`].
pub const MAX_DPI_FACTOR: f64 = 5.0;

/// One monitor, in physical pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// Position in the enumeration at the time it was read. Not an identity:
    /// the order is not stable across a display change.
    pub index: usize,
    /// Stable identity across a display change, e.g. `\\.\DISPLAY1`.
    pub device: String,
    /// The area left to the application: the monitor minus its taskbar.
    pub work_area: Rect,
    /// Effective DPI, which is what pointer movement follows.
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    pub fn new(
        index: usize,
        device: impl Into<String>,
        work_area: Rect,
        dpi: u32,
        primary: bool,
    ) -> Self {
        Self {
            index,
            device: device.into(),
            work_area,
            dpi: dpi.max(1),
            primary,
        }
    }
}

/// Choose the monitor the overlay should occupy.
///
/// The foreground window's monitor wins, because that is the screen the user is
/// working on. The pointer's monitor is the fallback for when there is no
/// ordinary foreground window, and the primary monitor is the last resort.
/// Indices are `Monitor::index` values; out-of-range ones are ignored rather
/// than trusted.
pub fn choose(
    monitors: &[Monitor],
    foreground: Option<usize>,
    pointer: Option<usize>,
) -> Option<usize> {
    let existing = |index: usize| monitors.iter().any(|monitor| monitor.index == index);

    if let Some(index) = foreground.filter(|index| existing(*index)) {
        return Some(index);
    }
    if let Some(index) = pointer.filter(|index| existing(*index)) {
        return Some(index);
    }
    monitors
        .iter()
        .find(|monitor| monitor.primary)
        .or_else(|| monitors.first())
        .map(|monitor| monitor.index)
}

/// How much larger a physical pixel count is than a pointer count at `dpi`.
///
/// Windows scales pointer movement by the monitor's DPI, so at 144 DPI one
/// count covers 1.5 physical pixels. An implausible DPI falls back to the
/// reference instead of to zero, which would make targets vanish.
pub fn dpi_factor(dpi: u32) -> f64 {
    if dpi < 1 {
        return 1.0;
    }
    let factor = f64::from(dpi) / f64::from(REFERENCE_DPI);
    if !factor.is_finite() {
        return 1.0;
    }
    factor.clamp(MIN_DPI_FACTOR, MAX_DPI_FACTOR)
}

/// The pixels-per-degree a session should actually use for geometry on a
/// monitor with `dpi`.
pub fn effective_pixels_per_degree(pixels_per_degree: f64, dpi: u32) -> f64 {
    pixels_per_degree * dpi_factor(dpi)
}

/// Whether a monitor read after a display change is the one we already had.
///
/// Device names survive a re-enumeration at a different index or position, which
/// is what makes it safe to keep a running session across a re-plug. An empty
/// name is never treated as a match, since several nameless entries would all
/// collide.
pub fn same_monitor(previous: &Monitor, next: &Monitor) -> bool {
    !previous.device.is_empty() && previous.device == next.device
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(index: usize, device: &str, x: i32, primary: bool) -> Monitor {
        Monitor::new(
            index,
            device,
            Rect::from_size(x, 0, 2560, 1032),
            REFERENCE_DPI,
            primary,
        )
    }

    fn two_monitors() -> Vec<Monitor> {
        vec![
            monitor(0, r"\\.\DISPLAY2", 0, true),
            monitor(1, r"\\.\DISPLAY1", 2560, false),
        ]
    }

    #[test]
    fn the_foreground_monitor_wins() {
        let monitors = two_monitors();
        assert_eq!(choose(&monitors, Some(1), Some(0)), Some(1));
    }

    #[test]
    fn without_a_foreground_window_the_pointer_decides() {
        let monitors = two_monitors();
        assert_eq!(choose(&monitors, None, Some(1)), Some(1));
    }

    #[test]
    fn without_either_the_primary_monitor_is_used() {
        let monitors = two_monitors();
        assert_eq!(choose(&monitors, None, None), Some(0));
    }

    #[test]
    fn an_unknown_index_is_ignored_rather_than_trusted() {
        let monitors = two_monitors();
        assert_eq!(choose(&monitors, Some(7), Some(1)), Some(1));
        assert_eq!(choose(&monitors, Some(7), Some(9)), Some(0));
    }

    #[test]
    fn no_monitors_means_no_choice() {
        assert_eq!(choose(&[], Some(0), Some(0)), None);
    }

    #[test]
    fn a_list_without_a_primary_flag_still_yields_one() {
        let monitors = vec![monitor(4, r"\\.\DISPLAY9", 0, false)];
        assert_eq!(choose(&monitors, None, None), Some(4));
    }

    #[test]
    fn the_reference_dpi_is_a_no_op() {
        assert_eq!(dpi_factor(96), 1.0);
        assert_eq!(effective_pixels_per_degree(70.0, 96), 70.0);
    }

    #[test]
    fn scaled_monitors_multiply_the_scale() {
        assert!((dpi_factor(144) - 1.5).abs() < 1e-9);
        assert!((dpi_factor(120) - 1.25).abs() < 1e-9);
        assert!((dpi_factor(192) - 2.0).abs() < 1e-9);
        assert!((effective_pixels_per_degree(70.0, 192) - 140.0).abs() < 1e-9);
    }

    #[test]
    fn an_implausible_dpi_falls_back_instead_of_collapsing() {
        assert_eq!(dpi_factor(0), 1.0);
        assert_eq!(dpi_factor(1), MIN_DPI_FACTOR);
        assert_eq!(dpi_factor(96_000), MAX_DPI_FACTOR);
        assert!(effective_pixels_per_degree(70.0, 0) > 0.0);
    }

    #[test]
    fn the_same_device_is_the_same_monitor_after_a_re_enumeration() {
        let before = monitor(0, r"\\.\DISPLAY1", 0, true);
        let after = monitor(1, r"\\.\DISPLAY1", 2560, false);
        assert!(same_monitor(&before, &after));
    }

    #[test]
    fn different_or_missing_names_do_not_match() {
        let one = monitor(0, r"\\.\DISPLAY1", 0, true);
        let other = monitor(0, r"\\.\DISPLAY2", 0, true);
        let unnamed = monitor(0, "", 0, true);
        assert!(!same_monitor(&one, &other));
        assert!(!same_monitor(&unnamed, &unnamed.clone()));
    }
}

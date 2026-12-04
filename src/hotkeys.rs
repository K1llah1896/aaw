//! Global shortcut definitions shared by the overlay and the verification probe.
//!
//! Both processes must agree on the exact chords, so they live here instead of
//! being duplicated. `Ctrl+Alt+P` alone is taken by other applications on the
//! reference test machine, hence the extra `Shift`.

/// Virtual-key code for `A`: toggle show/hide.
pub const SHOW_HIDE_VK: u32 = 0x41;
/// Virtual-key code for `P`: toggle pause.
pub const PAUSE_VK: u32 = 0x50;

pub const USE_CONTROL: bool = true;
pub const USE_ALT: bool = true;
pub const USE_SHIFT: bool = true;

/// Human-readable description used in logs and documentation.
pub const SHOW_HIDE_DESCRIPTION: &str = "Ctrl+Alt+Shift+A";
pub const PAUSE_DESCRIPTION: &str = "Ctrl+Alt+Shift+P";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_are_distinct_and_well_formed() {
        assert_ne!(SHOW_HIDE_VK, PAUSE_VK);
        assert!((u32::from(b'A')) == SHOW_HIDE_VK);
        assert!((u32::from(b'P')) == PAUSE_VK);
        // Every shortcut keeps the three-modifier prefix this machine needs to
        // stay clear of shortcuts other applications already own.
        assert_eq!((USE_CONTROL, USE_ALT, USE_SHIFT), (true, true, true));
        assert!(SHOW_HIDE_DESCRIPTION.contains('A'));
        assert!(PAUSE_DESCRIPTION.contains('P'));
    }
}

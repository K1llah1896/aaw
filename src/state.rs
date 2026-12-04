//! Overlay lifecycle state: visible/paused and whether input is accepted.

use crate::geometry::TargetLayout;

/// Visibility and pause state of the overlay, independent of Win32.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayState {
    visible: bool,
    paused: bool,
}

impl OverlayState {
    /// The overlay starts hidden: the app idles in the background.
    pub const fn hidden() -> Self {
        Self {
            visible: false,
            paused: false,
        }
    }

    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Input is only accepted while the overlay is shown and not paused.
    pub const fn accepts_input(&self) -> bool {
        self.visible && !self.paused
    }

    pub fn set_visible(&mut self, visible: bool) -> bool {
        self.visible = visible;
        self.paused = if visible { self.paused } else { false };
        self.visible
    }

    pub fn toggle_visible(&mut self) -> bool {
        self.set_visible(!self.visible)
    }

    pub fn toggle_paused(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    /// Hit test that also applies the "accepts input" gate.
    pub fn hit_test(&self, layout: &TargetLayout, x: i32, y: i32) -> Option<usize> {
        if self.accepts_input() {
            layout.hit_test(x, y)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn layout() -> TargetLayout {
        TargetLayout::for_work_area(Rect::from_size(0, 0, 1280, 720))
    }

    #[test]
    fn starts_hidden_and_input_inactive() {
        let state = OverlayState::hidden();
        assert!(!state.is_visible());
        assert!(!state.is_paused());
        assert!(!state.accepts_input());
        assert_eq!(state.hit_test(&layout(), 640, 360), None);
    }

    #[test]
    fn visible_overlay_accepts_input_until_paused() {
        let mut state = OverlayState::hidden();
        assert!(state.toggle_visible());
        assert!(state.accepts_input());
        let target = layout().targets[0];
        assert_eq!(state.hit_test(&layout(), target.x, target.y), Some(0));

        assert!(state.toggle_paused());
        assert!(state.is_visible());
        assert!(!state.accepts_input());
        assert_eq!(state.hit_test(&layout(), target.x, target.y), None);

        assert!(!state.toggle_paused());
        assert!(state.accepts_input());
    }

    #[test]
    fn hiding_resets_pause_and_stops_input() {
        let mut state = OverlayState::hidden();
        state.toggle_visible();
        state.toggle_paused();
        assert!(state.is_paused());
        assert!(!state.toggle_visible());
        assert!(!state.is_visible());
        assert!(!state.is_paused());
        assert!(!state.accepts_input());
    }

    #[test]
    fn showing_again_keeps_running_not_paused() {
        let mut state = OverlayState::hidden();
        state.toggle_visible();
        state.toggle_paused();
        state.set_visible(false);
        state.set_visible(true);
        assert!(state.is_visible());
        assert!(!state.is_paused());
        assert!(state.accepts_input());
    }
}

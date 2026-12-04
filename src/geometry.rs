//! Overlay geometry: work-area rectangles and circular training targets.

/// Default target radius in physical pixels (see `docs/poc/build.md` for the
/// DPI policy: the PoC is per-monitor-DPI aware and works in physical pixels).
pub const DEFAULT_TARGET_RADIUS: i32 = 42;

/// A rectangle in physical screen pixels. `right`/`bottom` are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn from_size(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self::new(x, y, x.saturating_add(width), y.saturating_add(height))
    }

    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub fn center(&self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }
}

/// A circular interactive target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Circle {
    pub x: i32,
    pub y: i32,
    pub radius: i32,
}

impl Circle {
    pub const fn new(x: i32, y: i32, radius: i32) -> Self {
        Self { x, y, radius }
    }

    /// Inclusive hit test: a point exactly on the radius counts as a hit.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        if self.radius <= 0 {
            return false;
        }
        let dx = i64::from(x) - i64::from(self.x);
        let dy = i64::from(y) - i64::from(self.y);
        let r = i64::from(self.radius);
        dx * dx + dy * dy <= r * r
    }
}

/// A deterministic target layout for one work area.
///
/// Keeping the layout a pure function of the work area makes the PoC
/// verifiable: the probe can derive the same target centers, and the overlay
/// logs them for cross-checking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetLayout {
    pub work_area: Rect,
    pub targets: Vec<Circle>,
}

impl TargetLayout {
    pub fn for_work_area(work_area: Rect) -> Self {
        let (cx, cy) = work_area.center();
        // Shrink targets on very small work areas so they always fit.
        let fitting_radius = (work_area.width().min(work_area.height()) / 4).max(1);
        let radius = DEFAULT_TARGET_RADIUS.min(fitting_radius);
        // Two targets on a horizontal line; the offset grows with the work
        // area but stays away from the edges even on small windows.
        let offset = (work_area.width() / 8).clamp(
            radius + 24,
            (work_area.width() / 2 - radius).max(radius + 24),
        );
        let mut targets = vec![
            Circle::new(cx.saturating_sub(offset), cy, radius),
            Circle::new(cx.saturating_add(offset), cy, radius),
        ];
        // Guard against degenerate work areas by clamping inside the bounds.
        for target in &mut targets {
            target.x = target.x.clamp(
                work_area.left + radius,
                (work_area.right - radius).max(work_area.left + radius),
            );
            target.y = target.y.clamp(
                work_area.top + radius,
                (work_area.bottom - radius).max(work_area.top + radius),
            );
        }
        Self { work_area, targets }
    }

    /// Returns the index of the target containing the point, if any.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<usize> {
        self.targets.iter().position(|target| target.contains(x, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> TargetLayout {
        TargetLayout::for_work_area(Rect::from_size(0, 0, 1920, 1080))
    }

    #[test]
    fn rect_basics() {
        let rect = Rect::new(10, 20, 110, 220);
        assert_eq!(rect.width(), 100);
        assert_eq!(rect.height(), 200);
        assert!(rect.contains(10, 20));
        assert!(rect.contains(109, 219));
        assert!(!rect.contains(110, 219));
        assert!(!rect.contains(109, 220));
        assert_eq!(rect.center(), (60, 120));
    }

    #[test]
    fn circle_hit_test_is_inclusive_at_radius() {
        let circle = Circle::new(100, 100, 10);
        assert!(circle.contains(100, 100));
        assert!(circle.contains(110, 100));
        assert!(circle.contains(100, 90));
        assert!(!circle.contains(111, 100));
        assert!(!circle.contains(100, 111));
        // Corner of the bounding box is outside the circle.
        assert!(!circle.contains(108, 108));
    }

    #[test]
    fn circle_rejects_non_positive_radius() {
        assert!(!Circle::new(5, 5, 0).contains(5, 5));
        assert!(!Circle::new(5, 5, -3).contains(5, 5));
    }

    #[test]
    fn layout_targets_stay_inside_work_area() {
        let layout = layout();
        assert_eq!(layout.targets.len(), 2);
        for target in &layout.targets {
            assert!(layout.work_area.contains(target.x, target.y));
            assert!(target.x - target.radius >= layout.work_area.left);
            assert!(target.x + target.radius <= layout.work_area.right);
            assert!(target.y - target.radius >= layout.work_area.top);
            assert!(target.y + target.radius <= layout.work_area.bottom);
        }
        assert_ne!(layout.targets[0], layout.targets[1]);
    }

    #[test]
    fn layout_hit_test_selects_target_and_rejects_gaps() {
        let layout = layout();
        let first = layout.targets[0];
        let second = layout.targets[1];
        assert_eq!(layout.hit_test(first.x, first.y), Some(0));
        assert_eq!(layout.hit_test(second.x, second.y), Some(1));
        assert_eq!(
            layout.hit_test(first.x + first.radius - 1, first.y),
            Some(0)
        );
        // Between the two targets there is no interactive content.
        let gap_x = (first.x + second.x) / 2;
        assert_eq!(layout.hit_test(gap_x, first.y), None);
        // Outside the work area is never interactive.
        assert_eq!(layout.hit_test(-10, -10), None);
    }

    #[test]
    fn layout_is_deterministic_for_the_same_work_area() {
        assert_eq!(layout(), layout());
    }

    #[test]
    fn tiny_work_area_does_not_panic_or_overflow() {
        let layout = TargetLayout::for_work_area(Rect::from_size(0, 0, 40, 30));
        assert_eq!(layout.targets.len(), 2);
        assert!(layout
            .work_area
            .contains(layout.targets[0].x, layout.targets[0].y));
    }
}

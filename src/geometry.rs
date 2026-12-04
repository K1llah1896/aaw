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

#[cfg(test)]
mod tests {
    use super::*;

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
}

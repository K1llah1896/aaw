//! Target placement inside the work area.
//!
//! Positions come from a small in-crate PCG generator instead of a dependency:
//! the sequence is reproducible from a seed, which is what unit tests need, and
//! the dependency list stays as the README describes.

use crate::geometry::{Circle, Rect};

/// Attempts to land far enough from the previous position before accepting the
/// last candidate. A slightly repeated position is better than a stalled run.
const SEPARATION_ATTEMPTS: u32 = 16;

/// A small PCG32 generator (the `pcg32` output permutation over a 64-bit state).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pcg32 {
    state: u64,
    increment: u64,
}

impl Pcg32 {
    pub fn new(seed: u64) -> Self {
        let mut generator = Self {
            state: 0,
            // The increment must be odd; the constant is the reference stream.
            increment: (0xda3e_39cb_94b9_5bdb_u64 << 1) | 1,
        };
        generator.next_u32();
        generator.state = generator.state.wrapping_add(seed);
        generator.next_u32();
        generator
    }

    pub fn next_u32(&mut self) -> u32 {
        let previous = self.state;
        self.state = previous
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(self.increment);
        let xorshifted = (((previous >> 18) ^ previous) >> 27) as u32;
        let rotation = (previous >> 59) as u32;
        xorshifted.rotate_right(rotation)
    }

    /// Uniform value in `low..=high`; the range is assumed to be non-empty.
    pub fn next_in_range(&mut self, low: i32, high: i32) -> i32 {
        let span = i64::from(high) - i64::from(low) + 1;
        debug_assert!(span > 0);
        let offset = (self.next_u32() as i64) % span;
        low + offset as i32
    }
}

/// Chooses the position of each new target.
#[derive(Clone, Debug)]
pub struct Placement {
    work_area: Rect,
    radius: i32,
    generator: Pcg32,
    last: Option<(i32, i32)>,
}

impl Placement {
    pub fn new(work_area: Rect, radius: i32, seed: u64) -> Self {
        Self {
            work_area,
            radius: radius.max(1),
            generator: Pcg32::new(seed),
            last: None,
        }
    }

    pub fn work_area(&self) -> Rect {
        self.work_area
    }

    pub fn radius(&self) -> i32 {
        self.radius
    }

    /// The next target: fully inside the work area (which already excludes the
    /// taskbar) and, when the area is large enough, at least one target
    /// diameter away from the previous position.
    pub fn next_target(&mut self) -> Circle {
        let min_x = self.work_area.left + self.radius;
        let max_x = (self.work_area.right - self.radius).max(min_x);
        let min_y = self.work_area.top + self.radius;
        let max_y = (self.work_area.bottom - self.radius).max(min_y);

        let mut candidate = (min_x, min_y);
        for _ in 0..SEPARATION_ATTEMPTS {
            candidate = (
                self.generator.next_in_range(min_x, max_x),
                self.generator.next_in_range(min_y, max_y),
            );
            if let Some((last_x, last_y)) = self.last {
                let dx = i64::from(candidate.0) - i64::from(last_x);
                let dy = i64::from(candidate.1) - i64::from(last_y);
                let separation = i64::from(self.radius) * 2;
                if dx * dx + dy * dy >= separation * separation {
                    break;
                }
            } else {
                break;
            }
        }
        self.last = Some(candidate);
        Circle::new(candidate.0, candidate.1, self.radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work_area() -> Rect {
        Rect::from_size(0, 0, 2560, 1032)
    }

    #[test]
    fn a_fixed_seed_reproduces_the_same_sequence() {
        let mut first = Placement::new(work_area(), 42, 0x1234_5678);
        let mut second = Placement::new(work_area(), 42, 0x1234_5678);
        for _ in 0..8 {
            assert_eq!(first.next_target(), second.next_target());
        }
    }

    #[test]
    fn different_seeds_produce_different_positions() {
        let mut first = Placement::new(work_area(), 42, 1);
        let mut second = Placement::new(work_area(), 42, 2);
        let positions: Vec<_> = (0..8)
            .map(|_| (first.next_target(), second.next_target()))
            .collect();
        assert!(positions.iter().any(|(a, b)| a != b));
    }

    #[test]
    fn every_position_is_entirely_inside_the_work_area() {
        let area = work_area();
        let mut placement = Placement::new(area, 42, 7);
        for _ in 0..64 {
            let target = placement.next_target();
            assert!(target.x - target.radius >= area.left);
            assert!(target.x + target.radius <= area.right);
            assert!(target.y - target.radius >= area.top);
            assert!(target.y + target.radius <= area.bottom);
        }
    }

    #[test]
    fn consecutive_positions_keep_their_separation() {
        let mut placement = Placement::new(work_area(), 42, 99);
        let mut previous = placement.next_target();
        for _ in 0..64 {
            let target = placement.next_target();
            assert_ne!(target, previous, "a hit must not leave the target in place");
            let dx = i64::from(target.x) - i64::from(previous.x);
            let dy = i64::from(target.y) - i64::from(previous.y);
            let separation = i64::from(42) * 2;
            assert!(
                dx * dx + dy * dy >= separation * separation,
                "positions {previous:?} and {target:?} are too close"
            );
            previous = target;
        }
    }

    #[test]
    fn a_tiny_work_area_clamps_instead_of_panicking() {
        // The area is smaller than one target, so every position collapses onto
        // the clamp bound: unusable training, but no panic and no stray
        // coordinates outside the requested bounds.
        let area = Rect::from_size(0, 0, 40, 30);
        let mut placement = Placement::new(area, 42, 3);
        for _ in 0..8 {
            let target = placement.next_target();
            assert_eq!((target.x, target.y), (42, 42));
        }
    }
}

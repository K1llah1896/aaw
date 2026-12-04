//! Target size and placement inside the work area.
//!
//! A target's size and the distance between successive targets come from the
//! training scale, so a sensitivity profile changes the geometry the same way it
//! changes the game's. Positions come from a small in-crate PCG generator instead
//! of a dependency: the sequence is reproducible from a seed, which is what unit
//! tests need, and the dependency list stays as the README describes.

use crate::geometry::{Circle, Rect};

/// Attempts to land far enough from the previous position before accepting the
/// last candidate. A slightly repeated position is better than a stalled run.
const SEPARATION_ATTEMPTS: u32 = 16;

/// Smallest radius a target may have, in physical pixels. An extreme profile can
/// ask for less than a visible target; clamping keeps it clickable.
pub const MIN_TARGET_RADIUS: i32 = 6;

/// Which bound limited the target radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadiusLimit {
    /// The requested radius was below [`MIN_TARGET_RADIUS`].
    Minimum,
    /// The requested radius exceeded one sixth of the work-area height.
    Maximum,
}

impl RadiusLimit {
    /// Stable name used in the event log.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Minimum => "minimum",
            Self::Maximum => "maximum",
        }
    }
}

/// The radius and separation one session trains with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetGeometry {
    /// Target radius in physical pixels.
    pub radius: i32,
    /// Minimum distance between the centres of successive targets.
    pub separation: i32,
    /// Set when a bound clamped the radius the scale asked for.
    pub limited: Option<RadiusLimit>,
}

impl TargetGeometry {
    /// The event for a clamp, or `None` when the scale was used as asked.
    pub fn limit_event(&self, pixels_per_degree: f64) -> Option<String> {
        self.limited.map(|limit| {
            format!(
                "scale_limited reason={} pixels_per_degree={pixels_per_degree:.2} radius={}",
                limit.name(),
                self.radius
            )
        })
    }
}

/// Convert the mode's angular target size into pixels for one scale.
///
/// The radius is clamped to `[MIN_TARGET_RADIUS, work_area.height / 6]`: below
/// the minimum a target stops being clickable, and above a sixth of the height
/// it stops being a target. The separation is one diameter, so targets never
/// touch even when the scale makes them large.
pub fn target_geometry(
    target_degrees: f64,
    pixels_per_degree: f64,
    work_area: Rect,
) -> TargetGeometry {
    let requested = target_degrees * pixels_per_degree;
    let requested = if requested.is_finite() {
        requested.round()
    } else {
        0.0
    };
    let maximum = (work_area.height() / 6).max(MIN_TARGET_RADIUS);
    let (radius, limited) = if requested < f64::from(MIN_TARGET_RADIUS) {
        (MIN_TARGET_RADIUS, Some(RadiusLimit::Minimum))
    } else if requested > f64::from(maximum) {
        (maximum, Some(RadiusLimit::Maximum))
    } else {
        (requested as i32, None)
    };
    TargetGeometry {
        radius,
        separation: radius * 2,
        limited,
    }
}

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
    geometry: TargetGeometry,
    generator: Pcg32,
    last: Option<(i32, i32)>,
}

impl Placement {
    pub fn new(work_area: Rect, geometry: TargetGeometry, seed: u64) -> Self {
        let geometry = TargetGeometry {
            radius: geometry.radius.max(1),
            separation: geometry.separation.max(1),
            limited: geometry.limited,
        };
        Self {
            work_area,
            geometry,
            generator: Pcg32::new(seed),
            last: None,
        }
    }

    /// Move to a new work area, keeping the generator so the sequence of
    /// positions stays the same kind of sequence. The previous position is
    /// forgotten: it belongs to a rectangle that no longer applies, so holding
    /// the next target away from it would only bias the first placement.
    pub fn retarget(&mut self, work_area: Rect, geometry: TargetGeometry) {
        self.work_area = work_area;
        self.geometry = TargetGeometry {
            radius: geometry.radius.max(1),
            separation: geometry.separation.max(1),
            limited: geometry.limited,
        };
        self.last = None;
    }

    pub fn work_area(&self) -> Rect {
        self.work_area
    }

    pub fn radius(&self) -> i32 {
        self.geometry.radius
    }

    pub fn geometry(&self) -> TargetGeometry {
        self.geometry
    }

    /// The next target: fully inside the work area (which already excludes the
    /// taskbar) and, when the area is large enough, at least
    /// [`TargetGeometry::separation`] away from the previous position.
    pub fn next_target(&mut self) -> Circle {
        let radius = self.geometry.radius;
        let min_x = self.work_area.left + radius;
        let max_x = (self.work_area.right - radius).max(min_x);
        let min_y = self.work_area.top + radius;
        let max_y = (self.work_area.bottom - radius).max(min_y);

        let mut candidate = (min_x, min_y);
        for _ in 0..SEPARATION_ATTEMPTS {
            candidate = (
                self.generator.next_in_range(min_x, max_x),
                self.generator.next_in_range(min_y, max_y),
            );
            if let Some((last_x, last_y)) = self.last {
                let dx = i64::from(candidate.0) - i64::from(last_x);
                let dy = i64::from(candidate.1) - i64::from(last_y);
                let separation = i64::from(self.geometry.separation);
                if dx * dx + dy * dy >= separation * separation {
                    break;
                }
            } else {
                break;
            }
        }
        self.last = Some(candidate);
        Circle::new(candidate.0, candidate.1, radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sensitivity::DEFAULT_PIXELS_PER_DEGREE;

    #[test]
    fn a_retargeted_placement_stays_inside_the_new_area() {
        let mut placement = Placement::new(work_area(), default_geometry(), 7);
        assert!(work_area().contains(placement.next_target().x, placement.next_target().y));
        // A monitor to the left of the primary has a negative origin, which is
        // the case a naive `from_size(0, 0, …)` would get wrong.
        let secondary = Rect::new(-1920, 0, 0, 1080);
        let geometry = target_geometry(0.6, DEFAULT_PIXELS_PER_DEGREE, secondary);
        placement.retarget(secondary, geometry);
        assert_eq!(placement.work_area(), secondary);
        for _ in 0..8 {
            let target = placement.next_target();
            assert!(
                secondary.contains(target.x, target.y),
                "target ({}, {}) escaped {}",
                target.x,
                target.y,
                "the secondary work area"
            );
        }
    }

    /// Classic's 0.6° at the default scale: the pre-profile 42 px radius.
    fn default_geometry() -> TargetGeometry {
        target_geometry(0.6, DEFAULT_PIXELS_PER_DEGREE, work_area())
    }

    fn work_area() -> Rect {
        Rect::from_size(0, 0, 2560, 1032)
    }

    #[test]
    fn the_default_scale_keeps_the_original_radius() {
        let geometry = default_geometry();
        assert_eq!(geometry.radius, 42);
        assert_eq!(geometry.separation, 84);
        assert_eq!(geometry.limited, None);
    }

    #[test]
    fn a_higher_pixels_per_degree_enlarges_the_radius_and_separation() {
        let area = work_area();
        let small = target_geometry(0.6, 45.454_545, area);
        let large = target_geometry(0.6, DEFAULT_PIXELS_PER_DEGREE, area);
        assert_eq!(small.radius, 27);
        assert_eq!(large.radius, 42);
        assert!(large.separation > small.separation);
        assert_eq!(small.limited, None);
        assert_eq!(large.limited, None);
    }

    #[test]
    fn an_extreme_profile_is_clamped_to_the_work_area() {
        let area = work_area();
        let huge = target_geometry(0.6, 10_000.0, area);
        assert_eq!(huge.radius, area.height() / 6);
        assert_eq!(huge.limited, Some(RadiusLimit::Maximum));
        assert!(huge
            .limit_event(10_000.0)
            .expect("a clamp is logged")
            .contains("scale_limited reason=maximum pixels_per_degree=10000.00 radius=172"));

        let tiny = target_geometry(0.6, 0.001, area);
        assert_eq!(tiny.radius, MIN_TARGET_RADIUS);
        assert_eq!(tiny.limited, Some(RadiusLimit::Minimum));

        // A work area too short for any radius still yields a usable target.
        let squeezed = target_geometry(0.6, 10_000.0, Rect::from_size(0, 0, 400, 10));
        assert_eq!(squeezed.radius, MIN_TARGET_RADIUS);
    }

    #[test]
    fn a_nonsense_scale_does_not_produce_a_nonsense_radius() {
        for pixels_per_degree in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -70.0] {
            let geometry = target_geometry(0.6, pixels_per_degree, work_area());
            assert_eq!(geometry.radius, MIN_TARGET_RADIUS);
            assert!(geometry.limited.is_some());
        }
    }

    #[test]
    fn a_scaled_target_still_lies_inside_the_work_area() {
        let area = work_area();
        let geometry = target_geometry(0.6, DEFAULT_PIXELS_PER_DEGREE, area);
        let mut placement = Placement::new(area, geometry, 5);
        for _ in 0..64 {
            let target = placement.next_target();
            assert_eq!(target.radius, geometry.radius);
            assert!(target.x - target.radius >= area.left);
            assert!(target.x + target.radius <= area.right);
            assert!(target.y - target.radius >= area.top);
            assert!(target.y + target.radius <= area.bottom);
        }
    }

    #[test]
    fn a_fixed_seed_reproduces_the_same_sequence() {
        let mut first = Placement::new(work_area(), default_geometry(), 0x1234_5678);
        let mut second = Placement::new(work_area(), default_geometry(), 0x1234_5678);
        for _ in 0..8 {
            assert_eq!(first.next_target(), second.next_target());
        }
    }

    #[test]
    fn different_seeds_produce_different_positions() {
        let mut first = Placement::new(work_area(), default_geometry(), 1);
        let mut second = Placement::new(work_area(), default_geometry(), 2);
        let positions: Vec<_> = (0..8)
            .map(|_| (first.next_target(), second.next_target()))
            .collect();
        assert!(positions.iter().any(|(a, b)| a != b));
    }

    #[test]
    fn every_position_is_entirely_inside_the_work_area() {
        let area = work_area();
        let mut placement = Placement::new(area, default_geometry(), 7);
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
        let geometry = default_geometry();
        let mut placement = Placement::new(work_area(), geometry, 99);
        let mut previous = placement.next_target();
        for _ in 0..64 {
            let target = placement.next_target();
            assert_ne!(target, previous, "a hit must not leave the target in place");
            let dx = i64::from(target.x) - i64::from(previous.x);
            let dy = i64::from(target.y) - i64::from(previous.y);
            let separation = i64::from(geometry.separation);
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
        let mut placement = Placement::new(area, default_geometry(), 3);
        let radius = placement.radius();
        assert!(radius > 40 || radius > 30, "the area really is too small");
        for _ in 0..8 {
            let target = placement.next_target();
            assert_eq!((target.x, target.y), (radius, radius));
        }
    }
}

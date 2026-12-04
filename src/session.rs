//! Classic training session: state machine, timings, and metrics.
//!
//! All arithmetic here is platform-neutral and driven by explicit monotonic
//! timestamps in milliseconds, so pause/resume and duration behaviour are
//! unit-tested on Linux CI while the Windows layer only translates messages
//! into these calls.

use crate::geometry::{Circle, Rect};
use crate::mode::{AttemptAccounting, Mode};
use crate::placement::{target_geometry, Placement, TargetGeometry};
use crate::sensitivity::Scale;

/// Where a session is in its lifecycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No session is running.
    Idle,
    /// A session is running and the overlay is capturing input.
    Capturing,
    /// A session is running but paused: targets stay visible, input is released.
    Paused,
}

/// What one click produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// The click landed on the target.
    Hit,
    /// The click landed outside the target and the mode records misses.
    Miss,
    /// The mode does not account for pointer attempts, so the click is ignored.
    Unaccounted,
}

/// The metrics of one finished session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionResult {
    /// Stable mode identifier, also stored with the result.
    pub mode: &'static str,
    pub hits: u64,
    pub misses: u64,
    /// `hits / (hits + misses)`; `None` when the session recorded no attempts.
    pub accuracy: Option<f32>,
    /// Mean interval from target presentation to hit; `None` without hits.
    pub mean_reaction_ms: Option<u64>,
    /// Capturing time only: paused periods are excluded.
    pub duration_ms: u64,
    /// Desktop pixels per degree the session trained at; `None` results from
    /// earlier builds stored this as nothing.
    pub pixels_per_degree: f64,
    /// Set when a bound clamped the target the scale asked for.
    pub scale_limited: bool,
}

impl SessionResult {
    /// A session with neither hits nor misses carries no information worth
    /// storing.
    pub fn is_empty(&self) -> bool {
        self.hits == 0 && self.misses == 0
    }
}

/// The values the overlay HUD displays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudValues {
    pub hits: u64,
    pub accuracy: Option<f32>,
    pub elapsed_ms: u64,
    /// Physical cm for a full turn; `None` when no profile is active.
    pub cm_per_360: Option<f64>,
    pub paused: bool,
}

/// A running (or idle) Classic session.
#[derive(Clone, Debug)]
pub struct Session {
    mode: Mode,
    /// Fixed for the session's whole life: the HUD, the stored row and the
    /// layout must all describe the same geometry.
    scale: Scale,
    placement: Placement,
    phase: Phase,
    target: Option<Circle>,
    hits: u64,
    misses: u64,
    reaction_total_ms: u64,
    reaction_samples: u64,
    /// Capturing time accumulated by finished stretches.
    accumulated_ms: u64,
    /// Start of the current capturing stretch.
    stretch_start_ms: Option<u64>,
    /// When the current target was presented.
    target_shown_ms: u64,
}

impl Session {
    /// Start a session at one scale. The scale is resolved once, here, so it
    /// cannot change under a running session.
    pub fn new(mode: Mode, scale: Scale, work_area: Rect, seed: u64) -> Self {
        let geometry = target_geometry(mode.target_degrees, scale.pixels_per_degree, work_area);
        Self {
            placement: Placement::new(work_area, geometry, seed),
            mode,
            scale,
            phase: Phase::Idle,
            target: None,
            hits: 0,
            misses: 0,
            reaction_total_ms: 0,
            reaction_samples: 0,
            accumulated_ms: 0,
            stretch_start_ms: None,
            target_shown_ms: 0,
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// The scale this session trains at.
    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// The radius and separation the scale produced.
    pub fn geometry(&self) -> TargetGeometry {
        self.placement.geometry()
    }

    /// Target radius in physical pixels.
    pub fn radius(&self) -> i32 {
        self.placement.radius()
    }

    pub fn target(&self) -> Option<Circle> {
        self.target
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    /// Capturing duration so far; paused stretches do not count.
    pub fn elapsed_ms(&self, now_ms: u64) -> u64 {
        self.accumulated_ms
            + self
                .stretch_start_ms
                .map(|start| now_ms.saturating_sub(start))
                .unwrap_or(0)
    }

    pub fn hud(&self, now_ms: u64) -> HudValues {
        HudValues {
            hits: self.hits,
            accuracy: self.accuracy(),
            elapsed_ms: self.elapsed_ms(now_ms),
            cm_per_360: self.scale.cm_per_360,
            paused: self.phase == Phase::Paused,
        }
    }

    fn accuracy(&self) -> Option<f32> {
        let attempts = self.hits + self.misses;
        if attempts == 0 {
            return None;
        }
        Some(self.hits as f32 / attempts as f32)
    }

    /// Record that the overlay became visible. Ends any session that was still
    /// running and starts a new one, returning the ended session's result.
    pub fn show(&mut self, now_ms: u64) -> Option<SessionResult> {
        let ended = self.hide(now_ms);
        self.hits = 0;
        self.misses = 0;
        self.reaction_total_ms = 0;
        self.reaction_samples = 0;
        self.accumulated_ms = 0;
        self.stretch_start_ms = Some(now_ms);
        self.phase = Phase::Capturing;
        self.present_target(now_ms);
        ended
    }

    /// Record that the overlay became hidden. The session ends and its result
    /// is returned; `None` when no session was running.
    pub fn hide(&mut self, now_ms: u64) -> Option<SessionResult> {
        if self.phase == Phase::Idle {
            return None;
        }
        if self.phase == Phase::Capturing {
            self.accumulated_ms = self.elapsed_ms(now_ms);
        }
        self.phase = Phase::Idle;
        self.stretch_start_ms = None;
        self.target = None;
        Some(self.result(now_ms))
    }

    /// Freeze the clock. Only a capturing session can be paused.
    pub fn pause(&mut self, now_ms: u64) -> bool {
        if self.phase != Phase::Capturing {
            return false;
        }
        self.accumulated_ms = self.elapsed_ms(now_ms);
        self.stretch_start_ms = None;
        self.phase = Phase::Paused;
        true
    }

    /// Restart the clock with a freshly presented target, so the paused stretch
    /// is excluded from both the duration and the reaction interval.
    pub fn resume(&mut self, now_ms: u64) -> bool {
        if self.phase != Phase::Paused {
            return false;
        }
        self.stretch_start_ms = Some(now_ms);
        self.phase = Phase::Capturing;
        self.present_target(now_ms);
        true
    }

    /// Account for one captured click.
    pub fn click(&mut self, now_ms: u64, x: i32, y: i32) -> Attempt {
        if self.phase != Phase::Capturing {
            return Attempt::Unaccounted;
        }
        let Some(target) = self.target else {
            return Attempt::Unaccounted;
        };
        let on_target = target.contains(x, y);
        match (self.mode.accounting, on_target) {
            (AttemptAccounting::None, _) => Attempt::Unaccounted,
            (AttemptAccounting::Pointer { .. }, true) => {
                self.hits += 1;
                self.reaction_total_ms += now_ms.saturating_sub(self.target_shown_ms);
                self.reaction_samples += 1;
                self.present_target(now_ms);
                Attempt::Hit
            }
            (AttemptAccounting::Pointer { record_misses }, false) => {
                if record_misses {
                    self.misses += 1;
                    Attempt::Miss
                } else {
                    Attempt::Unaccounted
                }
            }
        }
    }

    /// Snapshot the metrics without ending the session.
    pub fn result(&self, now_ms: u64) -> SessionResult {
        SessionResult {
            mode: self.mode.name,
            hits: self.hits,
            misses: self.misses,
            accuracy: self.accuracy(),
            mean_reaction_ms: self.reaction_total_ms.checked_div(self.reaction_samples),
            duration_ms: self.elapsed_ms(now_ms),
            pixels_per_degree: self.scale.pixels_per_degree,
            scale_limited: self.geometry().limited.is_some(),
        }
    }

    /// Move the session to a new work area without ending it.
    ///
    /// Only valid while the scale is unchanged — the caller ends the session
    /// when the effective scale differs, so no row mixes two geometries. The
    /// counters, the duration and the pause state carry over, and a running
    /// session presents its next target inside the new area.
    pub fn retarget(&mut self, now_ms: u64, work_area: Rect) {
        let geometry = target_geometry(
            self.mode.target_degrees,
            self.scale.pixels_per_degree,
            work_area,
        );
        self.placement.retarget(work_area, geometry);
        if self.phase == Phase::Capturing {
            self.present_target(now_ms);
        } else {
            self.target = None;
        }
    }

    fn present_target(&mut self, now_ms: u64) {
        self.target = Some(self.placement.next_target());
        self.target_shown_ms = now_ms;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn work_area() -> Rect {
        Rect::from_size(0, 0, 2560, 1032)
    }

    fn session() -> Session {
        Session::new(Mode::classic(), Scale::default_scale(), work_area(), 42)
    }

    #[test]
    fn show_starts_a_session_with_a_target_inside_the_work_area() {
        let mut session = session();
        assert_eq!(session.phase(), Phase::Idle);
        assert_eq!(session.show(1_000), None);
        assert_eq!(session.phase(), Phase::Capturing);
        let target = session.target().expect("a session shows a target");
        assert!(work_area().contains(target.x, target.y));
        assert_eq!(session.elapsed_ms(1_000), 0);
        assert_eq!(session.elapsed_ms(2_500), 1_500);
    }

    #[test]
    fn hide_ends_the_session_and_returns_its_metrics() {
        let mut session = session();
        session.show(0);
        let target = session.target().unwrap();
        assert_eq!(session.click(400, target.x, target.y), Attempt::Hit);
        let result = session.hide(2_000).expect("a running session ends");
        assert_eq!(result.hits, 1);
        assert_eq!(result.misses, 0);
        assert_eq!(result.accuracy, Some(1.0));
        assert_eq!(result.duration_ms, 2_000);
        assert_eq!(session.phase(), Phase::Idle);
        assert_eq!(session.target(), None);
        assert_eq!(session.hide(3_000), None, "idle sessions do not end twice");
    }

    #[test]
    fn pause_excludes_the_paused_period_from_the_duration() {
        let mut session = session();
        session.show(0);
        assert!(session.pause(1_000));
        assert_eq!(session.elapsed_ms(1_000), 1_000);
        assert_eq!(session.elapsed_ms(9_000), 1_000, "paused time does not run");
        assert!(session.resume(9_000));
        assert_eq!(session.elapsed_ms(10_500), 2_500);
        let result = session.hide(10_500).expect("running session ends");
        assert_eq!(result.duration_ms, 2_500);
    }

    #[test]
    fn show_during_a_paused_and_hidden_session_ends_it_and_starts_a_new_one() {
        let mut session = session();
        session.show(0);
        session.pause(500);
        let ended = session.hide(1_000).expect("the paused session ends");
        assert_eq!(ended.duration_ms, 500);
        assert!(ended.is_empty());
        session.show(2_000);
        assert_eq!(session.phase(), Phase::Capturing);
        assert_eq!(session.hits(), 0);
        assert_eq!(session.misses(), 0);
        assert_eq!(session.elapsed_ms(2_000), 0);
    }

    #[test]
    fn clicks_on_and_off_the_target_are_accounted_separately() {
        let mut session = session();
        session.show(0);
        let target = session.target().unwrap();
        assert_eq!(session.click(100, target.x, target.y), Attempt::Hit);
        assert_eq!(session.hits(), 1);
        assert_eq!(
            session.click(200, target.x + target.radius + 40, target.y),
            Attempt::Miss
        );
        assert_eq!(session.misses(), 1);
        let result = session.hide(1_000).unwrap();
        assert_eq!(result.hits, 1);
        assert_eq!(result.misses, 1);
        assert_eq!(result.accuracy, Some(0.5));
    }

    #[test]
    fn a_hit_presents_the_next_target_somewhere_else() {
        let mut session = session();
        session.show(0);
        let first = session.target().unwrap();
        session.click(100, first.x, first.y);
        let second = session.target().expect("a hit presents a new target");
        assert_ne!(first, second);
    }

    #[test]
    fn reaction_time_is_measured_from_target_presentation() {
        let mut session = session();
        session.show(1_000);
        let target = session.target().unwrap();
        session.click(1_250, target.x, target.y);
        let target = session.target().unwrap();
        session.click(1_650, target.x, target.y);
        let result = session.hide(2_000).unwrap();
        // 250 ms from the first presentation, 400 ms from the second.
        assert_eq!(result.mean_reaction_ms, Some(325));
    }

    #[test]
    fn accuracy_is_undefined_without_attempts() {
        let mut session = session();
        session.show(0);
        let result = session.hide(1_000).unwrap();
        assert_eq!(result.accuracy, None);
        assert_eq!(result.mean_reaction_ms, None);
        assert!(result.is_empty());
    }

    #[test]
    fn accuracy_uses_hits_over_hits_plus_misses() {
        let mut session = session();
        session.show(0);
        for step in 0..3 {
            let target = session.target().unwrap();
            session.click(100 + step, target.x, target.y);
        }
        // Targets stay inset by their radius, so the work-area corner is always
        // outside the current target.
        session.click(200, work_area().left + 1, work_area().top + 1);
        let result = session.hide(300).unwrap();
        assert_eq!((result.hits, result.misses), (3, 1));
        assert_eq!(result.accuracy, Some(0.75));
    }

    #[test]
    fn a_mode_without_pointer_attempts_records_neither_hits_nor_misses() {
        let mut session = Session::new(
            Mode::synthetic_without_pointer_attempts(),
            Scale::default_scale(),
            work_area(),
            42,
        );
        session.show(0);
        let target = session.target().unwrap();
        assert_eq!(session.click(100, target.x, target.y), Attempt::Unaccounted);
        assert_eq!(
            session.click(200, work_area().left + 1, work_area().top + 1),
            Attempt::Unaccounted
        );
        let result = session.hide(300).unwrap();
        assert_eq!((result.hits, result.misses), (0, 0));
        assert_eq!(result.accuracy, None);
    }

    #[test]
    fn a_paused_session_ignores_clicks() {
        let mut session = session();
        session.show(0);
        let target = session.target().unwrap();
        session.pause(100);
        assert_eq!(session.click(200, target.x, target.y), Attempt::Unaccounted);
        assert_eq!(session.hits(), 0);
    }

    #[test]
    fn pausing_twice_changes_nothing() {
        let mut session = session();
        session.show(0);
        assert!(session.pause(100));
        assert!(!session.pause(200), "already paused");
        assert!(session.resume(300));
        assert!(!session.resume(400), "already capturing");
        // 100 ms capturing, 200 ms paused, then 200 ms capturing.
        assert_eq!(session.elapsed_ms(500), 300);
    }

    #[test]
    fn hud_reflects_session_state() {
        let mode = Mode::classic();
        let mut session = Session::new(
            mode,
            Scale::default_scale(),
            Rect::from_size(0, 0, 1000, 800),
            7,
        );
        session.show(1_000);
        let target = session.target().expect("a target is presented on show");
        session.click(1_100, target.x, target.y);
        session.click(1_180, 0, 0);
        session.pause(1_300);
        let hud = session.hud(2_500);
        assert_eq!(hud.hits, 1);
        assert_eq!(hud.accuracy, Some(0.5));
        // Paused time is excluded from the elapsed capturing duration.
        assert_eq!(hud.elapsed_ms, 300);
        assert!(hud.paused);
        assert_eq!(hud.cm_per_360, None, "no profile means no cm/360° line");
    }

    fn profile_scale(cm_per_360: f64, dpi: f64) -> Scale {
        use crate::sensitivity::SensitivityProfile;
        SensitivityProfile {
            dpi: Some(dpi),
            cm_per_360: Some(cm_per_360),
            ..SensitivityProfile::default()
        }
        .resolve()
        .expect("a direct profile resolves")
    }

    #[test]
    fn a_session_reports_the_scale_it_was_created_with() {
        let scale = profile_scale(26.0, 1600.0);
        let mut session = Session::new(Mode::classic(), scale, work_area(), 11);
        assert_eq!(session.scale(), scale);
        session.show(0);
        let result = session.hide(1_000).unwrap();
        assert_eq!(result.pixels_per_degree, scale.pixels_per_degree);
        assert!(!result.scale_limited);
    }

    #[test]
    fn the_hud_reports_cm_per_360_only_when_a_profile_is_active() {
        let scale = profile_scale(26.0, 1600.0);
        let mut session = Session::new(Mode::classic(), scale, work_area(), 11);
        session.show(0);
        let hud = session.hud(500);
        assert_eq!(hud.cm_per_360, Some(26.0));
    }

    #[test]
    fn retargeting_moves_the_target_and_keeps_the_counters() {
        let mut session = session();
        session.show(100);
        let target = session.target().expect("a shown session has a target");
        session.click(200, target.x, target.y);
        assert_eq!(session.hits(), 1);

        // A monitor to the left of the primary: negative origin, different size.
        let secondary = Rect::new(-1920, 0, 0, 1080);
        session.retarget(300, secondary);
        assert_eq!(session.phase(), Phase::Capturing, "the session carries on");
        assert_eq!(session.hits(), 1, "the counters survive the move");
        let moved = session
            .target()
            .expect("a running session still has a target");
        assert!(
            secondary.contains(moved.x, moved.y),
            "the target moved to the new work area"
        );
    }

    #[test]
    fn retargeting_a_hidden_session_presents_no_target() {
        let mut session = session();
        session.retarget(300, Rect::new(-1920, 0, 0, 1080));
        assert_eq!(session.phase(), Phase::Idle);
        assert!(
            session.target().is_none(),
            "nothing is painted while hidden"
        );
    }

    #[test]
    fn hit_geometry_follows_the_scaled_radius() {
        // 60 cm/360° at 1600 DPI is 104.9 px/degree, so Classic's 0.6° target
        // becomes 63 px wide instead of the default 42 px: a click 50 px from
        // the centre is a hit at this scale and a miss at the default one.
        let scale = profile_scale(60.0, 1600.0);
        let mut scaled = Session::new(Mode::classic(), scale, work_area(), 3);
        let mut default = Session::new(Mode::classic(), Scale::default_scale(), work_area(), 3);
        assert_eq!(default.radius(), 42);
        assert_eq!(scaled.radius(), 63);
        assert!(scaled.radius() > default.radius());
        scaled.show(0);
        default.show(0);
        let target = scaled.target().unwrap();
        let offset = 50;
        assert_eq!(scaled.click(100, target.x + offset, target.y), Attempt::Hit);
        let target = default.target().unwrap();
        assert_eq!(
            default.click(100, target.x + offset, target.y),
            Attempt::Miss
        );
    }

    #[test]
    fn an_extreme_profile_sets_the_clamp_flag_and_keeps_training_usable() {
        let scale = profile_scale(0.5, 3200.0);
        let mut session = Session::new(Mode::classic(), scale, work_area(), 5);
        assert_eq!(session.radius(), MIN_TEST_RADIUS);
        assert!(session.geometry().limited.is_some());
        session.show(0);
        let result = session.hide(1_000).unwrap();
        assert!(result.scale_limited);
    }

    /// Mirrors `MIN_TARGET_RADIUS` so the assertion names the bound it checks.
    const MIN_TEST_RADIUS: i32 = crate::placement::MIN_TARGET_RADIUS;
}

//! Sensitivity profiles and the training scale they resolve to.
//!
//! A game turns pointer counts into view rotation at a rate the profile
//! describes: `degrees = counts * game_sensitivity * yaw`. The desktop pointer
//! moves one pixel per count, so declaring that one pixel spans
//! `game_sensitivity * yaw` degrees makes the desktop geometry represent the
//! game's angular geometry exactly. The derived `pixels_per_degree` is therefore
//! the whole of the training scale, and DPI never enters it: DPI is physical and
//! only matters when reporting cm/360°.
//!
//! Nothing here touches the pointer. The scale changes what is drawn, never how
//! the mouse behaves.

/// Pixels per degree used when no profile is active. With `0.6°` targets this
/// reproduces the pre-profile 42 px radius, so an unconfigured install trains
/// exactly as it did before.
pub const DEFAULT_PIXELS_PER_DEGREE: f64 = 70.0;

/// One inch in centimetres, for the cm/360° conversion.
const CM_PER_INCH: f64 = 2.54;

/// Degrees in a full horizontal turn.
const DEGREES_PER_TURN: f64 = 360.0;

/// A parameter a profile can be missing or can supply unusably.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parameter {
    /// Mouse counts per inch.
    Dpi,
    /// The in-game sensitivity value.
    GameSensitivity,
    /// Degrees per count at sensitivity 1 for the configured game.
    Yaw,
    /// Horizontal field of view.
    Fov,
    /// Explicit physical cm for a full turn.
    CmPer360,
    /// Aim-down-sights sensitivity multiplier.
    AdsMultiplier,
    /// The name of the active profile.
    Active,
}

impl Parameter {
    /// Stable name used in the configuration file and the event log.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dpi => "dpi",
            Self::GameSensitivity => "game_sensitivity",
            Self::Yaw => "yaw",
            Self::Fov => "fov",
            Self::CmPer360 => "cm_per_360",
            Self::AdsMultiplier => "ads_multiplier",
            Self::Active => "active",
        }
    }
}

/// Why a profile could not be turned into a scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileProblem {
    /// A parameter the conversion needs is absent.
    Missing(Parameter),
    /// A parameter is present but cannot be used.
    Unusable(Parameter),
}

impl ProfileProblem {
    /// The diagnosable event for this problem.
    pub fn event(self) -> String {
        match self {
            Self::Missing(parameter) => format!(
                "profile_inactive reason=missing parameter={}",
                parameter.name()
            ),
            Self::Unusable(parameter) => format!(
                "profile_inactive reason=unusable parameter={}",
                parameter.name()
            ),
        }
    }
}

/// A user-supplied sensitivity profile, as read from configuration.
///
/// Every field is optional so a partial profile can name the one parameter it
/// is missing instead of silently borrowing a default.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SensitivityProfile {
    pub dpi: Option<f64>,
    pub game_sensitivity: Option<f64>,
    pub yaw: Option<f64>,
    pub fov: Option<f64>,
    pub cm_per_360: Option<f64>,
    pub ads_multiplier: Option<f64>,
}

/// The training scale a session runs at, plus the values reported to the user.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    /// Desktop pixels per degree of game view: the one number the layout uses.
    pub pixels_per_degree: f64,
    /// Physical hand travel for a full turn; `None` without a profile.
    pub cm_per_360: Option<f64>,
    /// The profile's field of view, reported only.
    pub fov: Option<f64>,
    /// cm/360° in the profile's aim-down-sights state.
    pub scoped_cm_per_360: Option<f64>,
}

impl Scale {
    /// The scale used when no profile is active.
    pub const fn default_scale() -> Self {
        Self {
            pixels_per_degree: DEFAULT_PIXELS_PER_DEGREE,
            cm_per_360: None,
            fov: None,
            scoped_cm_per_360: None,
        }
    }

    /// The same scale, corrected for a monitor's DPI.
    ///
    /// Pointer movement is reported by Windows in physical pixels, and at
    /// 144 DPI one count covers 1.5 of them, so a profile's pixels-per-degree
    /// is a reference-DPI figure. cm/360° is a property of the profile and does
    /// not change: the correction is about how desktop pixels are counted, not
    /// about the user's sensitivity.
    pub fn at_dpi(&self, dpi: u32) -> Self {
        Self {
            pixels_per_degree: crate::display::effective_pixels_per_degree(
                self.pixels_per_degree,
                dpi,
            ),
            ..*self
        }
    }

    /// How much of the game's view the work area spans.
    pub fn screen_degrees(&self, work_area_width: i32) -> f64 {
        f64::from(work_area_width.max(0)) / self.pixels_per_degree
    }

    /// The fraction of the profile's field of view the work area covers.
    pub fn view_fraction(&self, work_area_width: i32) -> Option<f64> {
        let fov = self.fov?;
        Some(self.screen_degrees(work_area_width) / fov)
    }

    /// The diagnosable event for an active profile.
    pub fn active_event(&self, name: &str, work_area_width: i32) -> String {
        let cm_per_360 = self
            .cm_per_360
            .map(|value| format!("{value:.1}"))
            .unwrap_or_else(|| "none".to_string());
        let view_fraction = self
            .view_fraction(work_area_width)
            .map(|value| format!("{value:.2}"))
            .unwrap_or_else(|| "none".to_string());
        format!(
            "profile_active name={name} cm_per_360={cm_per_360} pixels_per_degree={:.2} screen_degrees={:.1} view_fraction={view_fraction}",
            self.pixels_per_degree,
            self.screen_degrees(work_area_width)
        )
    }
}

impl SensitivityProfile {
    /// Turn the profile into a training scale, naming the parameter that stops
    /// it. Never guesses a value for a missing or unusable one.
    ///
    /// An explicit cm/360° wins over the DPI/sensitivity/yaw derivation, which
    /// is how a user whose game is not covered enters a figure they already
    /// know.
    pub fn resolve(&self) -> Result<Scale, ProfileProblem> {
        let fov = match self.fov {
            None => None,
            Some(value) => Some(positive(value, Parameter::Fov, 180.0)?),
        };
        let ads_multiplier = match self.ads_multiplier {
            None => None,
            Some(value) => Some(positive(value, Parameter::AdsMultiplier, f64::INFINITY)?),
        };
        let dpi = required(self.dpi, Parameter::Dpi)
            .and_then(|value| positive(value, Parameter::Dpi, f64::INFINITY))?;

        let (cm_per_360, pixels_per_degree) = match self.cm_per_360 {
            Some(value) => {
                let cm = positive(value, Parameter::CmPer360, f64::INFINITY)?;
                // counts_per_360 = cm / 2.54 * dpi, and one count is one pixel.
                let pixels_per_degree = cm * dpi / (CM_PER_INCH * DEGREES_PER_TURN);
                (cm, pixels_per_degree)
            }
            None => {
                let sensitivity = required(self.game_sensitivity, Parameter::GameSensitivity)
                    .and_then(|value| positive(value, Parameter::GameSensitivity, f64::INFINITY))?;
                let yaw = required(self.yaw, Parameter::Yaw)
                    .and_then(|value| positive(value, Parameter::Yaw, f64::INFINITY))?;
                let degrees_per_count = sensitivity * yaw;
                let pixels_per_degree = 1.0 / degrees_per_count;
                let counts_per_360 = DEGREES_PER_TURN / degrees_per_count;
                let cm_per_360 = counts_per_360 / dpi * CM_PER_INCH;
                (cm_per_360, pixels_per_degree)
            }
        };

        let scoped_cm_per_360 = ads_multiplier.map(|multiplier| cm_per_360 * multiplier);
        Ok(Scale {
            pixels_per_degree,
            cm_per_360: Some(cm_per_360),
            fov,
            scoped_cm_per_360,
        })
    }
}

fn required(value: Option<f64>, parameter: Parameter) -> Result<f64, ProfileProblem> {
    value.ok_or(ProfileProblem::Missing(parameter))
}

/// Reject values that cannot describe a physical scale instead of clamping them:
/// any clamp would be a guess presented as the user's own number.
fn positive(value: f64, parameter: Parameter, upper_bound: f64) -> Result<f64, ProfileProblem> {
    if value.is_finite() && value > 0.0 && value < upper_bound {
        Ok(value)
    } else {
        Err(ProfileProblem::Unusable(parameter))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete() -> SensitivityProfile {
        SensitivityProfile {
            dpi: Some(1600.0),
            game_sensitivity: Some(1.0),
            yaw: Some(0.022),
            fov: Some(106.26),
            ..SensitivityProfile::default()
        }
    }

    #[test]
    fn a_complete_profile_resolves_to_a_scale() {
        let scale = complete().resolve().expect("a complete profile resolves");
        assert!((scale.pixels_per_degree - 45.454_545).abs() < 1e-4);
        let cm = scale.cm_per_360.expect("a profile reports cm/360");
        assert!((cm - 25.976).abs() < 1e-2, "got {cm}");
        assert_eq!(scale.fov, Some(106.26));
        assert!((scale.screen_degrees(2560) - 56.32).abs() < 0.05);
        assert!((scale.view_fraction(2560).unwrap() - 0.53).abs() < 0.01);
    }

    #[test]
    fn dpi_does_not_change_the_scale_but_changes_cm_per_360() {
        let mut doubled = complete();
        doubled.dpi = Some(3200.0);
        let base = complete().resolve().unwrap();
        let other = doubled.resolve().unwrap();
        assert!((base.pixels_per_degree - other.pixels_per_degree).abs() < 1e-9);
        let base_cm = base.cm_per_360.unwrap();
        let other_cm = other.cm_per_360.unwrap();
        assert!(
            (base_cm / other_cm - 2.0).abs() < 1e-9,
            "halving DPI halves cm/360"
        );
    }

    #[test]
    fn an_explicit_cm_per_360_overrides_the_derivation() {
        let direct = SensitivityProfile {
            dpi: Some(1600.0),
            cm_per_360: Some(30.0),
            game_sensitivity: Some(99.0),
            yaw: Some(99.0),
            ..SensitivityProfile::default()
        };
        let scale = direct.resolve().expect("a direct figure resolves");
        assert_eq!(scale.cm_per_360, Some(30.0));
        let expected = 30.0 * 1600.0 / (CM_PER_INCH * DEGREES_PER_TURN);
        assert!((scale.pixels_per_degree - expected).abs() < 1e-9);
        // The bogus sensitivity/yaw did not leak into the result.
        assert!((scale.pixels_per_degree - 1.0 / (99.0 * 99.0)).abs() > 1.0);
    }

    #[test]
    fn a_scale_is_corrected_for_the_monitor_dpi() {
        let scale = Scale {
            pixels_per_degree: 70.0,
            cm_per_360: Some(26.0),
            fov: Some(103.0),
            scoped_cm_per_360: None,
        };
        let scaled = scale.at_dpi(144);
        assert!((scaled.pixels_per_degree - 105.0).abs() < 1e-9);
        // The profile's own numbers are not DPI-dependent: cm/360° is hand
        // travel, not a pixel count.
        assert_eq!(scaled.cm_per_360, Some(26.0));
        assert_eq!(scaled.fov, Some(103.0));
        assert!((scale.at_dpi(96).pixels_per_degree - 70.0).abs() < 1e-9);
    }

    #[test]
    fn an_ads_multiplier_scales_only_the_reported_scoped_value() {
        let mut scoped = complete();
        scoped.ads_multiplier = Some(0.8);
        let base = complete().resolve().unwrap();
        let other = scoped.resolve().unwrap();
        assert_eq!(other.pixels_per_degree, base.pixels_per_degree);
        assert_eq!(other.cm_per_360, base.cm_per_360);
        let scoped_cm = other
            .scoped_cm_per_360
            .expect("the scoped value is reported");
        let unscoped = other.cm_per_360.unwrap();
        assert!((scoped_cm - unscoped * 0.8).abs() < 1e-9);
        assert!(base.scoped_cm_per_360.is_none());
    }

    #[test]
    fn a_missing_parameter_is_named() {
        let mut profile = complete();
        profile.yaw = None;
        assert_eq!(
            profile.resolve().unwrap_err(),
            ProfileProblem::Missing(Parameter::Yaw)
        );
        profile = complete();
        profile.dpi = None;
        assert_eq!(
            profile.resolve().unwrap_err(),
            ProfileProblem::Missing(Parameter::Dpi)
        );
        profile = complete();
        profile.game_sensitivity = None;
        assert_eq!(
            profile.resolve().unwrap_err(),
            ProfileProblem::Missing(Parameter::GameSensitivity)
        );
        // A direct profile still needs the DPI that makes cm/360° a scale.
        assert_eq!(
            SensitivityProfile {
                cm_per_360: Some(30.0),
                ..SensitivityProfile::default()
            }
            .resolve()
            .unwrap_err(),
            ProfileProblem::Missing(Parameter::Dpi)
        );
    }

    #[test]
    fn unusable_values_are_named_and_never_clamped() {
        let cases = [
            (
                Parameter::Yaw,
                SensitivityProfile {
                    yaw: Some(0.0),
                    ..complete()
                },
            ),
            (
                Parameter::Dpi,
                SensitivityProfile {
                    dpi: Some(-1600.0),
                    ..complete()
                },
            ),
            (
                Parameter::GameSensitivity,
                SensitivityProfile {
                    game_sensitivity: Some(0.0),
                    ..complete()
                },
            ),
            (
                Parameter::Fov,
                SensitivityProfile {
                    fov: Some(f64::NAN),
                    ..complete()
                },
            ),
            (
                Parameter::Fov,
                SensitivityProfile {
                    fov: Some(200.0),
                    ..complete()
                },
            ),
            (
                Parameter::CmPer360,
                SensitivityProfile {
                    cm_per_360: Some(-1.0),
                    ..complete()
                },
            ),
            (
                Parameter::AdsMultiplier,
                SensitivityProfile {
                    ads_multiplier: Some(0.0),
                    ..complete()
                },
            ),
        ];
        for (parameter, profile) in cases {
            assert_eq!(
                profile.resolve().unwrap_err(),
                ProfileProblem::Unusable(parameter),
                "expected {parameter:?} to be rejected"
            );
        }
    }

    #[test]
    fn the_field_of_view_is_optional_and_reported_when_present() {
        let mut profile = complete();
        profile.fov = None;
        let scale = profile.resolve().expect("FOV is not needed for the scale");
        assert_eq!(scale.fov, None);
        assert!(scale.view_fraction(2560).is_none());
    }

    #[test]
    fn events_name_the_problem_and_the_active_profile() {
        assert_eq!(
            ProfileProblem::Missing(Parameter::Yaw).event(),
            "profile_inactive reason=missing parameter=yaw"
        );
        assert_eq!(
            ProfileProblem::Unusable(Parameter::Fov).event(),
            "profile_inactive reason=unusable parameter=fov"
        );
        let scale = complete().resolve().unwrap();
        assert_eq!(
            scale.active_event("cs2", 2560),
            "profile_active name=cs2 cm_per_360=26.0 pixels_per_degree=45.45 screen_degrees=56.3 view_fraction=0.53"
        );
    }

    #[test]
    fn the_default_scale_reports_no_profile() {
        let scale = Scale::default_scale();
        assert_eq!(scale.pixels_per_degree, DEFAULT_PIXELS_PER_DEGREE);
        assert_eq!(scale.cm_per_360, None);
        assert_eq!(scale.fov, None);
        assert_eq!(scale.scoped_cm_per_360, None);
    }
}

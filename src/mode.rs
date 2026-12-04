//! Training modes and the attempt accounting each one declares.
//!
//! A mode owns how clicks turn into records. Classic records a hit for a click
//! on the target and a miss for a click anywhere else; a future mode that does
//! not use pointer attempts records neither. The session reads the rule from the
//! mode instead of hardcoding one accounting model for every mode.

/// How a mode turns pointer input into attempt records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttemptAccounting {
    /// Clicks count. `record_misses` decides whether a click outside the target
    /// is recorded as a miss or dropped.
    Pointer { record_misses: bool },
    /// The mode does not use pointer attempts at all.
    None,
}

/// A training mode descriptor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
    /// Stable identifier used in logs and stored sessions.
    pub name: &'static str,
    pub accounting: AttemptAccounting,
    /// Angular size of the target, in degrees of game view. The training scale
    /// turns it into pixels, so the target subtends the same angle whatever the
    /// player's sensitivity.
    pub target_degrees: f64,
}

impl Mode {
    /// Classic: one static target, hits and misses recorded.
    pub const fn classic() -> Self {
        Self {
            name: "classic",
            accounting: AttemptAccounting::Pointer {
                record_misses: true,
            },
            target_degrees: 0.6,
        }
    }

    /// A mode without pointer attempts, used to prove the session reads the
    /// accounting rule from the mode instead of assuming Classic's.
    #[cfg(test)]
    pub const fn synthetic_without_pointer_attempts() -> Self {
        Self {
            name: "synthetic",
            accounting: AttemptAccounting::None,
            target_degrees: 0.6,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_records_pointer_attempts_including_misses() {
        let mode = Mode::classic();
        assert_eq!(mode.name, "classic");
        assert_eq!(
            mode.accounting,
            AttemptAccounting::Pointer {
                record_misses: true
            }
        );
        assert!(mode.target_degrees > 0.0);
    }
}

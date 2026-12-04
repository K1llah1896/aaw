# Spec Delta

## MODIFIED Requirements

### Requirement: A training scale maps desktop distance to game angle
The system SHALL derive a training scale that expresses how much desktop
distance corresponds to a given angular movement under the active profile, and
SHALL apply that one scale consistently to target size and target placement,
corrected by the DPI of the monitor the overlay occupies.

#### Scenario: Scale applied to targets
- **WHEN** a session runs with an active profile
- **THEN** target size and the spacing between successive targets both follow the profile's scale rather than a fixed default

#### Scenario: Scale stays trainable
- **WHEN** the derived scale would place a target partly outside the work area, or make the target larger than the work area
- **THEN** the layout keeps the target entirely inside the work area and records that the scale was limited

#### Scenario: Default scale when no profile is active
- **WHEN** no profile is active
- **THEN** target size and spacing match the system's default and the reported scale is the default one

#### Scenario: No pointer gain is changed
- **WHEN** any profile is active
- **THEN** the pointer the user aims with remains the system pointer and its movement is never transformed, accelerated, or replaced

#### Scenario: Scale corrected for monitor DPI
- **WHEN** the overlay occupies a monitor whose DPI differs from the reference 96
- **THEN** the physical size applied to targets is corrected by that DPI while the profile-level value and the reported cm/360° stay unchanged

#### Scenario: Profile-level and effective scale are distinguishable
- **WHEN** a session starts on a scaled monitor
- **THEN** the reported scale names both the profile-level value and the DPI-corrected value actually applied

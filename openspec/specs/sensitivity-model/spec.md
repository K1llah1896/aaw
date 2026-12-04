# sensitivity-model Specification

## Purpose
Describes a user's mouse and game sensitivity as data, and turns it into the one
number the trainer needs: the scale at which a scene on the desktop represents
the angular movement of the configured game.

## Requirements

### Requirement: A sensitivity profile describes mouse and game scale
The system SHALL accept a sensitivity profile made of the mouse DPI, the
in-game sensitivity value, the yaw rate that converts pointer counts to degrees
for the configured game, the horizontal field of view, and an optional
aim-down-sights multiplier, and SHALL treat every parameter as user-supplied
data rather than a value it derives silently.

#### Scenario: Complete profile
- **WHEN** a profile supplies DPI, in-game sensitivity and yaw
- **THEN** the profile is usable for training and its scale is derived from those three, with the field of view reported when the profile also supplies one

#### Scenario: Profile omitted
- **WHEN** no sensitivity profile is configured
- **THEN** the system trains at its default scale and reports that no profile is active

#### Scenario: Partial profile
- **WHEN** a profile omits a parameter its chosen conversion needs, being DPI with in-game sensitivity and yaw, or DPI with an explicit cm/360° value
- **THEN** the system reports which parameter is missing, trains at the default scale, and does not substitute a guessed value

#### Scenario: Unusable value
- **WHEN** a profile parameter is not a usable number, or is zero or negative where a positive value is required
- **THEN** the system reports the parameter as unusable and trains at the default scale

### Requirement: cm per 360 degrees is derived and comparable
The system SHALL derive the physical hand distance needed for a full horizontal
360° turn from the profile, SHALL report it in centimetres, and SHALL treat it
as the comparable scale between profiles.

#### Scenario: Derived from DPI, sensitivity and yaw
- **WHEN** DPI, in-game sensitivity and yaw are known
- **THEN** the reported cm/360° follows from them without further user input

#### Scenario: Supplied directly
- **WHEN** the user supplies cm/360° explicitly
- **THEN** that value is used as the profile's scale and the derivation is not applied

#### Scenario: Ads multiplier scales the turn
- **WHEN** the profile declares an aim-down-sights multiplier
- **THEN** the reported cm/360° for that aiming state reflects the multiplier and the unscoped value remains available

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

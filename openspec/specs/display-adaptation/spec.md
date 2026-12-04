# display-adaptation Specification

## Purpose
Places the training overlay on the monitor the user is working on, derives its
work area and training geometry from that monitor, and keeps both correct when
the display layout or scaling changes at runtime.

## Requirements

### Requirement: Overlay occupies the monitor the user is working on
The system SHALL place the overlay on the monitor of the foreground window at the
moment the overlay is shown, rather than always on the primary monitor.

#### Scenario: Shown over a window on a secondary monitor
- **WHEN** the foreground window lies on a non-primary monitor and the user shows the overlay
- **THEN** the overlay covers that monitor's work area and leaves the other monitors alone

#### Scenario: No foreground window to follow
- **WHEN** the overlay is shown while there is no ordinary foreground window
- **THEN** the overlay falls back to the monitor under the pointer, and to the primary monitor if that also fails

#### Scenario: Primary monitor is still a normal case
- **WHEN** the foreground window lies on the primary monitor
- **THEN** the overlay behaves as it does on any other monitor

### Requirement: Overlay covers exactly one monitor work area
The system SHALL size and position the overlay to the work area reported for the
monitor it occupies, in physical pixels, so that it never covers a taskbar, never
extends onto another monitor, and works for monitors at negative coordinates.

#### Scenario: Monitor to the left of the primary
- **WHEN** the target monitor lies at a negative horizontal offset
- **THEN** the overlay appears on it with its own work area rather than at an offset of zero

#### Scenario: Monitor with a taskbar
- **WHEN** the target monitor reserves part of itself for a taskbar
- **THEN** no part of the overlay covers the reserved region

#### Scenario: Monitors of different sizes
- **WHEN** the target monitor is smaller than another monitor on the desk
- **THEN** the overlay is sized to the target monitor and the larger monitor is unaffected

### Requirement: Training geometry follows the monitor DPI
The system SHALL correct the training scale by the target monitor's DPI so that a
target of a given angular size keeps that angular size on monitors with different
scaling factors.

#### Scenario: Same profile on a scaled monitor
- **WHEN** a session runs on a monitor whose DPI differs from 96
- **THEN** the target's physical size is corrected by that DPI while the reported cm/360° value stays the profile's

#### Scenario: DPI is reported with the scale
- **WHEN** a session starts
- **THEN** the log names the monitor, its DPI, and both the profile-level and the DPI-corrected scale

### Requirement: Display changes are absorbed while resident
The system SHALL re-read the monitor layout when a display is added, removed,
resized, rotated, or rescaled while the application is resident, and SHALL rebuild
the overlay for the monitor it now belongs to instead of continuing with stale
geometry.

#### Scenario: Resolution or layout change
- **WHEN** the system reports a display change while the application is resident
- **THEN** the overlay's work area, window and drawing surfaces are rebuilt and the change is recorded

#### Scenario: Scaling change on the occupied monitor
- **WHEN** the scaling factor of the monitor the overlay occupies changes
- **THEN** the overlay rebuilds at the new size and the training geometry uses the new DPI

#### Scenario: Monitor removal
- **WHEN** the monitor the overlay occupies is removed
- **THEN** the overlay moves to a monitor that still exists instead of staying at an off-screen position

### Requirement: Retargeting keeps training usable
The system SHALL keep the overlay usable across a retarget: a running session
survives when the effective scale is unchanged, and is ended and recorded when the
effective scale changes, so no stored session mixes two scales.

#### Scenario: Moving between monitors of equal DPI
- **WHEN** the overlay retargets to a monitor with the same effective scale while a session is running
- **THEN** the session continues with its counters and a target placed inside the new work area

#### Scenario: Moving to a monitor with different DPI
- **WHEN** the overlay retargets to a monitor whose effective scale differs while a session is running
- **THEN** the running session ends and is stored, and a new session starts on the new monitor

#### Scenario: Retarget while hidden
- **WHEN** the overlay is hidden and the monitor under the user's attention changes
- **THEN** no work happens until the overlay is shown again, and the show uses the monitor current at that moment

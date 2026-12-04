# Spec Delta

## MODIFIED Requirements

### Requirement: One target is presented inside the screen work area
The system SHALL present exactly one Classic target at a time, entirely inside
the work area of the monitor the overlay occupies and clear of that monitor's
taskbar, and SHALL derive its size and its distance from the previous target from
the active training scale.

#### Scenario: Target shown at session start
- **WHEN** a session starts
- **THEN** one target is visible and lies entirely inside the work area

#### Scenario: Taskbar stays clear
- **WHEN** a target is presented or replaced
- **THEN** no part of it overlaps the taskbar

#### Scenario: Size follows the active scale
- **WHEN** a session runs with an active sensitivity profile
- **THEN** the target radius follows that profile's training scale rather than the default radius

#### Scenario: Scale limited by the work area
- **WHEN** the active scale would make the target larger than the work area or leave no room for a replacement target
- **THEN** the target still lies entirely inside the work area and the layout records that the scale was limited

#### Scenario: Target stays on the occupied monitor
- **WHEN** the overlay occupies a non-primary monitor
- **THEN** the target is presented inside that monitor's work area and never on another monitor

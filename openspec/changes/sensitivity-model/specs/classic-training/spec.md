# Spec Delta

## MODIFIED Requirements

### Requirement: One target is presented inside the screen work area
The system SHALL present exactly one Classic target at a time, entirely inside
the screen work area and clear of the taskbar, and SHALL derive its size and its
distance from the previous target from the active training scale.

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

### Requirement: The overlay shows current session state
The system SHALL show a compact overlay HUD with the session's hit count,
accuracy, elapsed capturing duration, the active profile's cm/360° where a
profile is active, and paused indication, without opening a separate training
window.

#### Scenario: HUD during a running session
- **WHEN** a session is running
- **THEN** the HUD shows its hit count, accuracy, and elapsed capturing duration

#### Scenario: HUD reports the training scale
- **WHEN** a session runs with an active sensitivity profile
- **THEN** the HUD shows that profile's cm/360° alongside the session metrics

#### Scenario: HUD without a profile
- **WHEN** a session runs with no sensitivity profile configured
- **THEN** the HUD shows the session metrics without a cm/360° value

#### Scenario: HUD while paused
- **WHEN** the user pauses a session
- **THEN** the HUD indicates the paused state while the targets remain visible but not interactive

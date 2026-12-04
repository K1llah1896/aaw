# classic-training Specification

## Purpose
Defines a Classic training session over the desktop overlay: when a session runs, how the target is presented and replaced, how hits and misses are accounted per training mode, and what metrics and on-screen state the user sees.

## Requirements

### Requirement: Showing the overlay starts a training session
The system SHALL start a Classic session when the overlay becomes visible and SHALL end the session when the overlay becomes hidden.

#### Scenario: Show overlay with no session running
- **WHEN** the user shows the overlay while no session is running
- **THEN** a new session starts and its capturing duration begins accumulating

#### Scenario: Hide overlay during a session
- **WHEN** the user hides the overlay while a session is running
- **THEN** the session ends and its result is finalized

#### Scenario: Show overlay during a paused session
- **WHEN** the user shows the overlay while a session is paused and hidden
- **THEN** the paused session ends and a new session starts

### Requirement: Session duration counts only capturing time
The system SHALL accumulate session duration only while the overlay is capturing input, and SHALL exclude paused periods from that duration.

#### Scenario: Pause freezes the duration
- **WHEN** the user pauses a running session
- **THEN** the recorded duration stops increasing until the session resumes

#### Scenario: Result excludes paused periods
- **WHEN** a session is paused for a period and later resumed before it ends
- **THEN** its resolved duration excludes the paused period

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

### Requirement: A hit replaces the target at a new position
The system SHALL, after each hit, present the next target at a different position inside the work area rather than leaving it where the previous target was hit.

#### Scenario: Target moves after a hit
- **WHEN** the user hits the current target
- **THEN** a new target appears at a different position inside the work area

#### Scenario: Replacement stays inside the work area
- **WHEN** the target is replaced after a hit
- **THEN** the new target lies entirely inside the work area

### Requirement: Attempt accounting follows the active training mode
The system SHALL derive a session's hit and miss records from the accounting rules declared by its training mode, and SHALL NOT apply one accounting rule to every mode.

#### Scenario: Classic records hits and misses
- **WHEN** a session runs in Classic
- **THEN** a capturing click inside the target is recorded as a hit, and a capturing click outside the target is recorded as a miss

#### Scenario: A mode without pointer attempts records neither
- **WHEN** the active mode declares that it does not use pointer attempts
- **THEN** the session records no hits and no misses

### Requirement: A session result reports its metrics
The system SHALL report, for each finalized session, the hit count, miss count, accuracy, mean reaction time, and capturing duration, where accuracy is the hit count divided by the sum of hits and misses.

#### Scenario: Accuracy derived from hits and misses
- **WHEN** a session ends having recorded hits and misses
- **THEN** its accuracy equals the hit count divided by the sum of hits and misses

#### Scenario: Accuracy without attempts
- **WHEN** a session ends having recorded neither hits nor misses
- **THEN** its accuracy is reported as undefined rather than as zero or full

#### Scenario: Reaction time per target
- **WHEN** the user hits a target
- **THEN** the interval from that target's presentation to that hit is recorded as a reaction time

#### Scenario: No composite score
- **WHEN** a session result is reported
- **THEN** it reports the individual metrics and no weighted or composite score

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

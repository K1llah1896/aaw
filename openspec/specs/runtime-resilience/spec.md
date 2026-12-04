# runtime-resilience Specification

## Purpose
Keep a long-running resident overlay alive and predictable: contain its own
failures, say so when a safety net is missing, bound its diagnostics, and stay
inside resource budgets that are measured rather than assumed.

## Requirements

### Requirement: A failure inside the overlay does not end the resident run

The system SHALL contain an unwinding failure raised while handling a window
message, SHALL record it in the event log, and SHALL continue to answer
messages afterwards with its state still usable.

#### Scenario: Drawing fails during a session
- **WHEN** an unwinding failure occurs while the overlay is handling a message during a session
- **THEN** the process stays alive, the failure is recorded in the event log, and a later shortcut still changes the overlay state

#### Scenario: Failure while the state is held
- **WHEN** an unwinding failure occurs while the overlay state is exclusively held
- **THEN** later messages still read and change that state rather than being dropped

#### Scenario: Session is finalized after a contained failure
- **WHEN** the user ends the run after a contained failure
- **THEN** the session is ended and stored exactly as it would be without the failure

### Requirement: A degraded pause protection is reported

The system SHALL detect that it can no longer observe foreground changes and
SHALL tell the user, instead of continuing with the pause-on-focus-loss
protection silently absent.

#### Scenario: Foreground watch cannot be installed
- **WHEN** the foreground watch fails to install at startup
- **THEN** the failure is recorded in the event log, the user is told that pause-on-focus-loss is unavailable, and the shortcuts and tray controls still work

#### Scenario: Foreground watch is released at exit
- **WHEN** the application exits
- **THEN** the foreground watch is released and the release is recorded in the event log

### Requirement: Diagnostics stay within a size budget

The system SHALL keep its event log within a fixed size budget while the process runs, SHALL retain at most one previous log file, and SHALL NOT lose the line that triggered a rotation.

#### Scenario: A long run crosses the budget
- **WHEN** the event log grows past its budget during a run
- **THEN** the current file is rotated to a single previous file, a new current file is started, the rotation is recorded, and the triggering line is still written

#### Scenario: The previous run survives a restart
- **WHEN** the application starts with an oversized log from a previous run
- **THEN** that log is kept as the previous file and the new run starts a fresh current file

#### Scenario: Rotation is impossible
- **WHEN** the log cannot be rotated because the file is held elsewhere
- **THEN** writing continues, the failure to rotate is recorded once, and no lines are dropped

### Requirement: Repeated training does not accumulate GUI resources

The system SHALL release every graphics and window resource a session allocates, so that repeated show and hide cycles return the process to its baseline resource counts.

#### Scenario: Ten cycles leave the counts unchanged
- **WHEN** the overlay is shown and hidden ten times, training in each cycle
- **THEN** the process's GDI and USER object counts differ from the pre-cycle counts by no more than a small fixed tolerance

#### Scenario: Hiding releases the blurred backdrop
- **WHEN** the overlay is hidden after capturing with the backdrop blur enabled
- **THEN** the memory held for the blurred backdrop is released

### Requirement: An idle overlay consumes no measurable processor time

The system SHALL perform no periodic work while it is hidden and idle, so that residency itself costs no measurable processor time.

#### Scenario: Idle residency
- **WHEN** the overlay has been hidden and idle for several seconds
- **THEN** the processor time accumulated by the process over that interval stays below a small fixed budget

### Requirement: Boundary clicks are accounted exactly once

The system SHALL account every click inside the occupied work area exactly once and SHALL NOT account a click outside it.

#### Scenario: Click on the outermost work-area pixel
- **WHEN** a capturing click lands on the last pixel row or column of the occupied work area
- **THEN** it is recorded once, as a hit or a miss

#### Scenario: Click one pixel outside the work area
- **WHEN** a capturing click lands one pixel outside the occupied work area
- **THEN** it is neither recorded as a hit nor as a miss

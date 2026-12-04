# Spec Delta

## MODIFIED Requirements

### Requirement: Completed sessions are stored locally
The system SHALL persist each kept session's mode, start time, hit count, miss
count, accuracy, mean reaction time, capturing duration, the training scale it
was produced at, and the DPI of the monitor it was trained on in a local SQLite
database.

#### Scenario: Session stored on completion
- **WHEN** a session is finalized and kept
- **THEN** one record with its metrics, its training scale and its monitor DPI is added to the local database

#### Scenario: Store records its schema version
- **WHEN** the local database is created
- **THEN** it records a schema version so later changes can tell stored data apart

#### Scenario: Session without a sensitivity profile
- **WHEN** a session is stored that ran with no sensitivity profile
- **THEN** its row records the default scale rather than an absent or invented value

#### Scenario: Session trained on a scaled monitor
- **WHEN** a session is stored that ran on a monitor whose DPI differs from the reference
- **THEN** its row records both the DPI-corrected scale and the DPI, so the row can be compared with one trained at the reference DPI

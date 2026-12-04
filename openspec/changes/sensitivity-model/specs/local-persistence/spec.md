# Spec Delta

## MODIFIED Requirements

### Requirement: Completed sessions are stored locally
The system SHALL persist each kept session's mode, start time, hit count, miss
count, accuracy, mean reaction time, capturing duration, and the training scale
it was produced at in a local SQLite database.

#### Scenario: Session stored on completion
- **WHEN** a session is finalized and kept
- **THEN** one record with its metrics and its training scale is added to the local database

#### Scenario: Store records its schema version
- **WHEN** the local database is created
- **THEN** it records a schema version so later changes can tell stored data apart

#### Scenario: Session without a sensitivity profile
- **WHEN** a session is stored that ran with no sensitivity profile
- **THEN** its row records the default scale rather than an absent or invented value

## ADDED Requirements

### Requirement: Stored results survive a schema change
The system SHALL keep results written by an earlier schema version readable
after it advances the schema, and SHALL NOT discard them.

#### Scenario: Database written by the previous version
- **WHEN** the application opens a database created before the stored session gained the training scale
- **THEN** it adds the new column, keeps every existing row, and reads those rows with an undefined scale instead of failing

#### Scenario: Database written by a newer version
- **WHEN** the application opens a database whose schema version is higher than it supports
- **THEN** it reports the mismatch as a diagnosable event and keeps training usable rather than altering the file

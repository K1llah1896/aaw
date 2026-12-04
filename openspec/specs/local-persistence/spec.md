# local-persistence Specification

## Purpose
Defines how the application keeps user preferences and completed training results on the local machine, including which sessions are worth keeping and what happens when local storage is unavailable.

## Requirements

### Requirement: Preferences are read from a local configuration file
The system SHALL read user preferences from a local configuration file in the user's application data directory and SHALL apply built-in defaults when that file or an individual value is missing or unusable.

#### Scenario: No configuration file
- **WHEN** the application starts and the configuration file does not exist
- **THEN** it runs with built-in defaults and does not fail to start

#### Scenario: Unusable value
- **WHEN** the configuration file contains a value the application cannot use
- **THEN** that preference falls back to its default and the remaining valid preferences still apply

#### Scenario: Backdrop blur preference
- **WHEN** the configuration disables the overlay backdrop blur
- **THEN** the overlay presents no blurred background while capturing

### Requirement: Completed sessions are stored locally
The system SHALL persist each kept session's mode, start time, hit count, miss count, accuracy, mean reaction time, and capturing duration in a local SQLite database.

#### Scenario: Session stored on completion
- **WHEN** a session is finalized and kept
- **THEN** one record with its metrics is added to the local database

#### Scenario: Store records its schema version
- **WHEN** the local database is created
- **THEN** it records a schema version so later changes can tell stored data apart

### Requirement: Sessions without attempts are not stored
The system SHALL discard a finalized session that recorded neither hits nor misses instead of persisting it.

#### Scenario: Empty session discarded
- **WHEN** a session is finalized with no hits and no misses
- **THEN** no record is added to the local database

### Requirement: Storage failure does not interrupt training
The system SHALL keep training usable when the local configuration or database cannot be read or written, and SHALL report the failure as a diagnosable event rather than a user-blocking stop.

#### Scenario: Database unavailable at session end
- **WHEN** a session ends but its result cannot be written to the local database
- **THEN** the session still ends normally and the failure is recorded as a diagnosable event

### Requirement: Training data stays on the local machine
The system SHALL keep training results and preferences on the local machine and SHALL NOT transmit them off the device.

#### Scenario: No transmission of training data
- **WHEN** a session runs or is stored
- **THEN** no training result, preference, or pointer data leaves the local machine

### Requirement: Preferences changed while running are persisted

The system SHALL write a preference that the user changes through the application to the local configuration file, so a later start uses the changed value, and SHALL keep the change in effect for the current run when the write fails.

#### Scenario: Changed preference survives a restart
- **WHEN** the user changes a preference through the application
- **THEN** the configuration file holds the new value and the next start applies it

#### Scenario: Unwritable configuration file
- **WHEN** the configuration file cannot be written
- **THEN** the change still applies for the current run, the failure is recorded as a diagnosable event, and training is not interrupted

#### Scenario: Writing preserves unrelated preferences
- **WHEN** the application writes one preference
- **THEN** preferences it does not manage and values it could not read are left as they were

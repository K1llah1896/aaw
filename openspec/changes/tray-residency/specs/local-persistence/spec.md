## ADDED Requirements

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

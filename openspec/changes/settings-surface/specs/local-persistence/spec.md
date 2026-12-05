# Spec Delta

## MODIFIED Requirements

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

#### Scenario: Sensitivity profiles written through the application
- **WHEN** the user saves the sensitivity profiles and the active selection from the settings window
- **THEN** the configuration file holds every saved profile with its fields, the active selection, and any key inside a profile that this build does not recognize

#### Scenario: Removed profile is gone from the file
- **WHEN** the user deletes a profile in the settings window and saves
- **THEN** the configuration file no longer holds that profile, while every profile the user kept is unchanged

#### Scenario: Refused change writes nothing
- **WHEN** the user attempts to save a change the application refuses as unusable
- **THEN** the configuration file is not written at all, including the values that were usable

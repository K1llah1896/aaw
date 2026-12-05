# Spec Delta

## Purpose

Defines the window in which a user changes the application's preferences — the
backdrop blur, the active sensitivity profile and the fields of every profile —
and how a saved change reaches the running overlay.

## ADDED Requirements

### Requirement: The settings window shows the preferences the file holds

The system SHALL present a settings window, opened from the tray icon, that
displays the currently stored backdrop blur setting and every sensitivity
profile the configuration file holds, together with which of them is active.

#### Scenario: Opened with a stored configuration
- **WHEN** the user opens the settings window and the configuration file holds two profiles with one active
- **THEN** both profiles are listed, the active one is marked as selected, its fields show the stored values, and the blur control shows the stored setting

#### Scenario: Opened without a configuration file
- **WHEN** the user opens the settings window and no configuration file exists
- **THEN** the window shows the built-in defaults: blur enabled, no profile, and an empty profile list

#### Scenario: Opened from a shortcut-free path
- **WHEN** the settings window is already open and the user chooses the settings entry again
- **THEN** the existing window comes to the front instead of a second window being created

### Requirement: Profiles can be created, renamed and deleted

The system SHALL let the user add a profile, change a profile's name, and delete
a profile from the settings window, and SHALL treat a profile name as the
profile's identity.

#### Scenario: New profile
- **WHEN** the user adds a profile with a name that is not in use
- **THEN** the profile appears in the list with empty fields and can be filled in before saving

#### Scenario: Rename keeps the profile
- **WHEN** the user changes the name of the selected profile to another unused name and saves
- **THEN** the profile is stored under the new name with the same values and the old name is gone from the file

#### Scenario: Name already in use
- **WHEN** the user names a profile the same as another stored profile
- **THEN** the window refuses the save, names the duplicate, and leaves the file unchanged

#### Scenario: Delete the active profile
- **WHEN** the user deletes the profile that is currently active and saves
- **THEN** the profile is removed from the file, no profile is active, and the next session trains at the default scale

#### Scenario: Delete the last profile
- **WHEN** the user deletes every profile and saves
- **THEN** the window still opens afterwards with an empty list rather than failing

### Requirement: Unusable input is refused, never coerced

The system SHALL refuse to save a profile whose field holds something other than
a usable number, SHALL name the offending profile and field in the window, and
SHALL NOT write any part of the refused change.

#### Scenario: Non-numeric field
- **WHEN** the user types `abc` into a profile field and saves
- **THEN** the window states which profile and field are unusable and the configuration file is unchanged

#### Scenario: Zero or negative value
- **WHEN** a profile field holds a value that is zero or negative where a positive number is required
- **THEN** the save is refused the same way as for a non-numeric field, rather than the value being clamped

#### Scenario: Empty field
- **WHEN** a profile field is left empty
- **THEN** that parameter counts as not supplied and the profile is saved without it, so a later resolution reports it as missing rather than unusable

#### Scenario: Empty name
- **WHEN** a profile's name is empty and the user saves
- **THEN** the save is refused and the window says a name is required

### Requirement: A saved change applies without a restart

The system SHALL apply a saved change to the running overlay immediately: the
blur takes effect on the next frame, and a session in progress ends and is
recorded when the training scale it was running at changes, so a later session
trains at the new scale.

#### Scenario: Blur changed while capturing
- **WHEN** the user saves the window with the blur switched off while a session is capturing
- **THEN** the blurred backdrop is removed from the next frame and training continues

#### Scenario: Scale changed while capturing
- **WHEN** the user saves a change that alters the scale of the active profile while a session is capturing
- **THEN** that session ends and is recorded with its metrics, and the next session uses the new scale and reports it

#### Scenario: Change that leaves the scale alone
- **WHEN** the user saves a change that does not alter the scale of the active profile while a session is capturing
- **THEN** the session keeps running with its counters intact

#### Scenario: Applied change is visible in the log
- **WHEN** a change is applied
- **THEN** a diagnosable event records the blur state, the active profile and the resolved scale

### Requirement: Closing the window discards unsaved edits

The system SHALL treat a closed window as a cancelled edit: only an explicit save
writes the configuration file.

#### Scenario: Edited then closed
- **WHEN** the user changes a field and closes the window without saving
- **THEN** the configuration file is unchanged and the next start reads the previous values

#### Scenario: Opened, closed, nothing written
- **WHEN** the user opens and closes the window without editing anything
- **THEN** the configuration file's bytes and timestamp are unchanged

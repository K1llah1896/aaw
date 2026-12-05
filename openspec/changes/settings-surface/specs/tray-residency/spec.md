# Spec Delta

## MODIFIED Requirements

### Requirement: Tray icon exposes the training controls

The system SHALL present a tray icon whose menu offers showing or hiding the overlay, pausing or resuming training, toggling the backdrop blur, opening the settings window, reviewing the stored training results, exporting those results, opening the data folder, and exiting; the menu SHALL reflect the current state.

#### Scenario: Toggle overlay from the tray
- **WHEN** the user chooses the show or hide entry
- **THEN** the overlay changes visibility exactly as the corresponding global shortcut would

#### Scenario: Pause from the tray
- **WHEN** the overlay is visible and the user chooses the pause or resume entry
- **THEN** the session pauses or resumes exactly as the corresponding global shortcut would

#### Scenario: Pause entry while hidden
- **WHEN** the overlay is hidden
- **THEN** the pause entry is unavailable rather than pausing nothing

#### Scenario: Menu reflects state
- **WHEN** the user opens the menu
- **THEN** the overlay-visibility entry and the pause entry describe the action that is currently available, and the blur entry shows whether the backdrop is enabled

#### Scenario: Open the settings window from the tray
- **WHEN** the user chooses the settings entry
- **THEN** the settings window opens, or comes to the front when it is already open

#### Scenario: Open the data folder
- **WHEN** the user chooses the open-data-folder entry
- **THEN** the system file manager opens the directory holding the configuration and session database

#### Scenario: Review the stored results from the tray
- **WHEN** the user chooses the history entry
- **THEN** the history window opens, or comes to the front when it is already open

#### Scenario: Export the stored results from the tray
- **WHEN** the user chooses the export entry
- **THEN** every stored session is written to a CSV file in the profile directory and the file is revealed

# tray-residency Specification

## Purpose
Defines how the application lives on the desktop as a background process: it starts without a console window, stays resident when no overlay is shown, exposes its controls through a tray icon, refuses a second copy of itself, and shuts down through one path that finishes what the session started.

## Requirements

### Requirement: Application starts without a console window

The system SHALL run as a background application that does not open a console window, and SHALL record its diagnostics to a file so they remain available after the process ends.

#### Scenario: Start from the desktop
- **WHEN** the user starts the application from a shell, a shortcut, or a file manager
- **THEN** the application runs with no console or other main window appearing

#### Scenario: Diagnostics are written to a file
- **WHEN** the application starts, registers its shortcuts, starts or ends a session, or exits
- **THEN** the corresponding event is appended to a log file in the user's application data directory

#### Scenario: Startup failure is reported to the user
- **WHEN** the application cannot claim one of its global shortcuts
- **THEN** it reports which shortcut is unavailable instead of exiting without any visible signal

### Requirement: Application stays resident with no visible window

The system SHALL keep running after the overlay is hidden, and SHALL present no taskbar button or other main window while resident.

#### Scenario: Hide the overlay
- **WHEN** the user hides the overlay
- **THEN** the process keeps running, keeps its global shortcuts registered, and shows no window other than the tray icon

#### Scenario: Session ends while the overlay stays hidden
- **WHEN** a session ends because the overlay was hidden
- **THEN** the finalized result is stored and the application remains available for the next session

### Requirement: Tray icon exposes the training controls

The system SHALL present a tray icon whose menu offers showing or hiding the overlay, pausing or resuming training, toggling the backdrop blur, reviewing the stored training results, exporting those results, opening the data folder, and exiting; the menu SHALL reflect the current state.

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

#### Scenario: Open the data folder
- **WHEN** the user chooses the open-data-folder entry
- **THEN** the system file manager opens the directory holding the configuration and session database

#### Scenario: Review the stored results from the tray
- **WHEN** the user chooses the history entry
- **THEN** the history window opens, or comes to the front when it is already open

#### Scenario: Export the stored results from the tray
- **WHEN** the user chooses the export entry
- **THEN** every stored session is written to a CSV file in the profile directory and the file is revealed

### Requirement: Backdrop preference can be changed while the application runs

The system SHALL let the user enable or disable the capturing backdrop from the tray icon, applying the change to the next capturing frame without restarting the application.

#### Scenario: Disable the backdrop during a session
- **WHEN** the user disables the backdrop while a session is capturing
- **THEN** the following frames present no blurred backdrop while targets and the HUD stay visible

#### Scenario: Enable the backdrop
- **WHEN** the user enables the backdrop
- **THEN** the next capturing entry presents a blurred backdrop again

### Requirement: A second launch does not disturb the running instance

The system SHALL refuse to run a second copy of the application while one is already running, and SHALL leave the running copy's shortcuts, window state, and log untouched.

#### Scenario: Start while already running
- **WHEN** the user starts the application while another copy is running
- **THEN** the new process exits without registering shortcuts, without showing an overlay, and without modifying the running copy's log

### Requirement: Exiting releases training state and subscribed resources

The system SHALL stop training input, finalize any session still in progress, unregister its global shortcuts, and remove its tray icon when the user exits.

#### Scenario: Exit during a session
- **WHEN** the user exits while a session is capturing or paused
- **THEN** that session is finalized and stored like a hidden session, then input interception and the global shortcuts stop and the tray icon disappears

#### Scenario: Exit while idle
- **WHEN** the user exits while no session is in progress
- **THEN** the global shortcuts are released and the tray icon disappears without storing a session

#### Scenario: Shortcuts are free after exit
- **WHEN** the application has exited
- **THEN** its global shortcuts can be claimed again by another process

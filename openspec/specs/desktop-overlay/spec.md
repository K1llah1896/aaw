# desktop-overlay Specification

## Purpose

Provides a low-interruption training overlay over ordinary desktop applications, with predictable visibility, focus, and pointer behavior. It defines the desktop interaction contract that later training capabilities can rely on.

## Requirements

### Requirement: Overlay visibility on ordinary desktop windows
The system SHALL display the training overlay above ordinary desktop application windows without requiring the user to switch to a separate training window.

#### Scenario: Show overlay over a supported foreground window
- **WHEN** the user invokes the overlay while an ordinary desktop application window is in the foreground
- **THEN** the overlay is displayed above that window

#### Scenario: Unsupported display surfaces
- **WHEN** an exclusive-fullscreen application, secure desktop, login screen, protected display surface, or higher-priority window prevents overlay display
- **THEN** the system does not claim that the overlay is supported in that environment

### Requirement: Overlay does not activate or steal foreground focus
The system SHALL show and control the overlay without unintentionally activating it or moving keyboard focus away from the foreground desktop application.

#### Scenario: Show overlay while preserving foreground application
- **WHEN** the user invokes the overlay over an ordinary desktop application
- **THEN** that application remains the foreground application and retains keyboard focus

### Requirement: Overlay pointer interaction is limited to interactive content
The system SHALL route pointer interaction to the training overlay only within its interactive target areas and SHALL allow pointer interaction outside those areas to reach the underlying desktop application.

#### Scenario: Pointer input on a training target
- **WHEN** the user clicks an interactive training target
- **THEN** the overlay receives the target interaction

#### Scenario: Pointer input outside interactive content
- **WHEN** the user clicks a non-interactive area of the overlay
- **THEN** the underlying desktop application receives the pointer interaction

### Requirement: User can control overlay visibility with a global shortcut
The system SHALL allow the user to show or hide the overlay using a global shortcut while an ordinary desktop application is in the foreground.

#### Scenario: Show overlay from another application
- **WHEN** the user invokes the configured show shortcut while another ordinary desktop application is foreground
- **THEN** the overlay becomes visible without requiring a focus switch to a training window

#### Scenario: Hide overlay from another application
- **WHEN** the user invokes the configured hide shortcut while the overlay is visible
- **THEN** the overlay becomes hidden and the foreground application remains usable

### Requirement: Overlay stops intercepting input when inactive
The system SHALL stop processing overlay training input when the training overlay is paused, hidden, or the application exits.

#### Scenario: Pause training
- **WHEN** the user pauses training
- **THEN** training input processing stops and ordinary desktop pointer operation is available

#### Scenario: Hide overlay
- **WHEN** the user hides the overlay
- **THEN** the overlay no longer intercepts training input and the underlying desktop remains operable

#### Scenario: Exit application
- **WHEN** the user exits the application
- **THEN** overlay input processing and registered global shortcuts are stopped

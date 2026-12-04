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

### Requirement: Overlay pointer capture follows its capture state
The system SHALL route pointer interaction to the overlay whenever the overlay is capturing input, whether or not the pointer is over interactive content, and SHALL allow pointer interaction to reach the underlying desktop application whenever the overlay is not capturing.

#### Scenario: Pointer input on a training target
- **WHEN** the overlay is capturing input and the user clicks an interactive training target
- **THEN** the overlay receives the target interaction

#### Scenario: Pointer input outside interactive content
- **WHEN** the overlay is capturing input and the user clicks a non-interactive area of the overlay
- **THEN** the overlay receives the pointer interaction and the underlying desktop application does not

#### Scenario: Pointer input while the overlay is not capturing
- **WHEN** the overlay is paused or hidden and the user clicks anywhere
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

### Requirement: Capturing overlay blurs the desktop behind it
The system SHALL present a blurred backdrop over the desktop while the overlay is capturing input and SHALL present no blurred backdrop while it is paused or hidden. The backdrop MAY be a snapshot that does not follow changes made behind the overlay during the session, and the user's preference MAY disable it.

#### Scenario: Backdrop while capturing
- **WHEN** the overlay is capturing input
- **THEN** the desktop behind it appears blurred and the user's preference decides whether that backdrop is shown

#### Scenario: No backdrop while paused or hidden
- **WHEN** the overlay is paused or hidden
- **THEN** no blurred backdrop is presented

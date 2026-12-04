# Spec Delta

## ADDED Requirements

### Requirement: Capturing overlay blurs the desktop behind it
The system SHALL present a blurred backdrop over the desktop while the overlay is capturing input and SHALL present no blurred backdrop while it is paused or hidden. The backdrop MAY be a snapshot that does not follow changes made behind the overlay during the session, and the user's preference MAY disable it.

#### Scenario: Backdrop while capturing
- **WHEN** the overlay is capturing input
- **THEN** the desktop behind it appears blurred and the user's preference decides whether that backdrop is shown

#### Scenario: No backdrop while paused or hidden
- **WHEN** the overlay is paused or hidden
- **THEN** no blurred backdrop is presented

## RENAMED Requirements

- FROM: `### Requirement: Overlay pointer interaction is limited to interactive content`
  TO: `### Requirement: Overlay pointer capture follows its capture state`

## MODIFIED Requirements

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

# session-history Specification

## Purpose
Lets a user see and export the training results the application has already
stored, without opening the database by hand.

## Requirements

### Requirement: Stored sessions can be reviewed inside the application

The application SHALL present a window that lists every stored session, one line
per session, newest first, showing its start time, mode, hits, misses, accuracy,
mean reaction time, duration, training scale and monitor DPI.

#### Scenario: Open the list with stored sessions
- **WHEN** the user chooses the history entry with sessions in the database
- **THEN** a window opens listing one line per stored session, with the most recently started session first

#### Scenario: A value this build cannot know
- **WHEN** a listed session was stored before the training scale or the monitor DPI was recorded
- **THEN** the missing value is shown as a placeholder rather than a number that was never measured

#### Scenario: The same entry is chosen twice
- **WHEN** the history window is already open and the user chooses the history entry again
- **THEN** the existing window is brought to the front instead of a second window opening

### Requirement: The history surface reports when there is nothing to show

The application SHALL distinguish an empty store from a store it cannot read,
and SHALL report either case in the window rather than showing an empty list.

#### Scenario: No sessions stored yet
- **WHEN** the history window opens and no session has been stored
- **THEN** the window states that there are no records yet

#### Scenario: Store cannot be read
- **WHEN** the history window opens and the stored results cannot be read
- **THEN** the window states that the records are unavailable and the reason is available in the log

#### Scenario: No profile directory on this machine
- **WHEN** the history window opens and there is no profile directory to read from
- **THEN** the window states that the records are unavailable instead of implying the history is empty

### Requirement: Stored sessions can be exported to a CSV file

The application SHALL export every stored session to a CSV file in the profile
directory on request, with a header row naming the columns, one line per session
in the order the sessions were stored, and SHALL reveal the written file.

#### Scenario: Export with stored sessions
- **WHEN** the user chooses the export entry
- **THEN** a CSV file containing a header and one line per stored session is written to the profile directory and opened in the default application for its type

#### Scenario: Export replaces the previous file
- **WHEN** a CSV file from an earlier export already exists
- **THEN** the new export replaces it entirely rather than appending to it

#### Scenario: Export fails
- **WHEN** the CSV file cannot be written
- **THEN** the failure is reported to the user and in the log, and the existing file is left untouched

### Requirement: Reviewing stored sessions leaves them unchanged

Opening the history window and exporting SHALL NOT modify the session database or
the configuration file, and SHALL NOT delete or rewrite any stored session.

#### Scenario: List and export preserve the store
- **WHEN** the user opens the history window and exports, with sessions already stored
- **THEN** every stored session is still present with the same values afterwards

#### Scenario: Reviewing needs no configuration change
- **WHEN** the history window opens and no configuration file exists
- **THEN** no configuration file is created

### Requirement: The history surface coexists with a running session

The history window SHALL behave like any other application window for the
purposes of training, so that opening it never leaves the overlay capturing input
behind it.

#### Scenario: Opened while a session is running
- **WHEN** the history window opens during a session
- **THEN** that session pauses under the same rule that applies when the user switches to any other application, and it is not ended

#### Scenario: Closed while the session is paused
- **WHEN** the history window closes
- **THEN** the session stays paused and the overlay keeps accepting no pointer input

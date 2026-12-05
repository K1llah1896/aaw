# Proposal

## Why

Training results are written to `sessions.db`, but the only way to see them is
to open the SQLite file by hand, so the MVP promise of a local history "供用户回顾"
is only half kept: the data is there and the user cannot look at it. This is the
first slice of the release-preparation phase in `README.md`, and the one part of
it that depends on nothing else, so it can ship while settings and packaging are
still being planned.

## What Changes

- A history window, opened from the tray, listing stored sessions newest first
  in one line per session: start time, mode, hits, misses, accuracy, mean
  reaction time, duration, and the scale/DPI the session ran at.
- A tray entry that exports every stored session to `sessions.csv` in the
  profile directory and reveals it in the default application for `.csv`.
- Rows older than the current schema still appear; a value the build cannot know
  (a row written before scales or DPI were recorded) prints as `-` rather than a
  guess.
- Reviewing is read-only: opening the list and exporting both leave the database
  and the configuration file untouched.
- The window is an ordinary application window, so opening it while training
  behaves exactly like switching to any other application: the session pauses.

## Capabilities

### New Capabilities

- `session-history`: reviewing stored training results in the application and
  exporting them, including how an empty or unreadable store is reported and how
  the surface coexists with a running session.

### Modified Capabilities

- `local-persistence`: adds the read-back contract — stored sessions can be read
  in insertion order and exported, and neither operation modifies the file.
- `tray-residency`: the tray menu gains the two history entries, and the
  requirement that lists what the menu offers has to mention them.

## Impact

- New `src/history.rs` (platform-neutral row rendering, local-time conversion,
  CSV encoding; unit-tested on Linux).
- New `src/win/history.rs` (the window: one list box, a title that carries the
  row count, a client-area layout, and the show/focus/destroy lifecycle).
- `src/win/overlay.rs`: `Command` gains `OpenHistory` and `ExportHistory`; a
  read accessor for stored rows through the connection the overlay already
  holds; the export path reuses the atomic write pattern that
  `settings::save` established.
- `src/win/tray.rs`: two menu entries and two menu-id constants.
- `src/bin/poc_verify.rs`: checks for the window, the export file, and the
  read-only promise.
- `docs/`: `docs/config.md` gains the export file, `docs/poc/build.md` gains the
  log lines and menu, the acceptance record gains a section.
- No new dependencies; no schema change; no change to `README.md`.

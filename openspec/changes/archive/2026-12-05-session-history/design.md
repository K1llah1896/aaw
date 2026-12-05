# Design

## Context

See `proposal.md` — Why. The application is a resident process with one
`Store` connection held in `App.store: Option<Store>`, no UI other than the
layered overlay window and the tray, and a strict split between platform-neutral
modules (`display`, `hud`, `placement`, `session`, `store`, `settings`,
`resilience`, `log`) that are unit-tested in Linux CI and `src/win/*` modules
that are only compiled and exercised on Windows.

`Store::read_all` already exists and returns `Vec<StoredSession>` oldest first;
nothing else in the application reads rows back. The overlay takes foreground
focus away from nothing today: it is `WS_EX_NOACTIVATE` and never activates.

## Goals / Non-Goals

**Goals:**

- Review and export reachable from the tray, with no new dependency and no
  schema change.
- The parts that can be wrong (civil-date conversion, placeholder rule, CSV
  quoting, empty/unreadable distinction) are testable without Windows.

**Non-Goals:**

- Editing, deleting or filtering stored sessions; trend charts; per-mode
  grouping. `README.md` lists richer statistics under later versions.
- A settings surface. That is a separate slice of the release-preparation phase.
- Any change to what is stored, or to the overlay's pointer routing.

## Decisions

**1. The list is one plain `LISTBOX` child control, not a drawn surface.**

The overlay's per-pixel layered window would make us reimplement selection,
scrolling, keyboard navigation and text metrics. `LISTBOX` (`CreateWindowExW`
with class `LISTBOX`, filled with `LB_ADDSTRING`) provides all of that from
user32, and uses the system default GUI font through `WM_SETFONT` with
`GetStockObject(DEFAULT_GUI_FONT)`, so text is the control's business.
Alternatives: `SysListView32` (needs `InitCommonControlsEx` and a v6 manifest
for the modern look — more setup for columns we do not need); an owner-drawn
list (most code, no benefit).

Consequence: the history window is a normal opaque `WS_OVERLAPPED` window, and
shares nothing with `Surface`/`UpdateLayeredWindow`.

**2. Rows are read through the connection the overlay already holds.**

A second `Store::open` from the same process would create the database file when
it is missing and could hit `SQLITE_BUSY` while a session is being written. The
overlay's connection is already open, single-owner, and lives in the same
process as the tray. The window therefore asks the overlay:
`overlay::stored_sessions() -> StoredRows` where

```rust
pub enum StoredRows {
    Rows(Vec<StoredSession>),
    Empty,          // read fine, nothing stored
    Unavailable(String), // no store, or the read failed
}
```

`Empty` and `Unavailable` are distinct because the window must say different
things (see the spec). A failed read is already logged by `Store::read_all`'s
error string, which the overlay logs once.

Alternative rejected: a read-only connection per view. It buys isolation we do
not need and adds a busy-retry path plus an error taxonomy for a case with no
user-visible difference.

**3. One platform-neutral formatter for both the list and the CSV.**

`src/history.rs` holds:

```rust
pub const MISSING: &str = "-";
pub fn format_row(session: &StoredSession, offset_minutes: i32) -> String;
pub fn format_local(started_at_ms: u64, offset_minutes: i32) -> String; // "YYYY-MM-DD HH:MM"
pub fn summary(rows: &[StoredSession]) -> String;                      // "共 12 局，最佳准确率 87%"
pub fn csv(rows: &[StoredSession], offset_minutes: i32) -> String;     // header + one line per row
```

The Windows layer supplies `offset_minutes` from `GetLocalTime` minus
`GetSystemTime`, computed once per view, so the formatter stays testable with
fixed offsets. Time conversion uses the days-from-civil inverse (Howard
Hinnant's algorithm) rather than a date crate, keeping the "no new dependency"
constraint.

Alternative rejected: `FileTimeToSystemTime` + `SystemTimeToTzSpecificLocalTime`
for DST-correct local time. It is more correct, but it would push the whole
formatter into `cfg(windows)` and out of CI, and the arithmetic that needs tests
is precisely the civil-date part. The DST gap is recorded as a limitation.

**4. Export writes `sessions.csv` through `.tmp` + rename, then reveals it.**

Same interruption guarantee `settings::save` already establishes: the previous
file survives a crash. The file is written and renamed *before* it is revealed,
so a machine with no `.csv` handler still gets the file. A reveal failure is
logged and does not undo the write.

Alternative rejected: a date-stamped filename per export. It accumulates files
the user must clean up, and the requirement says the export replaces the
previous file.

**5. Tray ids are renumbered once.**

`show=1, pause=2, blur=3, history=4, export=5, open_data=6, exit=7`, separated
into three visual groups (training / results / exit). Appending ids while
keeping exit at 5 would put the history entries after "退出". The `MENU_*`
constants are already `pub` and the probe imports them (`MENU_EXIT`,
`MENU_TOGGLE_SHOW`), so it imports the two new ones instead of literals and the
renumbering is invisible to it.

**6. One window, refilled on every open.**

`static HISTORY_HWND: AtomicIsize`; the first open creates the window and
registering its class happens on demand; a second open calls
`SetForegroundWindow` on the existing window. `WM_CLOSE` destroys rather than
hides, and the list is refilled on every open, so a session that ended since the
last view appears without a refresh button or a change notification.

**7. A running session pauses; nothing is special-cased.**

The history window is a normal activatable window, so it becomes the foreground
window and the existing `EVENT_MIN_FOREGROUND` subscriber (`watch_foreground`)
pauses the session under the rule that already applies to switching to any other
application. The window must therefore *not* carry `WS_EX_NOACTIVATE`.
Consequence: coming back from the list leaves the overlay paused until the pause
shortcut; that is what alt-tabbing away already does, and it is documented.

## Risks / Trade-offs

- **`LISTBOX` fill cost with a large history** → filling is one pass of
  `LB_ADDSTRING` per row; a local history is thousands of rows at most. If it
  ever matters, cap the listing and say so in the window title.
- **Renumbering menu ids could desynchronise the tray and the probe** → the
  probe imports the constants rather than writing numbers, and
  `command_from_menu_id` is the single mapping.
- **`ShellExecuteW` on the CSV may have no handler** → the file is written
  first and the path is logged; the reveal failure is reported separately from
  the write failure.
- **Local time is the current offset, not the offset at the session's start** →
  only wrong across a DST transition between recording and review; noted in the
  acceptance record as a known limitation.
- **The window can be starved of rows if the overlay holds the lock** →
  `resilience::with_lock` recovers poison, and the read is a single query on an
  already-open connection, so the wait is bounded by a session write.
- **A future schema adds a column the formatter does not know** →
  `StoredSession` already carries `schema_version`, so an unrecognised row is
  still printable; the placeholder rule covers absent values.

## Migration Plan

No schema or configuration change: the existing `read_all` path is reused and
the export is a new file in the profile directory. Rollback is reverting the
commit; a `sessions.csv` produced by a newer build remains and is harmless.

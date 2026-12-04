# Tasks

## 1. Result formatting and read-back (platform-neutral)

- [x] 1.1 Add `src/history.rs` with `format_local(started_at_ms, offset_minutes) -> String` converting a unix timestamp to `YYYY-MM-DD HH:MM` through the days-from-civil inverse, and verify with unit tests covering the epoch, a leap day, a year boundary, and four different offsets including a negative one (`cargo test history`)
- [x] 1.2 Add `format_row(&StoredSession, offset_minutes) -> String` and the `MISSING` placeholder rule for an absent accuracy, mean reaction time, scale or DPI, and verify with unit tests for a complete row, a version-1 row and a zero-attempt row
- [x] 1.3 Add `summary(&[StoredSession]) -> String` and `csv(&[StoredSession], offset_minutes) -> String` (header naming every column, one line per row, oldest first, fields quoted when they contain a comma or a quote), and verify with unit tests for an empty slice, one row and a mode string that needs quoting
- [x] 1.4 Add `rows(store: Option<&Store>) -> StoredRows` with `Rows` / `Empty` / `Unavailable(String)`, and verify with unit tests over `Store::in_memory()` (empty, two rows in insertion order) and over `None`
- [x] 1.5 Register the module in `src/lib.rs` and verify `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` are clean

## 2. The history window

- [x] 2.1 Add `src/win/history.rs` with a `LISTBOX` child that fills the client area, `WM_SETFONT` with `DEFAULT_GUI_FONT`, and a title carrying the row count; verify the Windows build compiles with no warning
- [x] 2.2 Implement `show(rows: StoredRows, offset_minutes: i32)` creating the window on first use, refilling the list on every open, and calling `SetForegroundWindow` on an existing window instead of creating a second one, with the handle kept in a `static HISTORY_HWND`; verify by posting the tray command twice and reading two `history_shown window=… rows=…` lines with the same handle
- [x] 2.3 Report the three empty cases in the window body rather than as an empty list, and log `history_shown window=… rows=0 state=empty` for an empty store, `state=unavailable reason=…` for an unreadable or absent store
- [x] 2.4 Destroy rather than hide on `WM_CLOSE`, clearing `HISTORY_HWND`, and verify a second open after a close creates a window and logs one new `history_shown` line
- [x] 2.5 Route the window procedure through `crate::resilience::guarded` with `report_proc_panic("history_proc", …)` so a failure cannot end the resident run, and verify the probe's existing panic-containment checks still pass

## 3. Tray entries and export

- [x] 3.1 Add `Command::OpenHistory` and `Command::ExportHistory` with names `open_history` / `export_history`, and verify `command source=tray name=open_history` appears in the log when the entry is chosen
- [x] 3.2 Renumber the tray ids to `show=1, pause=2, blur=3, history=4, export=5, open_data=6, exit=7` with separators between the training, results and exit groups, adding the entries `训练记录…` and `导出训练记录`, and verify the menu shows seven entries in that order by walking the ids the probe posts
- [x] 3.3 Add `export_history()` writing `sessions.csv` next to the database through `sessions.csv.tmp` + rename, logging `history_exported rows=… path=…`, revealing it with `ShellExecuteW("open", …)`, and logging `history_export_failed stage=write|reveal error=…`; verify the export writes a file containing the header and one line per stored session
- [x] 3.4 Keep the export out of the state lock's critical section for the reveal step, and verify no `history_export_failed` appears in a normal run and the overlay still answers a shortcut immediately afterwards
- [x] 3.5 Document the export file and its columns in `docs/config.md`, and verify the documented column list matches the header `history::csv` produces

## 4. Probe coverage

- [x] 4.1 Add `history-window-opens` (post `MENU_HISTORY`, poll for `history_shown`, then `SendMessageW(list, LB_GETCOUNT)` equals the stored row count) and verify it passes with sessions already stored in the probe's throwaway data directory
- [x] 4.2 Add `history-lists-newest-first` (the first list item carries the later start time) and `history-empty-is-stated` (a fresh data directory, zero items, `state=empty` in the log)
- [x] 4.3 Add `history-unavailable-is-stated` by pointing `AIM_ANYWHERE_DATA_DIR` at a path whose parent is a file, and verify the log reports `state=unavailable` and the probe records the check as passing
- [x] 4.4 Add `history-export-writes-csv` (file exists, line count is rows plus the header) and `history-export-replaces-previous` (a pre-seeded `sessions.csv` is gone entirely afterwards)
- [x] 4.5 Add `history-read-is-read-only` comparing the database file's bytes before and after opening the list and exporting, and verify the two byte strings are equal
- [x] 4.6 Add `history-pauses-running-session` (start a session, open the list, poll for `pause reason=foreground` and the absence of a new `session_end mode=`) and `history-close-keeps-paused` (after `WM_CLOSE`, `paint_state` still reports `paused=1` and `nonzero_pixels` unchanged)
- [x] 4.7 Run the full probe in debug and release on the Windows machine and verify `probe summary failed=0` both times

## 5. Documentation and evidence

- [x] 5.1 Add the history and export rows to the log-line table and the tray-menu table in `docs/poc/build.md`, with the new check count, and verify every line the build can emit appears in the table
- [x] 5.2 Add a "Reviewing the history" section to `docs/poc/visibility-focus-checklist.md` covering opening the list mid-session, the three empty states, export, and the read-only promise, and verify the numbered sections stay in order
- [x] 5.3 Record the change in `docs/poc/windows-11-acceptance-record.md` with the automated evidence table, the defect found, the known DST limitation and an updated verdict, and verify the section lists every check the probe prints
- [x] 5.4 Verify `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` and the `x86_64-pc-windows-gnu` build on the host and that the CI run for the pushed commit is green (run `47308526970`: `logic` and `windows x64 build` both success)

## Workflow follow-up

- Archive the change with `openspec archive session-history --yes` once review is satisfied.
- The next release-preparation slice is the settings surface; packaging and user documentation follow.

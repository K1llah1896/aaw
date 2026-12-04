# Overlay visibility and focus checklist (Windows 11 x64)

Use this checklist for every acceptance run of the overlay. Fill in one copy per
run and fold the result into `docs/poc/windows-11-acceptance-record.md`.

The automated probe (`poc-verify.exe`) covers most of these steps without a
human. Run it first, then do this checklist with a real mouse and a real
application, because only the human steps can prove what the user actually sees
and feels.

## 1. Record the environment

| Field | Value |
| --- | --- |
| Date and tester | |
| Windows edition and version | |
| OS build (`winver`) | |
| Monitor count and layout | |
| Resolution and scaling per monitor | |
| Which monitor is second (device name, work area) | |
| Foreground application in steps 3-6 (browser) | |
| Foreground application in steps 3-6 (editor) | |
| Overlay binary (path, build profile, date) | |

## 2. Start the overlay

1. Start your application full-screen or maximised on the monitor under test.
2. Start `aim-anywhere.exe` (from a terminal or by double-clicking it).
3. Confirm the command returns immediately, no console window stays open, no
   overlay appears, and a notification-area icon is present.
4. Open `%LOCALAPPDATA%\aim-anywhere\aim-anywhere.log` and confirm it contains
   `foreground_watch_installed`. If it contains `foreground_watch_failed` instead,
   a message box also said so: training still works, but switching applications
   will no longer pause the session, so pause with `Ctrl+Alt+Shift+P` yourself
   before working elsewhere. Record the line and the error text; do not treat the
   run as blocked.

Expected: the process runs in the background, the overlay is invisible, and
nothing appears in the taskbar or Alt-Tab.

Result: pass / fail. Notes:

## 3. Shortcut shows the overlay above the application

1. Click into the target application so it owns the keyboard focus.
2. Press `Ctrl+Alt+Shift+A`.

Expected:

- targets appear on top of the application window;
- the application window is still visible and undimmed behind the targets;
- the application's title bar still shows as active (no focus change);
- typing still goes to the application.

Result: pass / fail. Notes:

## 4. The overlay never takes focus

1. With the overlay visible, type into the application.
2. Press `Ctrl+Alt+Shift+A` twice (hide, show) while typing.
3. Check that the caret stays in the application and no text is lost.

Expected: focus never moves to the overlay; the application keeps the keyboard.

Result: pass / fail. Notes:

## 5. Click on a target reaches the overlay

1. Hover a target and click it.

Expected: the click is consumed by the overlay, the hit counter in the corner
goes up, and the application below receives nothing.

Result: pass / fail. Notes:

## 6. Click outside the targets counts as a miss and does not reach the application

1. With the overlay visible, click the application's own content, its buttons
   and its scroll areas, then drag to select text.

Expected: nothing below reacts — while a session is capturing, the overlay owns
the whole work area — and the miss counter goes up. The log records `miss`.

Result: pass / fail. Notes:

## 7. Pause stops input handling

1. Press `Ctrl+Alt+Shift+P`.

Expected: the overlay stays visible but dims, and pointer input passes straight
through everywhere, including target positions.

Result: pass / fail. Notes:

## 8. Hide and resume

1. Press `Ctrl+Alt+Shift+A` to hide. Click and type in the application.
2. Press `Ctrl+Alt+Shift+A` again, then `Ctrl+Alt+Shift+P` to clear the pause.
3. Click a target and click the application again.

Expected: after each transition, ordinary pointer use is fully restored and the
overlay behaves as in steps 5-6.

Result: pass / fail. Notes:

## 9. Exit releases everything

1. Right-click the tray icon and choose Exit.
2. Confirm the icon disappears and the log ends with `session_end` (if a session
   was running), `hotkeys_unregistered tray_removed=1` and `process_exit`.
3. Press `Ctrl+Alt+Shift+A` and `Ctrl+Alt+Shift+P` with the overlay gone.
4. Start another program and make it claim `Ctrl+Alt+Shift+A`.
5. Start the overlay again, and repeat steps 1-2 once via Task Manager's "End
   task" on the overlay window instead of the tray.

Expected: the shortcuts are free again immediately after exit, and both exit
paths go through the same cleanup.

Result: pass / fail. Notes:

## 10. Tray and residency

1. Right-click the tray icon with the overlay hidden: confirm all seven items are
   present and that Pause is greyed out.
2. Show the overlay, open the menu again: confirm Pause is now enabled and the
   blur item shows a checkmark.
3. Choose Blur to clear it, then re-open the menu and confirm the checkmark is
   gone and the backdrop disappears behind the targets immediately.
4. Exit and restart; confirm the menu still shows blur off, and that
   `config.json` still contains any hand-added keys you put there.
5. Start `aim-anywhere.exe` a second time while the first runs: confirm a
   message box says it is already running, the first instance keeps working, and
   its shortcuts still respond after dismissing the box.
6. Kill and restart Explorer (`taskkill /F /IM explorer.exe`, then
   `start explorer.exe`): confirm the tray icon comes back.

Expected: the menu reflects the current state every time it opens, the blur
preference survives a restart, a second launch never disturbs the first, and the
icon survives an Explorer restart.

Result: pass / fail. Notes:

## 11. Sensitivity projection

Put one profile into `%LOCALAPPDATA%\aim-anywhere\config.json` (the format and a
worked example are in `docs/config.md`), then:

1. Start `aim-anywhere.exe` and check the log's `profile_active` line names your
   profile and carries a `cm_per_360` you recognise.
2. Show the overlay: confirm the HUD shows a `cm/360` line in the units you
   expect, and that its text is legible over a bright backdrop, not only over a
   dark one.
3. Compare the target with a run without the profile: a profile with a larger
   `cm/360` (a lower in-game sensitivity) must visibly enlarge the target, and a
   much smaller one must shrink it, stopping at a small but clickable disc.
4. Set a deliberately extreme profile (for example `cm_per_360` near `300`):
   confirm the target stops growing at about a sixth of the work area and the
   log's `scale_limited reason=maximum` line appears.
5. Rename `active` to a profile that does not exist: confirm the overlay still
   starts at the default size and the log says
   `profile_inactive reason=missing parameter=active`.
6. Turn "enhance pointer precision" back on and confirm you consider the
   assumption in `docs/config.md` still true for your setup; the application
   cannot detect this for you.

Expected: the target's angular size follows the profile, the HUD states the
derived `cm/360`, an out-of-range scale is clamped and said so, and a broken
profile falls back to the default geometry instead of refusing to start.

Result: pass / fail. Notes:

## 12. Multiple monitors and scaling

This step needs two monitors. Run it once with both at the same scaling factor
and once with the two at different factors (Windows Settings → System → Display
→ Scale, per monitor). Note the factor you used; a 100% monitor next to a 150%
monitor is the interesting case.

1. Drag a window with focus to the second monitor, leave it focused, and press
   `Ctrl+Alt+Shift+A`. The overlay must appear on that monitor, not on the
   primary one. The log's `monitor_chosen` line must name that monitor's device,
   and `display_changed` should not appear at all.
2. Move the focused window to the primary monitor and press the shortcut again:
   the overlay must move with it.
3. Close every foreground window (show the desktop), then press the shortcut:
   the overlay must land on the monitor under the pointer, or on the primary one
   when the pointer sits on neither.
4. On the second monitor, click a target and confirm the hit is recorded
   (`hit x=… y=… hits=…`). On a monitor left of the primary one the coordinates
   are negative; the click must still count.
5. Compare target size with the same profile on both monitors when their scaling
   factors differ: the target must be physically similar in angle, which means
   it is drawn with more pixels on the higher-DPI monitor. The log's
   `effective_pixels_per_degree` must be `pixels_per_degree x dpi / 96`.
6. While the overlay is showing, change the second monitor's scaling factor in
   Windows Settings, or change its resolution. The overlay must stay usable and
   land on a real work area; the log must show `display_change_seen` and
   `display_changed` with `session=ended` or `session=restarted` when the scale
   changed and `session=kept`/`idle` when it did not. The previous session must
   have been stored (`session_end … stored=inserted`).
7. Unplug or disable the second monitor while the overlay is showing on it. The
   overlay must move to a remaining monitor rather than stay on a work area that
   no longer exists. Reconnect it and repeat step 1.
8. Open the database (`%LOCALAPPDATA%\aim-anywhere\sessions.db`) and confirm the
   rows trained on the second monitor carry that monitor's `monitor_dpi`.
9. On the higher-DPI monitor only, measure the mapping with a ruler instead of
   trusting the log: put a target on screen, note its centre, then move the mouse
   by `dpi/96` counts (`dpi/96` physical pixels at the default pointer speed with
   "enhance pointer precision" off) and confirm the pointer travelled one
   physical pixel per count, not one logical pixel. If the pointer moves by
   `96/dpi` physical pixels per count, Windows is scaling the input and every
   distance in the session is off by that factor; the log cannot detect this for
   you. Record the measured value next to the `effective_pixels_per_degree` line
   from step 5.

Expected: the overlay follows the focused window across monitors, covers exactly
one monitor's work area, sizes targets by that monitor's DPI, survives display
changes while resident, and records which DPI a session ran on. A session whose
monitor disappeared mid-run is ended and stored rather than silently continued
on a stale geometry.

Result: pass / fail. Notes:

## 13. Resident for a long run

1. Note the overlay's processor time and working set now (Task Manager, Details
   tab, add `CPU time` and `Working set (memory)` columns).
2. Leave the overlay hidden and idle for an hour with the application you use
   daily running in front of it. Do not touch it during that hour.
3. Read the numbers again: processor time should be unchanged or lower than one
   second, and the working set should not have grown by more than a few MiB.
4. Show the overlay and train for a minute: no target may be drawn in a stale
   place, the HUD must count, and the log must still be appending.
5. If the log stays past 1 MiB during that hour, confirm it rotated:
   `aim-anywhere.log` restarted with a `log_rotated bytes=… limit=…` line and
   `aim-anywhere.log.old` holds the lines from before the rotation. Note that the
   `.old` file is replaced by the next rotation, not appended to.
6. Restart the application and confirm the log still has the previous lines (up
   to the budget), i.e. the restart rotation did not lose a run on a file under
   the budget.

Expected: an idle resident overlay is asleep (not polling), its object counts and
working set are flat, and the log stays within its budget without gaps at the
rotation point.

Result: pass / fail. Notes:

## 14. Reviewing the history

1. Train two short sessions in a row (show, click a few times, hide). Then open
   the tray menu and choose 训练记录…: the window lists the later session first,
   with its start time, mode, hits/misses, accuracy, mean reaction time, length,
   scale and monitor DPI.
2. Open the item again while the window is already on screen: the same window
   comes forward with the list rebuilt, not a second window.
3. Start training (show the overlay), then open the history window from the
   tray: training must pause, not end. Close the window and confirm it stays
   paused — closing must not silently resume capture.
4. Choose 导出训练记录: `sessions.csv` appears next to `sessions.db`, opens in
   your spreadsheet of choice, and holds one line per stored session in storage
   order. Export again and confirm the file is the same size, not doubled.
5. Empty the data directory (or point `AIM_ANYWHERE_DATA_DIR` at a fresh
   directory) and open the history window: it states that nothing has been
   trained yet instead of showing an empty list. Point the variable at a path
   whose parent is a file and confirm the window states that the records cannot
   be read, naming the log for the reason.
6. Note the size and timestamp of `sessions.db`, then open the list and export
   twice: neither changes. `config.json` is not created by reviewing either.

Expected: the list matches the database, the same window is reused, a running
session pauses rather than ends, the empty and unreadable cases say so in words,
and reviewing writes nothing.

Result: pass / fail. Notes:

## 15. Known exclusions (do not record as failures)

- exclusive-fullscreen games: not supported in this phase;
- UAC secure desktop, lock screen, and login screen: not supported;
- protected display surfaces and windows that keep themselves above topmost:
  not supported;
- Windows 10: not part of this acceptance run;
- per-monitor DPI changes made while a monitor is unplugged: the app absorbs the
  resulting `WM_DISPLAYCHANGE`, but there is no session to carry;
- monitors with mixed orientation (portrait) are covered by the work-area rules
  rather than by a dedicated checklist step.

## 16. Verdict

- Scenarios passed:
- Scenarios failed or blocked:
- Anything surprising that the probe did not catch:

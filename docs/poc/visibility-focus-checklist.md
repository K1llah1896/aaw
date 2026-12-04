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
| Foreground application in steps 3-6 (browser) | |
| Foreground application in steps 3-6 (editor) | |
| Overlay binary (path, build profile, date) | |

## 2. Start the overlay

1. Start your application full-screen or maximised on the monitor under test.
2. Start `aim-anywhere.exe` (from a terminal or by double-clicking it).
3. Confirm the command returns immediately, no console window stays open, no
   overlay appears, and a notification-area icon is present.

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

1. Right-click the tray icon with the overlay hidden: confirm all five items are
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

## 12. Known exclusions (do not record as failures)

- exclusive-fullscreen games: not supported in this phase;
- UAC secure desktop, lock screen, and login screen: not supported;
- protected display surfaces and windows that keep themselves above topmost:
  not supported;
- Windows 10: not part of this acceptance run.

## 13. Verdict

- Scenarios passed:
- Scenarios failed or blocked:
- Anything surprising that the probe did not catch:

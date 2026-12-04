# Overlay visibility and focus checklist (Windows 11 x64)

Use this checklist for every acceptance run of the overlay PoC. Fill in one copy
per run; keep the finished copy as the evidence for
`openspec/changes/windows-overlay-poc`.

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
2. Start `aim-anywhere.exe` from a terminal.
3. Confirm the terminal prints nothing and no window appears.

Expected: the overlay is invisible and does not appear in the taskbar or Alt-Tab.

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

Expected: the click is consumed by the overlay (a later phase shows a hit
counter; the PoC records it in `%TEMP%\aim-anywhere-poc.log` as `hit target=`),
and the application below receives nothing.

Result: pass / fail. Notes:

## 6. Click outside the targets reaches the application

1. With the overlay visible, click the application's own content, buttons and
   scroll areas, then drag to select text.

Expected: every click, drag and scroll outside the targets behaves exactly as
if the overlay were not running; the log records `click_ignored` rather than a
hit.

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

1. Close the overlay window from its own process (or `taskkill /F /IM
   aim-anywhere.exe`).
2. Confirm the log ends with `hotkeys_unregistered` and `process_exit`.
3. Press `Ctrl+Alt+Shift+A` and `Ctrl+Alt+Shift+P` with the overlay closed.
4. Start the overlay again.

Expected: the shortcuts do nothing while the overlay is not running, and the
second start registers both shortcuts without a conflict.

Result: pass / fail. Notes:

## 10. Known exclusions (do not record as failures)

- exclusive-fullscreen games: not supported in this phase;
- UAC secure desktop, lock screen, and login screen: not supported;
- protected display surfaces and windows that keep themselves above topmost:
  not supported;
- Windows 10: not part of this acceptance run.

## 11. Verdict

- Scenarios passed:
- Scenarios failed or blocked:
- Anything surprising that the probe did not catch:

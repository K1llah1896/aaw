# Design

## Context

See `proposal.md` for motivation. The constraints that shape the approach:

- The process is per-monitor DPI aware v2 (`SetProcessDpiAwarenessContext`), so
  every coordinate it handles is a physical pixel. `SPI_GETWORKAREA` is the one
  remaining primary-only call, and it is the source of every geometry value: the
  window rectangle, both drawing surfaces, the session's placement area, the
  backdrop snapshot rectangle, the `UpdateLayeredWindow` destination, and the
  client-to-screen conversion.
- The overlay never straddles monitors. It covers one work area at a time, which
  is what keeps hit testing, the backdrop snapshot and the blur a single rectangle.
- The window is `WS_EX_NOACTIVATE`; a retarget must not activate it or disturb the
  foreground application, and must not steal keyboard focus.
- `wnd_proc` runs under a `try_lock` and falls back to `DefWindowProcW` on
  contention. `WM_CLOSE`, `WM_DESTROY` and `WM_HOTKEY` are handled before that
  lock because window operations re-enter this procedure.
- The acceptance machine has two monitors at 100%: `\\.\DISPLAY2` (primary,
  2560x1080 at 0,0) and `\\.\DISPLAY1` (portrait, 1080x1920 at 2560,-626). Both
  are worth covering, and the second one exercises negative offsets.

## Goals / Non-Goals

**Goals:**

- One monitor selection rule, applied at show time, that a user can predict.
- Every geometry value derived from the occupied monitor's work area, with a
  single place that owns the transition.
- A DPI correction small enough to be one multiplication and explicit in the log.
- A resident application that survives display changes without restarting.

**Non-Goals:**

- An overlay spanning several monitors at once.
- A per-monitor target choice stored in configuration. The foreground window is a
  better predictor than a stored value, and a stored value would be wrong whenever
  the user moved.
- Virtual-desktop-per-monitor behaviour, exclusive fullscreen, and Windows 10's
  mixed-DPI quirks (which differ from Windows 11's).
- Changing the backdrop's fidelity on scaled monitors; the snapshot is taken at
  the monitor's physical size, as before.

## Decisions

### Select the monitor from the foreground window, at show time

`MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST)`, falling back
to `MonitorFromPoint(cursor)` and then `MonitorFromPoint(0,0)` /
`MONITOR_DEFAULTTOPRIMARY`. The selection happens in the show path, not on every
foreground change, so a hidden overlay costs nothing and the choice is made from
the state the user is actually in when they press the shortcut.

Alternatives: a configured monitor (rejected: stale the moment the user moves, and
it makes the common single-monitor-plus-laptop case worse); the cursor monitor
(rejected as the primary rule: the cursor is often parked on another screen while
the user reads the foreground window); "first monitor at show time" (rejected:
exactly the primary-only behaviour we are removing).

### Keep the monitor list in one place and identify monitors by device name

`src/win/sys.rs` grows `monitors() -> Vec<Monitor>` built from
`EnumDisplayMonitors` + `GetMonitorInfoW` + `GetDpiForMonitor(MDT_EFFECTIVE_DPI)`,
carrying index, device name, `rcWork`, DPI and the primary flag. The pure part —
choosing one of them — lives in a new `src/display.rs` so the rule and the DPI
correction are unit-testable on Linux, which is where every other geometry rule is
tested.

Identity across a display change is the device name, not the index: enumeration
order is not stable, and a re-plugged monitor must be recognised as the same one
so a session is not ended for no reason.

### Correct the scale by DPI, and report both values

`effective_pixels_per_degree = pixels_per_degree * dpi / 96`, where
`pixels_per_degree` stays the profile-level, reference-DPI value. The assumptions
are the ones `docs/config.md` already documents — default pointer speed, "enhance
pointer precision" off — plus: at that setting Windows scales pointer movement by
the monitor's DPI, so one count covers `dpi/96` physical pixels rather than one.

The log carries `dpi=`, `pixels_per_degree=` (profile-level) and
`effective_pixels_per_degree=`, so a wrong assumption is visible in the evidence
instead of hidden inside a radius. The correction is one multiplication in
`Scale::at_dpi`, applied once when the overlay is targeted.

Alternatives: treat pointer movement as DPI-independent (would make targets shrink
in physical pixels on scaled monitors and contradicts how pointer speed behaves
across monitors); scale the target by DPI only for drawing and keep the layout
unscaled (rejected: then hit testing and the clamp disagree with what is drawn).

### Rebuild the surfaces on a retarget instead of resizing them

On a monitor change the two `Surface`s are dropped and recreated at the new work
area size, the window is moved with `SetWindowPos(SWP_NOACTIVATE | SWP_NOZORDER)`,
the target is re-placed, and the backdrop is recaptured if capturing. Resizing in
place would need a second paint path (resize the DIB, re-select, reallocate the
HUD text surface, re-clamp the layout) whose only difference from the startup path
is risk — and the startup path is the only one with acceptance evidence behind it.

Trade-off: a monitor change costs two `CreateDIBSection` allocations plus the
`CreateFontW` HUD font survives untouched; a few milliseconds, on an event that
happens when the user is not training.

### Handle `WM_DISPLAYCHANGE` and `WM_DPICHANGED` on the lock-free prelude

Both messages arrive while the window is alive and both require a rebuild, which
calls `SetWindowPos` and `UpdateLayeredWindow` — window operations that re-enter
`wnd_proc`. They therefore join `WM_HOTKEY` in the pre-lock section: a free
function takes the lock, rebuilds, and returns before the outer `try_lock` is
attempted. Handling them inside the locked match would reintroduce exactly the
deadlock that cost a debugging cycle on `WM_CLOSE`.

`WM_DPICHANGED` also carries a suggested rectangle in `lparam`; it is ignored in
favour of the monitor's own `rcWork`, because the suggestion is sized for a window
that fills the monitor, not for the taskbar-clear work area.

### End the session when the effective scale changes, carry it otherwise

A retarget compares the new effective scale with the running session's.
Unchanged (two monitors at the same DPI, or a resolution change at the same scale):
counters, duration and the pause state carry over, and the target is re-placed in
the new work area. Changed (different DPI): the running session is finalized and
stored, and a new session starts on the new monitor — the alternative is a single
stored row whose hits were scored under two different geometry rules, which is
precisely the kind of row the sensitivity stage was added to prevent.

Where a session that has not started (hidden or idle) is retargeted, nothing is
finalized: there is nothing to end.

### Store the monitor DPI in a new nullable column

Schema version 3 adds `monitor_dpi INTEGER`. `sensitivity_scale` continues to hold
the *effective* scale, which is what makes two rows comparable; `monitor_dpi`
makes a row interpretable when the profile-level value is wanted. The migration
follows the version-2 pattern exactly (read `user_version`, add the column if
`PRAGMA table_info` lacks it, write the new version, refuse a newer file without
writing), so there is one migration mechanism, not two.

### Probe the second monitor, and synthesise the display change

The probe already creates an ordinary base window and makes it foreground, so
moving that window to the secondary monitor and showing the overlay proves the
selection rule and the work-area derivation on a monitor at a negative offset —
including a click scored there, which is the only end-to-end proof that the
client-to-screen conversion no longer assumes `left = 0`.

A real display change cannot be produced in a test, so the probe posts
`WM_DISPLAYCHANGE` and `WM_DPICHANGED` to the overlay window and checks the
resulting rebuild: the log line, a surface sized to the current work area, and the
session's survival. That exercises the handler, not the operating system's
notification; the checklist covers the real events.

## Risks / Trade-offs

- **The DPI movement assumption could be wrong** → the effective value is logged
  separately from the profile-level one, so a wrong factor is visible in one log
  line; the checklist verifies it with a physical measurement; correcting it is
  one multiplication in `Scale::at_dpi`.
- **`GetDpiForMonitor` is a `Shcore` call** → it is available on Windows 8.1+ and
  the target is Windows 10/11; a failure falls back to 96 and is logged rather
  than failing the startup.
- **A display change mid-session can end the session** → only when the effective
  scale really changed, which is when the alternative is a corrupt row; the stored
  row is written before the new session starts, so nothing is lost silently.
- **Rebuild cost on monitor switch** → a few milliseconds on an event the user
  caused; the alternative is a second paint path.
- **Device names can change across a driver update** → the name is used to keep a
  session alive across a display change; an unrecognised name simply costs one
  session ended and restarted, never a crash.
- **Synthetic `WM_DISPLAYCHANGE` may not resemble a real one** → the probe checks
  the handler's effect, and the checklist does the real unplug/rescale pass.

## Migration Plan

1. `src/win/sys.rs`: monitor enumeration, per-monitor work area and DPI, DPI
   awareness result; `work_area()` removed once no caller remains.
2. `src/display.rs` + unit tests: monitor choice and DPI correction, no Win32.
3. `Session` and `Placement` accept a replacement work area; the overlay grows a
   `retarget` path used by both startup and display changes.
4. Storage: schema 3 with `monitor_dpi`.
5. Probe checks, then the documentation and the checklist.

Rollback: the change is additive except for `SPI_GETWORKAREA`; reverting the
commit restores primary-only behaviour with no data migration back, because
version-3 databases remain readable by version 2 code except for the extra column,
which that code does not require. A database written by the new build must not be
opened by a build older than this change: it would report
`store_version_unsupported found=3 supported=2` and refuse to write, which is the
intended behaviour of the existing guard.

## Open Questions

- Whether the tray should offer an explicit "train on this monitor" override for
  the case where the foreground window is not the monitor the user is looking at.
  Not needed for the rule above to be correct, and better decided after a human
  has used it on the two-monitor machine.
- Whether the backdrop should be skipped entirely on a monitor where the snapshot
  is measurably more expensive (for example a 4K portrait panel). Deferrable: the
  cost is measured per entry and logged; a slow monitor is visible in the log
  before it is worth a rule.

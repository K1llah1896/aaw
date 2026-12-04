# Windows 11 acceptance record — overlay PoC

First recorded run of the overlay PoC on the acceptance machine.

## Environment

| Field | Value |
| --- | --- |
| Date | 2026-12-04 |
| Windows edition | Windows 11 Pro |
| Windows version | 26H2, build 26300, x64 |
| Monitor 1 | 2560x1080 at (0,0), primary, scaling 100% |
| Monitor 2 | 1080x1920 at (2560,-626), portrait, scaling 100% |
| Work area used by the overlay | (0,0)-(2560,1032) |
| DPI awareness | per-monitor v2, requested by the process at startup |
| Build used | `x86_64-pc-windows-gnu` debug build, cross-compiled from WSL; see `docs/poc/build.md` |
| Shortcuts | `Ctrl+Alt+Shift+A` show/hide, `Ctrl+Alt+Shift+P` pause/resume |

Hotkey survey on this machine before the run, via `RegisterHotKey`:

| Candidate | State |
| --- | --- |
| `Ctrl+Alt+P` | taken by another application |
| `Alt+Shift+A` | taken by another application |
| `Ctrl+Alt+A`, `Ctrl+Alt+Shift+A`, `Ctrl+Alt+Shift+P`, `Ctrl+Alt+F9`, `Ctrl+Alt+F10` | free |

The PoC therefore uses the `Ctrl+Alt+Shift` prefix. An overlay that cannot claim
its shortcuts refuses to start and names the failing shortcut, rather than
running with a partial shortcut set.

## Automated evidence

```powershell
poc-verify.exe --log C:\Users\<user>\AppData\Local\Temp\poc-probe.log
```

Result: `probe summary passed=31 failed=0`, exit code 0.

Checks that passed, grouped by requirement:

| Requirement | Checks |
| --- | --- |
| 1. Overlay visibility on ordinary windows | `overlay-window-created`, `overlay-starts-hidden`, `overlay-window-styles` (ex style `0x8080088` = layered, topmost, no-activate, tool window), `shortcut-shows-overlay`, `overlay-above-foreground-window`, `overlay-covers-work-area` (`(0,0,2560,1032)` matching the work area), `overlay-surface-painted` (11328 non-transparent pixels in the layered surface) |
| 2. No activation or focus stealing | `base-window-is-foreground`, `foreground-retained-on-show`, `shortcut-owned-by-overlay` (the probe's own registration is refused with `0x80070581`, proving the overlay owns it) |
| 3. Pointer interaction limited to interactive content — **superseded**, see "Classic training" below | `overlay-hittest-target-is-client` (`WM_NCHITTEST(960,516)=1`), `overlay-hittest-gap-is-transparent` (`WM_NCHITTEST(960,676)=-1`), `overlay-windowfrompoint-target-is-overlay`, `overlay-windowfrompoint-gap-below-overlay`, `overlay-counts-target-click`, `overlay-falls-through-gap-click`, `logged-layout-matches-model` |
| 4. Global shortcut control | `overlay-registered-shortcuts`, `shortcut-shows-overlay`, `shortcut-hides-overlay` |
| 5. Stops intercepting input when inactive | `pause-shortcut-toggles-pause`, `paused-overlay-stays-visible`, `paused-overlay-hittest-is-transparent`, `paused-overlay-ignores-clicks`, `resume-shortcut-restores-input`, `resumed-overlay-hittest-is-client`, `resumed-overlay-counts-target-click`, `hidden-overlay-hittest-is-transparent` |
| Lifecycle cleanup | `overlay-exits-on-close`, `shortcuts-unregistered-on-exit`, `shortcut-released-on-exit`, `overlay-process-logged-exit` |

`WindowFromPoint` is the lookup the input system itself uses, so
`overlay-windowfrompoint-gap-below-overlay` (`WindowFromPoint(960,676)` resolved
to the application window, not the overlay) is direct evidence that a click
outside the targets is routed to the window below.

That evidence describes the PoC contract and is now **superseded**: the Classic
phase routes pointer input from the capture state instead, so a gap click while
a session runs belongs to the overlay and is recorded as a miss. The same
evidence still holds for the states where it matters most — paused and hidden —
and the Classic run replaced the three gap checks with
`overlay-hittest-gap-is-client`, `overlay-windowfrompoint-gap-is-overlay` and
`session-counts-gap-click-as-miss`.

The observed layout on this machine: targets at `(960,516)` and `(1600,516)`,
radius 42, inside work area `(0,0,2560,1032)`.

### On-screen confirmation

With the overlay visible over the real desktop, sampling the screen buffer gave:

| Point | Pixel | Meaning |
| --- | --- | --- |
| `(960,516)` | `R255 G255 B255` | white target centre |
| `(940,516)` | `R204 G73 B60` | target body |
| `(1600,516)` | `R255 G255 B255` | second target centre |
| `(500,300)` | `R37 G65 B49` | desktop content, untouched |

### Browser and editor confirmation

Repeated with two real applications below the overlay, one at a time. Each run
forced the application to the foreground, then toggled the overlay twice with
the overlay's own `WM_HOTKEY` path and read back the foreground window, its
focused child, and the visible-window z-order after every transition.

| Run | Below window | Class | PID | Focused child class | Z-order (overlay vs target) | Foreground kept |
| --- | --- | --- | --- | --- | --- | --- |
| Browser | `199184` "(1) Home / X - Google Chrome" | `Chrome_WidgetWin_1` | 12832 | `Chrome_WidgetWin_1` | `2` vs `8`, overlay above | yes, all three phases |
| Editor | `6688436` "empty project" | `Zed::Window` | 26340 | `Zed::Window` | `2` vs `8`, overlay above | yes, all three phases |

Sequence per run, with `overlay-visible` read back each time:

```
initial       visible=True
show/hide #1  visible=False   fg=199184 / 6688436   (unchanged)
show/hide #2  visible=True    fg=199184 / 6688436   (unchanged)
```

`focused-child-class` stayed the application's own child window on every read,
which is why the overlay never received the keyboard: an overlay that activated
itself would have made the focused child the overlay or nothing at all.

Two limits of this run, stated plainly:

- The overlay's own `WM_HOTKEY` message path was used to toggle, not a
  synthesized keystroke chord (synthesized chords were unreliable here and the
  probe cannot tell a lost chord from a lost window). The OS-level chord itself
  was confirmed once by a human pressing `Ctrl+Alt+Shift+A`, logged as
  `hotkey_received id=1` followed by `state visible=1`.
- The human click that the log recorded is on a target, not outside one:
  `hit target=0 x=976 y=506 hits=1`, 19 px from the target centre at
  `(960,516)` with radius 42, so the hit-test geometry is right. A human click
  in a gap between targets has not been performed yet; the pass-through evidence
  for gaps is the automated `WM_NCHITTEST` / `WindowFromPoint` routing above.

## Scenario results

| # | Scenario | Result | Evidence |
| --- | --- | --- | --- |
| 1 | Overlay shows above an ordinary desktop window | pass | automated checks above, on-screen pixel sampling over the live desktop, and the overlay scanning above both Chrome and Zed in z-order at the same time |
| 2 | Overlay does not activate or steal foreground focus | pass | `foreground-retained-on-show`, unchanged foreground id across hide and show, and the below application's own child window still focused in both the browser and editor runs |
| 3 | Pointer interaction limited to interactive content | pass, contract superseded by Classic | `WM_NCHITTEST` and `WindowFromPoint` routing; click bookkeeping; a human click on a target logged as `hit target=0`. The target-only routing is replaced by capture-state routing; see "Classic training" |
| 4 | Global shortcut control | pass | `shortcut-shows-overlay`, `shortcut-hides-overlay` |
| 5 | Stops intercepting input when inactive | pass | pause/hide routing checks, `overlay-exits-on-close`, `shortcut-released-on-exit` |

Not yet covered in this record, and tracked in
`docs/poc/visibility-focus-checklist.md`:

- a physical mouse click outside the targets, performed by a human, with a real
  browser and a real editor below (the human click recorded so far landed on a
  target; the gap case is proven only by automated routing);
- multiple monitors at different scale factors: this machine has two monitors
  but both at 100%, so mixed-scale behaviour is unverified;
- Windows 10: out of scope for this run and unchanged by these results.

## Defects found and fixed during the run

These are worth carrying into the Classic phase, because each one produced a
silently broken overlay rather than an error:

1. **Re-entrant window operations deadlocked input handling.** Handling
   `WM_HOTKEY` while holding the overlay state lock, then calling `ShowWindow`
   and `UpdateLayeredWindow`, re-entered the window procedure on the same thread
   and blocked on a non-reentrant mutex. The overlay appeared frozen with the
   log stopped mid-transition. Fixed by handling shortcuts, `WM_CLOSE` and
   `WM_DESTROY` outside the lock and using `try_lock` in the window procedure so
   nested messages fall through to the default procedure.
2. **A layered window with no pixels is invisible even when shown.** The first
   implementation rendered once at startup with a fully transparent surface and
   then only called `ShowWindow`, so the overlay never painted anything. Fixed
   by re-rendering and re-presenting the surface on every state change.
3. **The process never exited after `WM_CLOSE`.** Destruction was requested
   while holding the lock, so `WM_DESTROY` fell through to the default procedure,
   the shortcuts were released by the window manager but `WM_QUIT` was never
   posted. Fixed by handling teardown before taking the lock.
4. **Both processes truncating one log file.** The probe and the overlay opened
   the same file and each reset the length, so evidence kept disappearing.
   Fixed by truncating once and appending afterwards.
5. **Shortcut collisions are fatal, and common.** Two of the first candidates
   were already registered by other software on this machine. The PoC now uses
   the `Ctrl+Alt+Shift` prefix and reports the exact shortcut that failed.

## Classic training: capture-state contract replaces target-only pass-through

Recorded 2026-12-04 on the same machine, with the `classic-training` change
applied on top of the PoC.

### What changed

The overlay's pointer contract is now driven by the capture state alone:

| Overlay state | `WM_NCHITTEST` | Pointer arrives at |
| --- | --- | --- |
| capturing (visible, session running) | `HTCLIENT` everywhere in the work area | overlay; the click is a hit or a miss |
| paused (visible, session suspended) | `HTTRANSPARENT` | window below |
| hidden | window is hidden | window below |

Consequences worth stating plainly, because the earlier record says the
opposite: **while a session runs, a click in a gap between targets is recorded
as a miss and does not reach the application below.** That is what makes an
accuracy figure possible at all. Pause (shortcut, or a foreground change) and
hide both restore pass-through immediately.

### Automated evidence

```powershell
poc-verify.exe --log C:\Users\<user>\AppData\Local\Temp\poc-classic.log
```

Result: `probe summary passed=49 failed=0`, exit code 0. The nine checks added
or replaced for this phase:

| Check | Observed value |
| --- | --- |
| `overlay-hittest-gap-is-client` | `WM_NCHITTEST(40,992)=1` |
| `overlay-windowfrompoint-gap-is-overlay` | `WindowFromPoint(40,992)` resolved to the overlay window |
| `session-counts-gap-click-as-miss` | the gap click logged as `miss x=40 y=992 hits=0 misses=1` |
| `hud-updates-with-session` | HUD region hash changed after the first hit |
| `overlay-backdrop-blurs-while-capturing` | 2603107 backdrop pixels outside targets and HUD |
| `paused-overlay-drops-backdrop` | 0 backdrop pixels while paused |
| `resume-restores-backdrop` | a fresh snapshot was taken on resume |
| `blur-disabled-paints-only-targets-and-hud` | `backdrop=0 target=5664 hud=32736` with `overlay.blur=false` |
| `hidden-overlay-clears-surface` | `paint_state visible=0 ... nonzero_pixels=0` |

### Backdrop snapshot latency

The backdrop is a snapshot, not a live filter, so it costs time once per entry
into capturing:

| Stage | Release build (four runs) |
| --- | --- |
| Screen grab (`StretchBlt` to 1/4 scale) | 27-48 ms |
| Three-pass box blur of the 1/4-scale image | 12-13 ms |
| Scale to full size, dim, premultiply | 62-64 ms |
| **Total on entry to capturing** | **104-125 ms** |

The result is above a single 60 Hz frame, so the design's paint-first fallback is
in use: the target and HUD are presented first, the backdrop is captured after
that frame is on screen, and the blur appears in the frame that follows. The log
shows the order:

```
t=151 session_start started_at_ms=1796355090123 blur=1
t=165 paint_state visible=1 capturing=1 paused=0 ... target_pixels=5664 backdrop_pixels=0 hud_pixels=32736
t=291 backdrop_captured scale=4 radius=10 passes=3 grab_ms=48 blur_ms=12 compose_ms=64 elapsed_ms=125
t=307 paint_state visible=1 capturing=1 paused=0 ... target_pixels=6077 backdrop_pixels=2603107 hud_pixels=32736
```

So the user sees the target cost-free and the desktop blurs in ~0.13 s later,
instead of staring at an unchanged desktop for that long. Debug builds take
~1120 ms and are not used for judging feel. The blur is therefore visible
evidence of an active session that arrives slightly after the session starts,
not an instantaneous effect.

### Session, metrics and persistence

One probe session, with the log lines as recorded:

```
t=275 backdrop_captured scale=4 radius=10 passes=3 grab_ms=38 blur_ms=12 compose_ms=64 elapsed_ms=115
t=275 session_start started_at_ms=1796354990372 blur=1
t=275 target x=1119 y=535 r=42
t=701 target x=2475 y=666 r=42
t=783 pause reason=shortcut
t=1322 target x=407 y=864 r=42
t=1562 target x=1271 y=444 r=42
t=1582 pause reason=foreground
t=1718 session_end mode=classic hits=2 misses=1 accuracy=0.667 duration_ms=884 stored=inserted row=1
```

- Two hits moved the target each time (`x=1119 y=535` to `x=2475 y=666`, and
  later `x=407 y=864` to `x=1271 y=444`), so a hit does not re-present the same
  point.
- One gap click was counted as a miss, giving `accuracy=0.667` for
  `hits=2, misses=1`.
- `duration_ms=884` excludes both paused stretches, which together account for
  roughly 1.4 s of wall-clock time in that session.
- The result landed in SQLite (`stored=inserted row=1`) in the probe's own
  temporary data directory, which the probe sets through
  `AIM_ANYWHERE_DATA_DIR` so an acceptance run never touches the real profile.

### Not covered

- No human has yet clicked a gap on purpose while a session runs. The gap miss
  is proven by the probe's injected click; the human checks stay in
  `docs/poc/visibility-focus-checklist.md`.
- The backdrop is a snapshot, so scrolling or moving a window below during a
  session leaves a stale image behind the blur. That is the accepted trade for a
  one-off 115 ms cost; a live filter would need composition the layered window
  cannot do per-pixel.
- Mixed-DPI monitors remain unverified, as before.

## Tray residency: no console, one instance, one exit path

### What changed

`aim-anywhere.exe` is now a GUI-subsystem binary: it returns the prompt
immediately and keeps running, writes diagnostics to
`%LOCALAPPDATA%\aim-anywhere\aim-anywhere.log`, shows a notification icon, and
refuses to start twice. The tray menu and the two shortcuts feed one
`enum Command`, and `WM_CLOSE` and the tray's Exit run the same shutdown: end and
store the session in progress, unregister both shortcuts, remove the icon, then
quit. The tray's blur toggle is also the first preference the application ever
writes back.

### Automated evidence

`poc-verify.exe` now runs 58 checks and passes all of them, exit `0`
(`probe summary passed=58 failed=0`), in 6.5-6.8 s of wall-clock time:

```
probe summary passed=58 failed=0
```

The nine checks added for this phase, with their recorded detail:

| Check | Detail |
| --- | --- |
| `second-instance-exits` | `exit=Some(0) start_lines=1 (was 1)` |
| `second-instance-keeps-shortcuts` | `Ctrl+Alt+Shift+A still owned: Hot key is already registered. (0x80070581)` |
| `tray-window-created` | the `aim-anywhere-tray` window exists |
| `tray-icon-installed` | `the shell accepted the notification icon` |
| `tray-menu-actions-logged` | the tray item produced `command source=tray name=toggle_show` |
| `tray-toggle-hides-overlay` | the same item hid the overlay again |
| `tray-menu-resumes-training` | a third press re-showed it and started a new session |
| `exit-finalizes-session` | `exit=Some(0) session_end_before_exit=true stored=true` |
| `tray-icon-removed-on-exit` | `the exit path removed the notification icon` |

Tray items are exercised by posting `WM_COMMAND` with the menu id to the tray
window, which is what `TrackPopupMenu` posts for a click; the menu itself is not
driven (see "Not covered").

The backdrop is measurably there: sampling three screen points with
`GetPixel` before and after the overlay starts capturing shows the desktop
darkened behind the targets, roughly the `BACKDROP_DIM` factor:

| Point | Before | While capturing |
| --- | --- | --- |
| (300, 900) | `r=11 g=11 b=11` | `r=9 g=9 b=9` |
| (2200, 200) | `r=40 g=44 b=52` | `r=22 g=25 b=28` |
| (1280, 1000) | `r=40 g=44 b=52` | `r=25 g=27 b=30` |

### Defect found during this phase

The box blur subtracted past the start of its accumulator buffer. Release builds
wrapped the subtraction and produced plausible-looking colours, so the first
`58/58` run was a false pass; debug builds panicked at
`src/win/overlay.rs:1480: attempt to subtract with overflow` right after the
first `paint_state` with `backdrop_pixels=0`, which killed the overlay and took
nine later checks down with it. The blur now lives in `src/blur.rs` with a real
prefix-sum (`accumulate` writes `position + 1`, `prefix_sums` sums the row, and
`average` subtracts two sums of the same row) and five unit tests, including a
uniform image that must survive unchanged and a 1-pixel image with radius 40.

### Manual checks added to the checklist

`docs/poc/visibility-focus-checklist.md` gains these items; they need a human,
because the probe cannot see an icon in the notification area or an Explorer
restart:

- The tray icon is present after launch, with no window and no console.
- All five menu items are present and do what they say.
- Pause/Resume is greyed out while the overlay is hidden.
- Toggling blur while capturing changes the screen immediately, survives a
  restart, and leaves the rest of `config.json` alone.
- After exiting from the tray, `Ctrl+Alt+Shift+A` can be claimed by another
  program (proving the shortcuts were released).
- Restarting Explorer (`taskkill /F /IM explorer.exe` then starting it again)
  brings the icon back.

### Not covered

- No human has right-clicked the tray icon yet; the menu layout, the greyed
  items and the checkmark are unobserved. The probe proves the handlers, not the
  rendering.
- The restart-Explorer path (`TaskbarCreated`) is implemented but unexercised
  here; only the reinstall code path itself is reviewed.
- The message box for a second instance was observed by the probe only in
  headless mode (suppressed), not as a dialog a human dismisses.

## Sensitivity projection

### What changed

A `sensitivity` section in `config.json` names one active profile, and that
profile's scale now drives the geometry: the target radius and the minimum
separation between targets both come from `target_degrees x pixels_per_degree`.
The HUD gains a `cm/360` line while a profile is active, the stored row gains the
scale it trained at, and the database moves to schema version 2 with an in-place
migration. No pointer gain, cursor visibility or injected input changed: the
scale is a drawing transform, never an input transform, so a click at
screen position *p* is still scored at *p*.

### Automated evidence

`poc-verify.exe` now runs 61 checks and passes all of them
(`probe summary passed=61 failed=0`). The three added for this phase, with their
recorded detail from the release build:

| Check | Detail |
| --- | --- |
| `profile-scales-target-and-hud` | `profile radius=63 px_per_degree=104.99 cm360_hash=f1db58e5f4e6a66c` vs `default radius=42 px_per_degree=70.00 cm360_hash=a861a3aa094b8b3c` |
| `profile-removal-restores-default-geometry` | `radius=42 px_per_degree=70.00` |
| `stored-row-carries-session-scale` | `rows=1 sensitivity_scale=Some(104.98687664041995) hits=1 misses=0` |

The pair is two overlays, each in its own throwaway data directory: one whose
`config.json` holds `{"dpi": 1600, "cm_per_360": 60}`, one with the built-in
scale. Both run with `overlay.blur` off, and the `cm/360` line is identified by
hashing the pixels in its rectangle rather than by counting HUD pixels.

Two false signals had to be removed before that comparison meant anything, and
both are worth recording because each one looked like a pass:

- **Pixel counts cannot see a line.** The HUD panel covers the same rectangle
  whether it holds three lines or four, so `hud_pixels=42656` in both runs. The
  first version of this check compared pixel counts and failed for that reason;
  the `hud_sens_hash` field exists because of it.
- **A backdrop makes any two frames differ.** With the blur on, the pixels behind
  the panel come from whatever is on the desktop, so two runs hash differently
  even if neither drew a line. Turning the backdrop off for this pair makes the
  panel a constant colour, and the hash then isolates the drawn glyphs.
- **A target can sit on the line.** Targets are placed anywhere in the work area,
  including over the HUD, and one landing on the cm/360° rectangle changed that
  region's hash for the wrong reason — it produced three different "profile"
  hashes over consecutive runs before this was noticed. The probe now clicks the
  target away from the line first, since a hit re-presents it elsewhere.

With all three removed the numbers are stable: four runs — two release, one
release repeat, one debug — report `cm360_hash=7e25c70724310713` for the profile
and `cm360_hash=50f7af806c68e045` for the default, and the debug and release
builds agree digit for digit. That is what makes the difference evidence of the
line rather than of the desktop.

The stored row is read back with the library's own store, not scraped from the
log: `104.98687664041995` is what `60 cm/360° at 1600 DPI` works out to, and it
is the value a later session can be compared against.

### The documented example, on the machine

`docs/config.md` carries a hand-worked example (1600 DPI, sensitivity `1.0`,
`yaw = 0.022`, FOV `106.26`) with the line it predicts. Starting the release
build with exactly that `config.json` and a throwaway
`AIM_ANYWHERE_DATA_DIR` produced:

```
t=2 start pid=23848
t=5 settings blur=1 path=C:\Users\Public\aw-sens\config.json
t=44 profile_active name=cs2 cm_per_360=26.0 pixels_per_degree=45.45 screen_degrees=56.3 view_fraction=0.53
```

which is byte-for-byte the line the document predicts, from the numbers it shows
the arithmetic for.

The clamp path was run the same way, with `cm_per_360` set to `300`:

```
t=48 profile_active name=wide cm_per_360=300.0 pixels_per_degree=524.93 screen_degrees=4.9 view_fraction=none
t=55 scale_limited reason=maximum pixels_per_degree=524.93 radius=172
```

`0.6° x 524.93 = 315 px` is wider than one sixth of the 1032 px work area, so the
radius is clamped to `172` and the clamp is logged rather than silently applied.
The same run shows `view_fraction=none`: the profile states no FOV, so the
fraction of the view the screen covers is not known and is reported as unknown
rather than guessed.

### Not covered

- No human has looked at the `cm/360` line on screen. The evidence is the hash of
  the drawn pixels, which proves something was drawn but not that the reader can
  read it; a legibility check belongs in
  `docs/poc/visibility-focus-checklist.md`.
- The `1 count = 1 pixel` mapping assumes the default Windows pointer speed with
  "enhance pointer precision" off. Neither is verified here, and the application
  cannot read the correct value: a profile entered on another setting is wrong by
  that factor.
- Mixed-DPI monitors remain unverified on hardware: the correction is unit-tested
  and logged, and the manual checklist has a step for it, but this machine runs
  both monitors at 100%.
- The migration is tested against a constructed version-1 database, not against a
  copy of one produced by the previous release build.

## Display adaptation: one monitor at a time, DPI-correct geometry

### What changed

- The overlay no longer covers only the primary work area. On every show it
  reads the monitor list with `EnumDisplayMonitors` (name, work area in physical
  pixels, DPI, primary flag) and occupies the monitor holding the foreground
  window, falling back to the monitor under the pointer and then to the primary
  one.
- Display identity is the device name, not the enumeration index, because the
  enumeration order is not stable across boots.
- The work area is the monitor's own `rcWork`, so a monitor placed left of the
  primary one yields negative coordinates and the geometry follows.
- Targets are sized with the profile scale corrected for the monitor DPI
  (`effective_pixels_per_degree = pixels_per_degree x dpi / 96`); the profile
  value stays the reference-DPI number and both are logged.
- `WM_DISPLAYCHANGE` and `WM_DPICHANGED` are absorbed while resident: the overlay
  re-reads the monitors and re-targets in place. A change that alters the
  effective scale ends the running session and stores it; one that does not
  keeps it, so a single row never mixes two geometries.
- Stored rows gained a `monitor_dpi` column (schema 3). A version-2 database is
  migrated in place; its existing rows read back with `monitor_dpi = NULL`.
- The DPI-awareness request is logged (`dpi_awareness context=per-monitor-v2`)
  so a silently-unaware process is visible in the log rather than inferred from
  wrong coordinates.

### Automated evidence

Debug and release probe runs, `probe summary passed=68 failed=0`, exit 0. The values below are from the release run (the debug run passes the same 68 with different random target positions):

| Check | Observed |
| --- | --- |
| `secondary-monitor-present` | `monitors=2 (\\.\DISPLAY2*@96 \\.\DISPLAY1@96)` |
| `overlay-follows-foreground-monitor` | `to=\\.\DISPLAY1/96 window=(2560,-626,3640,1246) expected=2560,-626,3640,1246` |
| `target-inside-secondary-work-area` | `target=(3307,383) r=42 area=Rect { left: 2560, top: -626, right: 3640, bottom: 1246 }` |
| `session-counts-secondary-monitor-click` | `posted a click at (3307, 383) on \\.\DISPLAY1` |
| `display-change-absorbed` | `reason=displaychange sent=0 overlay_still_visible=true session_ended=false rect=2560,-626,3640,1246` |
| `dpi-change-absorbed` | `reason=dpichanged sent=0 overlay_still_visible=true session_ended=false rect=2560,-626,3640,1246` |
| `stored-session-records-monitor-dpi` | `rows=2 last_dpi=Some(96) last_scale=Some(70.0)` |

The overlay's own log for that run:

```
t=24 monitor index=0 device=\.\DISPLAY2 dpi=96 primary=1 work=0,0,2560,1032
t=24 monitor index=1 device=\.\DISPLAY1 dpi=96 primary=0 work=2560,-626,3640,1246
t=24 monitor_chosen index=0 device=\.\DISPLAY2 dpi=96 primary=1 work=0,0,2560,1032
t=2327 display_changed reason=show from=\.\DISPLAY2/96 to=\.\DISPLAY1/96 work=2560,-626,3640,1246 dpi=96 effective_pixels_per_degree=70.00 session=idle
t=3354 display_change_seen reason=displaychange current=\.\DISPLAY1
```

`paint_state … rect=2560,-626,3640,1246 surface=1080x1872` confirms the layered
surface was reallocated for the portrait monitor rather than reused.

### Backdrop latency after the change

Both monitors are 100% scaled here, so the backdrop is taken at the same
downsample factor as before. Release: `41/12/67/122`,
`32/13/66/112`, `33/10/51/95`. Debug: `36/121/164/322`, `26/120/164/311`,
`24/92/125/242`. Re-targeting to another monitor rebuilds the snapshot, which is
why the 1080x1872 surface costs about the same as the 2560x1032 one at this
scale.

### Defect found during this phase

`WM_DPICHANGED` could not be synthesized the obvious way, and the probe silently
did not test it. Posting it fails with `ERROR_MESSAGE_SYNC_ONLY` (0x80070487):
it is a synchronous-only message that carries a `RECT*`. Sending it with a null
pointer returns 0 but is dropped before dispatch, so the check read as a failure
of the overlay rather than of the probe. The probe now posts `WM_DISPLAYCHANGE`
and *sends* `WM_DPICHANGED` with a real suggested rectangle, and reports the
handler's result (`sent=…`) in the check detail. Worth recording because a
synthetic message that never arrives looks exactly like a handler that ignores
it.

### Not covered

- Both monitors on this machine are 100% scaled, so the DPI correction is
  verified by unit tests (`a_scale_is_corrected_for_the_monitor_dpi`) and by the
  logged `effective_pixels_per_degree`, not by observing a target on a monitor at
  another scaling factor. The manual checklist gained a step for that.
- No monitor was physically unplugged during the run. Removal is covered by the
  same `handle_display_change` path that the synthetic display change exercises,
  but the "the occupied monitor disappeared" branch was not observed on hardware.
- The display-change handler is exercised with synthetic messages and with the
  real `WM_DISPLAYCHANGE` Windows sends when the probe moves its own window; a
  real resolution change or scaling change made in Settings was not performed
  during the automated run.
- Orientation changes (rotating a portrait monitor) and per-monitor scaling
  changes are covered by the same code path but not by a recorded run.

## Runtime resilience: containment, budgets and boundaries

### What changed

- A failure inside either window procedure (overlay and tray) is caught where it
  happens: the session ends with `reason=panic`, the overlay window stays alive,
  the surface is cleared, and the shortcuts keep working. Panic location and
  message reach the log through `wnd_proc_panic location=… message=…`.
- The state lock is no longer treated as fatal when it is poisoned. Every access
  recovers the value instead of silently doing nothing, which is what the old
  `if let Ok(app) = app.lock()` pattern did after any panic: the application
  stayed alive but became mute.
- The foreground listener is now kept and released. If `SetWinEventHook` fails,
  the application says so (message box naming both shortcuts) and keeps running
  instead of silently losing auto-pause.
- The event log rotates on its own write path at 1 MiB instead of only being
  emptied at startup, so a resident process cannot grow the file past the budget
  and a busy session is never truncated mid-run.
- Input boundaries are covered: the last pixel inside the work area is counted
  once, and a point one pixel outside it is not the overlay's.
- Resource budgets are checked rather than assumed: ten show/hide cycles, then
  an idle sample.

### Automated evidence

`poc-verify.exe` now reports 76 checks, all passing in one debug run
(`probe summary passed=76 failed=0`) and one release run (same result).

| Check | Debug | Release |
| --- | --- | --- |
| `click-on-work-area-edge-counted-once` | `edge=(3639, 1245) lines=1 (was 0)` | same |
| `click-outside-work-area-not-ours` | `WindowFromPoint(3640, -526)=983286 overlay=1901740` | same, `overlay=2295056` |
| `panic-contained-keeps-running` | `panic_lines=1 window_alive=true`, `wnd_proc_panic location=src/win/overlay.rs:855:9` | same |
| `panic-contained-ends-session` | `session_end=reason=panic paint_cleared=true shortcut_after_panic=true` | same |
| `panic-hook-inert-when-unset` | `message_id=49758 panic_lines=0 window_alive=true` | same |
| `gui-resources-stable` | `gdi 10->10 (+0) user 5->5 (+0) cycles=10` | `gdi 6->6 (+0) user 5->5 (+0)` |
| `working-set-stable` | `65208 -> 65384 KiB (+176 KiB)` over cycles 3-10 | `59744 -> 59756 KiB (+12 KiB)` |
| `idle-cpu-negligible` | `processor time grew 0 ms over 3 s hidden` | same |

The containment check is deliberately hostile: the test message panics while the
state lock is held, so the pass also proves the poisoned-lock recovery works. The
following shortcut press is the evidence - a mute application would swallow it.

Log rotation was also observed on the real machine, because a unit test alone
would not show the Windows file-sharing behaviour. A 1,200,000-byte log was put
in place, the overlay started with `AIM_ANYWHERE_POC_LOG` pointing at it: the file
became `rot.log.old` (1,200,000 bytes, unchanged) and a fresh `rot.log` began with
`t=1 start pid=…`. The in-run rotation is covered by `cargo test log`, which runs
in the Linux CI job because the writer is platform-neutral.

### Defect found during this phase

None in the shipped behaviour, but one design assumption was wrong in a way worth
recording. The log writer was moved from `src/win/log.rs` to `src/log.rs` during
this phase: the rotation rules are pure file handling, and leaving them under
`cfg(windows)` would have meant the four rotation tests never ran in CI (the
logic job is Linux). The module boundary, not the logic, was the defect.

### Not covered

- Only ten cycles were measured. A leak that shows up after hundreds of
  show/hide cycles would not be caught by this probe; the manual checklist gained
  an hour-long residency step for that.
- `foreground_watch_failed` was not reproduced: the hook installs on this
  machine. The degraded path (message box plus continued running) is exercised by
  unit test only (`the_degraded_watch_notice_names_both_shortcuts`).
- The panic test uses a private window message, not a real fault in a real code
  path. It proves the guard boundary works; it does not prove that every failure
  mode lands inside it (an abort in a graphics driver, for example, cannot be
  caught).
- Processor-time sampling comes from `GetProcessTimes` on a hidden overlay; a
  timer or a polling loop that only fires while visible would not be seen here.

## Session history: review and export what was trained

### What changed

- The tray menu gained two items: 训练记录… opens a window listing every stored
  session (newest first), and 导出训练记录 writes `sessions.csv` next to the
  database and opens it.
- The list is one `LISTBOX` inside an ordinary top-level window, filled from the
  database connection the overlay already holds. Nothing is re-read at display
  time and nothing is cached between openings.
- Rows this build cannot interpret are shown rather than hidden: a missing
  accuracy, reaction time, scale or DPI prints as `-` instead of a guessed value.
  An empty store and an unreadable store each get a sentence, not an empty box.
- Reviewing is read-only. Opening the list and exporting it twice leaves the
  database's bytes and `config.json` untouched - measured by comparing both
  before and after, not assumed.
- A session running when the window opens is paused by the existing
  foreground-change rule, not ended. Closing the window does not resume it.
- Two supporting changes were needed in the resident runtime: a foreground
  assertion for the same window is now ignored (applications that re-assert
  themselves many times a second would otherwise keep a session paused for no
  reason the user can see), and `pause reason=foreground` now names the window
  handle and class so the log says which application interrupted training.

### Automated evidence

`poc-verify.exe` now reports 88 checks, all passing in one debug run and one
release run (`probe summary passed=88 failed=0` both times). The history section
drives its own overlay with a throwaway `AIM_ANYWHERE_DATA_DIR`:

| Check | Debug detail |
| --- | --- |
| `history-export-writes-csv` | `rows=2 file_lines=3 matches_formatter=true`, header `started_at,mode,hits,misses,accuracy,mean_reaction_ms,duration_ms,sensitivity_scale,monitor_dpi` |
| `history-export-replaces-previous` | a stale `sessions.csv` was seeded first: `seeded=true stale_present=false` |
| `history-window-opens` | `list_rows=2 stored_rows=2`, `history_shown window=… rows=2 state=rows` |
| `history-lists-newest-first` | `first="2026-12-04 17:36  classic  1/2  准确率 33%  反应 490 ms  0:00  70.0 px/deg  96 dpi  3 次尝试"`, `second="… 0/1  准确率 0%  反应 - … 1 次尝试"`, `distinct=true` |
| `history-reuses-its-window` | `windows=1 handles=2 shown=true` |
| `history-pauses-running-session` | `running=true paused=true sessions_ended=0` |
| `history-close-keeps-paused` | `closed=true resume_lines=0 still_paused=true` |
| `history-read-is-read-only` | `database_bytes=12288 unchanged=true config_created=false` |
| `history-export-keeps-shortcuts-working` | `Ctrl+Alt+Shift+A answered after the export` |
| `history-export-with-no-sessions` | `exported=true lines=1` (header only) |
| `history-empty-is-stated` | `rows=0 state=empty`, body `还没有训练记录。按 Ctrl+Alt+Shift+A 显示叠加层开始训练。` |
| `history-unavailable-is-stated` | `stage=read error=no database open`, body `训练记录暂时无法读取。原因见日志：no database open` |

The window's contents are read back from the control itself (`LB_GETCOUNT` and
`LB_GETTEXT`), and each line is compared with `history::format_row` for the row
read straight out of the database, so the check is about what is on screen and
not about what the program believes it wrote. The two training sessions differ by
a recorded hit, because a stray click on the desktop can add a miss to either of
them but cannot remove a hit.

### Defect found during this phase

The history window did not become the foreground window when opened from the
tray: `SetForegroundWindow` from a process that is not already foreground is
*allowed* but ignored on this machine, so no `EVENT_MIN_FOREGROUND` arrived and a
running session kept capturing clicks behind the window. The window now raises
itself through `AttachThreadInput` (`BringWindowToTop`, then
`SetForegroundWindow`) and logs `history_activated window=… attached=true
raised=true`. This is not a hypothetical: the first run of the phase reported
`history-pauses-running-session (running=true paused=false sessions_ended=0)`.

The phase also exposed how much the automated checks depended on the probe's own
window staying in front. Weixin (class `Qt51514QWindowIcon`) owns
`Ctrl+Alt+A` and WeCom (`WeWorkWindow`) takes the foreground when it is invoked,
so a synthetic `Ctrl+Alt+Shift+A` could steal the foreground mid-run and pause
training for reasons that have nothing to do with the product. Six runs in a row
failed in six different places before that was understood. The probe now
re-streams its own window to the foreground and resumes capture before every
check that needs it, and reports `pause reason=foreground window=… class=…` so a
real interruption is visible in the log rather than guessed at.

### Known limitation

- Row times are formatted with the machine's *current* UTC offset, not the offset
  that applied when the session ran. Across a daylight-saving change, sessions
  recorded on the other side of it are shown one hour off. Fixing it means
  storing the offset per row, which is a schema change and belongs with the
  release-preparation phase rather than here.

### Not covered

- The LISTBOX is filled, with the stock GUI font, at the default size. Its
  legibility at a high DPI scale or at a large row count (thousands of sessions)
  was not measured; the checklist has a manual step for the first two sessions
  only.
- Export opens the file with `ShellExecuteW`'s `open` verb, which needs a
  registered handler for `.csv`. A machine without one shows the
  `history_export_failed stage=reveal` message box; that path was verified by
  code inspection, not by removing the handler.
- Mouse interaction with the list (scrolling, selecting a row) is untouched by
  the probe: it asserts contents and window reuse, not the control's own
  behaviour.

## Known limitations observed

- Packaged Store applications (Notepad on Windows 11) do not expose their window
  from the process that was started, so the probe's `--external` mode could not
  attribute a window to them. Use a classic Win32 application for `--external`.
- GUI applications started from a WSL guest did not produce an attributable
  top-level window in this environment; the overlay itself, started the same
  way, worked normally.
- The pause state dims the targets rather than hiding them, so the on-screen
  pixel count stays non-zero while paused. This is deliberate: the user should
  see where the targets were.
- The shortcut still does nothing when the process is not running, and there is
  no autostart yet. What changed is the diagnosability: the tray icon now shows
  whether the process is up, and a second launch says "已在运行" instead of
  returning silently. This was observed during acceptance and cost time to
  diagnose before the tray existed.
- An elevated foreground window suppresses the shortcut: UIPI blocks hotkeys
  registered by a non-elevated process while an elevated window has focus, and
  the press is swallowed without any notification. Verified as a Windows
  behaviour, not a defect in the overlay; the same press over a normal window
  works. Documenting it because "hotkey stopped working" is otherwise
  indistinguishable from a hung overlay.
- A shortcut already owned by another application makes startup fail loudly and
  name the shortcut. Silence here would be worse than the failure.

## Verdict

Go for the Classic training phase, the sensitivity projection, display
adaptation, the resident runtime and session history (all implemented; see the
sections above). The named browser (Chrome) and editor (Zed)
confirmation is recorded above: the overlay appears above both, takes no focus,
and keeps their focused child window focused across hide and show. The behaviour the
product depends on — a transparent, topmost, non-activating overlay whose
interactive areas take clicks and whose empty areas pass them through — is
demonstrated on the acceptance machine, and the failure modes that could
invalidate a later phase (focus stealing, leaked input interception, stuck
shortcuts) are either proven absent or detected at startup.

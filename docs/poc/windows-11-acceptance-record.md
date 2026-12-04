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
| 3. Pointer interaction limited to interactive content | `overlay-hittest-target-is-client` (`WM_NCHITTEST(960,516)=1`), `overlay-hittest-gap-is-transparent` (`WM_NCHITTEST(960,676)=-1`), `overlay-windowfrompoint-target-is-overlay`, `overlay-windowfrompoint-gap-below-overlay`, `overlay-counts-target-click`, `overlay-falls-through-gap-click`, `logged-layout-matches-model` |
| 4. Global shortcut control | `overlay-registered-shortcuts`, `shortcut-shows-overlay`, `shortcut-hides-overlay` |
| 5. Stops intercepting input when inactive | `pause-shortcut-toggles-pause`, `paused-overlay-stays-visible`, `paused-overlay-hittest-is-transparent`, `paused-overlay-ignores-clicks`, `resume-shortcut-restores-input`, `resumed-overlay-hittest-is-client`, `resumed-overlay-counts-target-click`, `hidden-overlay-hittest-is-transparent` |
| Lifecycle cleanup | `overlay-exits-on-close`, `shortcuts-unregistered-on-exit`, `shortcut-released-on-exit`, `overlay-process-logged-exit` |

`WindowFromPoint` is the lookup the input system itself uses, so
`overlay-windowfrompoint-gap-below-overlay` (`WindowFromPoint(960,676)` resolved
to the application window, not the overlay) is direct evidence that a click
outside the targets is routed to the window below.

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

## Scenario results

| # | Scenario | Result | Evidence |
| --- | --- | --- | --- |
| 1 | Overlay shows above an ordinary desktop window | pass | automated checks above, plus on-screen pixel sampling over the live desktop |
| 2 | Overlay does not activate or steal foreground focus | pass | `foreground-retained-on-show`, unchanged foreground id across show/hide |
| 3 | Pointer interaction limited to interactive content | pass | `WM_NCHITTEST` and `WindowFromPoint` routing; click bookkeeping |
| 4 | Global shortcut control | pass | `shortcut-shows-overlay`, `shortcut-hides-overlay` |
| 5 | Stops intercepting input when inactive | pass | pause/hide routing checks, `overlay-exits-on-close`, `shortcut-released-on-exit` |

Not yet covered in this record, and tracked in
`docs/poc/visibility-focus-checklist.md`:

- a physical mouse click outside the targets, performed by a human, with a real
  browser and a real editor as the applications below (this run used the probe's
  own top-level window as the application below, plus the live desktop for the
  pixel check);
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

## Verdict

Go for the Classic training phase, conditional on the physical click test and
the browser/editor confirmation in the manual checklist. The behaviour the
product depends on — a transparent, topmost, non-activating overlay whose
interactive areas take clicks and whose empty areas pass them through — is
demonstrated on the acceptance machine, and the failure modes that could
invalidate a later phase (focus stealing, leaked input interception, stuck
shortcuts) are either proven absent or detected at startup.

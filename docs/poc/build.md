# Building and running the overlay PoC

This document covers the PoC binaries only: `aim-anywhere` (the overlay) and
`poc-verify` (the automated evidence probe). Nothing here is a product build
pipeline yet.

## What you need

- Rust stable 1.82 or newer.
- Windows 11 x64 to run the binaries. Windows 10 is not covered by this PoC.
- No third-party crates are required for the PoC binaries. The only dependency
  is the `windows` crate, and only for Windows targets.

## Build on Windows (supported path)

```powershell
cargo build --release
```

Outputs:

- `target\release\aim-anywhere.exe`
- `target\release\poc-verify.exe`

Subsequent phases add a proper installer; for now run the executables in place.

## Build from Linux or WSL (cross-compile, verified on the acceptance machine)

The PoC was developed and verified on a Windows 11 x64 machine from a WSL
Arch guest without MSVC Build Tools. That path needs an LLVM MinGW toolchain:

1. Download `llvm-mingw-<version>-msvcrt-ubuntu-xx.xx-x86_64.tar.xz` from
   <https://github.com/mstorsjo/llvm-mingw/releases> and unpack it, for example
   into `~/.local/opt`.
2. That toolchain ships no `libgcc.a` / `libgcc_eh.a`, which the `windows-gnu`
   target expects. Create a shim directory with two links:

   ```bash
   mkdir -p ~/.local/opt/mingw-shim
   ln -sf "$MW/lib/clang/23/lib/windows/libclang_rt.builtins-x86_64.a" ~/.local/opt/mingw-shim/libgcc.a
   ln -sf "$MW/x86_64-w64-mingw32/lib/libunwind.a" ~/.local/opt/mingw-shim/libgcc_eh.a
   ```

   where `MW` is the unpacked toolchain directory.
3. Build:

   ```bash
   rustup target add x86_64-pc-windows-gnu
   PATH="$MW/bin:$PATH" \
   CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER="$MW/bin/x86_64-w64-mingw32-clang" \
   CC_x86_64_pc_windows_gnu="$MW/bin/x86_64-w64-mingw32-clang" \
   RUSTFLAGS="-L $HOME/.local/opt/mingw-shim" \
   cargo build --target x86_64-pc-windows-gnu
   ```

Binaries land in `target/x86_64-pc-windows-gnu/debug/`. WSL can execute them
directly through Windows interop.

This path exists so the PoC could be built on the machine at hand. It is not a
supported release build; release builds use the MSVC toolchain on Windows and
the CI check in `.github/workflows/ci.yml`.

## Running the overlay

```powershell
target\release\aim-anywhere.exe
```

The binary has no console window: started from Explorer, a shortcut, or a shell,
it returns the prompt immediately and keeps running in the background. A tray
icon appears and is the only visible entry point; the overlay itself starts
hidden until you press a shortcut.

| Shortcut | Effect |
| --- | --- |
| `Ctrl+Alt+Shift+A` | show / hide the overlay |
| `Ctrl+Alt+Shift+P` | pause / resume input handling (overlay stays on screen, dimmed) |

`Ctrl+Alt+Shift` is deliberate: `Ctrl+Alt+P` and `Alt+Shift+A` were already
registered by other applications on the acceptance machine, and a conflicting
registration makes the overlay refuse to start.

Right-clicking the tray icon offers the same actions, plus the two that have no
shortcut:

| Tray item | Effect |
| --- | --- |
| Show overlay / Hide overlay | same as `Ctrl+Alt+Shift+A` |
| Pause training / Resume training | same as `Ctrl+Alt+Shift+P`; greyed out while the overlay is hidden |
| Blur the desktop behind targets | toggles `overlay.blur` and writes the choice to `config.json` |
| Open data folder | opens `%LOCALAPPDATA%\aim-anywhere` in Explorer |
| Exit | ends a running session, stores it, releases the shortcuts and removes the icon |

The menu is rebuilt every time it opens, so it always shows the current state
(checkmark on the blur item, pause item greyed out while hidden).

Only one instance runs at a time. Starting it again shows a message box — "已在
运行" — instead of silently doing nothing, and leaves the first instance (and
its shortcuts) untouched. That message box is the answer to the most common
"the shortcut does nothing" report: either the process is gone, or a different
one owns the keys.

Closing the overlay window with `WM_CLOSE` (for example from Task Manager's
window list) is a normal exit. It unregisters both shortcuts, stores the session
in progress, and removes the tray icon. To stop a stuck instance:
`taskkill /F /IM aim-anywhere.exe`.

### Multiple monitors and scaling

The overlay occupies exactly one monitor: the one holding the foreground window
when it is shown. If there is no foreground window it falls back to the monitor
under the pointer, then to the primary one. The window is placed at that
monitor's work area in physical pixels, so a monitor left of the primary one
gets negative coordinates and the geometry still lands on the right screen.

The work area is re-read on every show, and `WM_DISPLAYCHANGE` /
`WM_DPICHANGED` are absorbed while the process is resident: a resolution change
or a monitor being plugged in re-targets the overlay in place. A change that
alters the effective scale (another DPI) ends the running session and stores it
rather than mixing two geometries in one row; a change that leaves the scale
alone keeps the session.

Targets are sized with the profile scale corrected for the monitor DPI:

```
effective_pixels_per_degree = pixels_per_degree x dpi / 96
```

so a 150% monitor draws the same angular size 1.5x larger in pixels. Nothing is
stretched by Windows in the process: the overlay asks for per-monitor-v2
awareness and works in physical pixels, so `GetPixel` and click coordinates
agree with what is on screen.

To check this by hand, drag a window that has focus to the second monitor and
press `Ctrl+Alt+Shift+A`: the overlay should appear there, not on the primary
screen. The probe covers the same path automatically when the machine has a
second monitor (see below).

### Event log

The overlay appends to `%LOCALAPPDATA%\aim-anywhere\aim-anywhere.log`, the same
folder as `config.json` and `sessions.db`. Override the path with
`AIM_ANYWHERE_POC_LOG`. A path that cannot be written is reported as a fatal
error at startup rather than silently ignored, because the log is the evidence
trail for the acceptance record.

Because there is no console, that file is the only place diagnostics survive;
`aim-anywhere.exe` also mirrors every line to stderr, which is a no-op when
nothing is attached but still reaches a debugger or a redirected shell.
`AIM_ANYWHERE_POC_LOG` wins over the profile directory, which is how
`poc-verify` points both processes at one file.

The file is emptied once at startup when it is larger than 1 MiB. The check
happens only on the startup path, so a long-running installation cannot grow
without bound and a busy session can never be truncated mid-run.

Useful lines:

| Line | Meaning |
| --- | --- |
| `start pid=…` | process start |
| `dpi_awareness context=per-monitor-v2` / `dpi_awareness_failed error=…` | the DPI-awareness context the process asked for |
| `monitor index=… device=… dpi=… primary=… work=l,t,r,b` | one line per monitor as reported by `EnumDisplayMonitors`, in physical pixels |
| `monitor_chosen index=… device=… dpi=… primary=… work=…` | which monitor the overlay is about to occupy, and why (the foreground window's) |
| `display_change_seen reason=displaychange\|dpichanged current=…` | a display message arrived while resident |
| `display_change_failed reason=… error=…` | the monitor list could not be re-read; the overlay stays on its current monitor |
| `display_changed reason=… from=<device>/<dpi> to=<device>/<dpi> work=… dpi=… effective_pixels_per_degree=… session=restarted\|ended\|kept\|idle` | the overlay re-targeted to another monitor or absorbed a change in place |
| `hwnd=…` | overlay window handle |
| `hotkeys_registered …` | both shortcuts were claimed |
| `startup_failed reason=hotkey shortcut=… error=…` | a shortcut could not be claimed; the process exits |
| `tray_installed` / `tray_failed stage=window\|icon` | notification icon registered (or why not) |
| `tray_reinstalled reason=taskbar_created` | Explorer restarted; the icon was re-added |
| `command source=hotkey\|tray name=…` | a shortcut or a tray item was applied |
| `session_start … cm_per_360=… pixels_per_degree=… dpi=… effective_pixels_per_degree=… target_degrees=…` | a session began, at which scale on which monitor DPI, and where its first target is |
| `target x=… y=… r=…` | the current target; `r` is the scale-derived radius |
| `profile_active name=… cm_per_360=… pixels_per_degree=… screen_degrees=… view_fraction=…` | the configured sensitivity profile resolved |
| `profile_inactive reason=missing\|unusable parameter=…` | no usable profile; the built-in 70 px/degree scale is in effect |
| `scale_limited reason=minimum\|maximum pixels_per_degree=… radius=…` | a bound clamped the radius the scale asked for |
| `hit …` / `miss …` | click bookkeeping for the current session |
| `pause reason=shortcut\|foreground` | why capture stopped |
| `paint_state … nonzero_pixels=… hud_hash=… hud_sens_hash=…` | the layered surface actually holds pixels; the two hashes cover the hit/accuracy lines and the cm/360° line separately |
| `backdrop_captured … elapsed_ms=…` | the desktop snapshot behind the targets was taken and blurred |
| `settings_written blur=… path=…` | the tray toggle changed the stored preference |
| `session_end mode=… hits=… misses=… dpi=… stored=…` | a session ended, on which monitor DPI, and whether it reached the database |
| `exit reason=close\|tray session_ended=…` | shutdown path |
| `hotkeys_unregistered tray_removed=…` | shortcuts and icon released |
| `process_exit …` | normal shutdown |

### Headless mode

`AIM_ANYWHERE_HEADLESS=1` suppresses the message boxes (`aim-anywhere` uses it
under the probe, which has no one to dismiss them). It does not change
behaviour, only reporting: a startup failure that would have shown a dialog is
written to stderr instead.

## Running the automated probe

```powershell
target\release\poc-verify.exe --log C:\Users\<you>\AppData\Local\Temp\poc-probe.log
```

The probe creates an ordinary top-level window, makes it foreground, starts the
overlay, drives it through the shortcuts, and checks visibility, focus, pointer
routing, session metrics, the backdrop, the tray and both exit paths. It exits
`0` only when every check passes (currently 68).

When the machine has a second monitor, the probe adds four more checks: it
moves its own window onto the secondary monitor, makes it foreground, shows the
overlay again and asserts that the overlay moved there (matching that monitor's
work area, including negative coordinates), that the target landed inside it,
and that a click there counts as a hit. It then reads the stored row back and
asserts it carries the monitor DPI. On a single-monitor machine those checks are
reported as failures with `this machine has a single monitor` as the detail:
they are part of the acceptance record, not something to be skipped silently.

A synthetic display change is absorbed rather than ignored, and the probe checks
both messages: `WM_DISPLAYCHANGE` is posted, while `WM_DPICHANGED` has to be
*sent* — it is a synchronous-only message that carries a `RECT*`, so posting it
fails with `ERROR_MESSAGE_SYNC_ONLY` and sending it with a null pointer is
dropped before dispatch.

One run of the probe covers several overlays: the base scenario, one without the
backdrop, one driven and exited through the tray, and one pair that trains at a
configured sensitivity profile and then at the default scale. That pair runs with
the backdrop off deliberately: the cm/360° line is identified by hashing its
pixels, and a backdrop would make two runs hash differently for reasons that have
nothing to do with the line. The last pair also
reads the throwaway `sessions.db` back, so a stored row is checked for the scale
it recorded rather than for a claim about it.

Tray actions are not clicked: the probe finds the `aim-anywhere-tray` window and
posts `WM_COMMAND` with the menu id, which is exactly what `TrackPopupMenu` would
post. It also starts a second instance to prove the single-instance mutex, and
runs one session in a throwaway `AIM_ANYWHERE_DATA_DIR` so an Exit check can
confirm the session is stored before the process goes away. The sensitivity runs
write their own `config.json` into throwaway directories, so the machine's real
profile is neither read nor written.

Options:

- `--log <path>` — where the probe and the overlay write their evidence.
- `--settle-ms <n>` — extra settle time after each UI transition.
- `--external <program> [args…]` — check the overlay against a program of your
  own instead of the built-in window. Note that packaged Store applications
  (Notepad on Windows 11, for example) hand their window to another process, so
  the probe cannot attribute it to the program it started.

The probe never moves the mouse and never injects input: routing is checked
with `WM_NCHITTEST` and `WindowFromPoint`, and interaction bookkeeping with a
posted `WM_LBUTTONDOWN`. A human click test is part of the manual checklist in
`docs/poc/visibility-focus-checklist.md`.

The two automated binaries are proof of the *isolated* logic only. They are not
a substitute for observing the overlay on a real desktop.

## Deterministic unit tests

```bash
cargo test
```

Covers target geometry, hit-testing math, session bookkeeping, the box blur,
preference loading and saving, and the shortcut definition. These run on any
platform, including CI, and say nothing about native window behaviour.

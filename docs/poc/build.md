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
| `work_area left=… top=… right=… bottom=…` | the work area the layout is built for |
| `hwnd=…` | overlay window handle |
| `hotkeys_registered …` | both shortcuts were claimed |
| `startup_failed reason=hotkey shortcut=… error=…` | a shortcut could not be claimed; the process exits |
| `tray_installed` / `tray_failed stage=window\|icon` | notification icon registered (or why not) |
| `tray_reinstalled reason=taskbar_created` | Explorer restarted; the icon was re-added |
| `command source=hotkey\|tray name=…` | a shortcut or a tray item was applied |
| `session_start … cm_per_360=… pixels_per_degree=… target_degrees=…` | a session began, at which scale, and where its first target is |
| `target x=… y=… r=…` | the current target; `r` is the scale-derived radius |
| `profile_active name=… cm_per_360=… pixels_per_degree=… screen_degrees=… view_fraction=…` | the configured sensitivity profile resolved |
| `profile_inactive reason=missing\|unusable parameter=…` | no usable profile; the built-in 70 px/degree scale is in effect |
| `scale_limited reason=minimum\|maximum pixels_per_degree=… radius=…` | a bound clamped the radius the scale asked for |
| `hit …` / `miss …` | click bookkeeping for the current session |
| `pause reason=shortcut\|foreground` | why capture stopped |
| `paint_state … nonzero_pixels=… hud_hash=… hud_sens_hash=…` | the layered surface actually holds pixels; the two hashes cover the hit/accuracy lines and the cm/360° line separately |
| `backdrop_captured … elapsed_ms=…` | the desktop snapshot behind the targets was taken and blurred |
| `settings_written blur=… path=…` | the tray toggle changed the stored preference |
| `session_end mode=… hits=… misses=… stored=…` | a session ended and whether it reached the database |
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
`0` only when every check passes (currently 61).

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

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

The overlay starts hidden. Nothing is visible until you press a shortcut:

| Shortcut | Effect |
| --- | --- |
| `Ctrl+Alt+Shift+A` | show / hide the overlay |
| `Ctrl+Alt+Shift+P` | pause / resume input handling (overlay stays on screen, dimmed) |

`Ctrl+Alt+Shift` is deliberate: `Ctrl+Alt+P` and `Alt+Shift+A` were already
registered by other applications on the acceptance machine, and a conflicting
registration makes the overlay refuse to start.

Closing the overlay window (or the process) unregisters both shortcuts. To stop
a stuck instance: `taskkill /F /IM aim-anywhere.exe`.

### Event log

The overlay appends to `%TEMP%\aim-anywhere-poc.log`. Override the path with
`AIM_ANYWHERE_POC_LOG`. A path that cannot be written is reported as a fatal
error at startup rather than silently ignored, because the log is the evidence
trail for the acceptance record.

If startup fails, the reason is also written next to the log as
`aim-anywhere-poc.stderr.log` when the process was started by `poc-verify`,
since the GUI subsystem binary has no console.

Useful lines:

| Line | Meaning |
| --- | --- |
| `start pid=…` | process start |
| `work_area left=… top=… right=… bottom=…` | the work area the layout is built for |
| `layout target=i x=… y=… r=…` | target positions the overlay actually uses |
| `hwnd=…` | overlay window handle |
| `hotkeys_registered …` | both shortcuts were claimed |
| `state visible=… paused=…` | state after a shortcut |
| `paint_state … nonzero_pixels=…` | the layered surface actually holds pixels |
| `hit target=i …` | a click was counted on a target |
| `click_ignored …` | a click landed outside every target |
| `hotkeys_unregistered` | shortcuts released on exit |
| `process_exit …` | normal shutdown |

## Running the automated probe

```powershell
target\release\poc-verify.exe --log C:\Users\<you>\AppData\Local\Temp\poc-probe.log
```

The probe creates an ordinary top-level window, makes it foreground, starts the
overlay, drives it through the shortcuts, and checks visibility, focus, pointer
routing and cleanup. It exits `0` only when every check passes.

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

Covers target geometry, hit-testing math, overlay state transitions and the
shortcut definition. These run on any platform, including CI, and say nothing
about native window behaviour.

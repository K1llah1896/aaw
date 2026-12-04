# Tasks

## 1. Minimal Windows PoC foundation

- [x] 1.1 Establish a minimal Rust/Cargo Windows x64 application skeleton and document the supported local build command; verify it builds on the Windows 11 x64 acceptance machine.
- [x] 1.2 Add a Windows CI build/check job for the PoC skeleton; verify the job completes successfully and reports build evidence separately from desktop interaction acceptance.
  - `.github/workflows/ci.yml` has a Linux logic job (fmt, clippy, unit tests) and a `windows-latest` x64 MSVC job (release build, tests, uploaded `aim-anywhere-windows-x64` artifact), with a header comment stating CI is not desktop acceptance. Green run `47254232666` on push of `1820532`: `logic` 5s, `windows x64 build` 59s, both jobs complete, artifact uploaded.

## 2. Overlay visibility and focus behavior

- [x] 2.1 Implement the minimal transparent overlay display and show/hide control needed for the PoC; verify on Windows 11 x64 that it appears above a browser and an editor without becoming the foreground application.
  - Verified on the acceptance machine over Chrome (`Chrome_WidgetWin_1`, pid 12832) and Zed (`Zed::Window`, pid 26340): overlay scans above both in z-order, foreground and the below window's focused child are unchanged across hide and show. See `docs/poc/windows-11-acceptance-record.md` sections "Browser and editor confirmation" and "Scenario results".
- [x] 2.2 Add a repeatable manual visibility/focus checklist recording Windows build, foreground application, monitor topology, scaling, steps, and results; verify the checklist covers overlay show/hide and foreground-focus retention on the acceptance machine.

## 3. Pointer routing and lifecycle cleanup

- [x] 3.1 Implement interactive-target hit handling and non-interactive-area pass-through for the PoC; verify target clicks are received by the overlay and clicks elsewhere reach the underlying browser/editor.
- [x] 3.2 Implement pause, hide, and exit cleanup for PoC input processing and global shortcut registration; verify ordinary desktop pointer use resumes after each transition and shortcuts are no longer registered after exit.
- [x] 3.3 Add deterministic automated checks for any isolated input/lifecycle logic and document their command; verify the checks pass in CI without treating them as proof of native window behavior.

## 4. PoC decision evidence

- [x] 4.1 Record per-scenario Windows 11 x64 manual results, reproducible conditions, failures, and known limitations; verify every requirement scenario in `specs/desktop-overlay/spec.md` is marked pass, fail, or blocked with evidence.
- [x] 4.2 Summarize the PoC go/no-go decision and any changed technical assumptions; verify follow-on Classic training work is not treated as cleared if a required overlay behavior remains failed or blocked.

# Design

## Context

See `proposal.md` for motivation and scope. The repository currently has no Rust/Cargo implementation, so this change defines a behavior-first PoC rather than assuming a specific Win32 API arrangement. The capability contract is in `specs/desktop-overlay/spec.md`.

The initial real-machine acceptance environment is Windows 11 x64. CI can establish that Windows-targeted code builds and that deterministic logic checks pass, but it cannot establish real desktop z-order, activation, or pointer-routing behavior. Windows 10 remains a compatibility target from the README, but is not a PoC pass condition without a separate test environment.

## Goals / Non-Goals

**Goals:**
- Determine whether the required overlay and pointer-interaction contract is viable on the available Windows 11 desktop environment.
- Keep real-desktop evidence distinct from CI build and automated-logic evidence.
- Record reproducible test setup, observed behavior, and known compatibility limits for a later MVP decision.

**Non-Goals:**
- Build the complete application, Classic trainer, settings UI, persistence, or release packaging.
- Claim support for Windows 10 based on Windows 11 results.
- Claim support for exclusive-fullscreen applications, secure desktop, login screen, protected display surfaces, or every higher-priority overlay.
- Guarantee that arbitrary foreground applications cannot independently alter window stacking or input behavior.

## Decisions

### Validate behavior before committing to a window architecture

The PoC should test the observable contract in the delta spec before the project commits to a detailed overlay architecture or expands into training features. The repository has no implementation to constrain the experiment, and these Windows behaviors are the main technical uncertainty.

**Alternative considered:** design and implement the full window/input architecture up front. Rejected because it embeds unverified assumptions and makes a failed interaction model more expensive to replace.

### Use real Windows 11 desktop checks for window behavior

Run manual, repeatable checks on Windows 11 x64 with representative ordinary windows such as a browser and an editor. Record OS/build, display topology and scaling, foreground app, shortcut sequence, and observed result. Cover visibility/z-order, foreground focus, target click routing, non-target click-through, hide/pause/exit cleanup, and shortcut registration cleanup.

**Alternative considered:** treat Windows-targeted CI or mocks as proof of overlay behavior. Rejected because those checks cannot demonstrate actual desktop focus, z-order, or mouse routing.

### Keep CI focused on buildability and deterministic logic

Use CI for the Windows x64 build and deterministic automated checks as implementation is added. Report CI evidence separately from manual desktop acceptance; a green CI result must not mark real-window scenarios as passed.

**Alternative considered:** require desktop interaction automation in CI for the initial PoC. Deferred because the repository has no application or Windows runner setup yet, and automating native desktop sessions may add infrastructure before basic viability is known.

### Treat uncertain API details as experiment outcomes

Select Win32 window styles, hit-testing, shortcut registration, and cleanup mechanics during PoC implementation based on observed behavior. Avoid specifying APIs in the behavior contract. If a required behavior cannot be achieved reliably, document the failure and revise scope/approach before proceeding to Classic training.

**Alternative considered:** lock the design to a specific windowing or graphics stack in this planning change. Rejected because the README gives a preferred native direction, but no code or evidence exists yet to confirm a viable composition.

## Risks / Trade-offs

- [Focus/z-order behavior varies by foreground application] -> Test more than one ordinary application and record exact conditions; keep higher-priority windows outside the support promise.
- [Mouse click-through may conflict with target hit-testing] -> Test target and non-target regions independently and repeat after pause/hide transitions.
- [A single Windows 11 machine does not represent all display configurations] -> Record monitor count, arrangement, and scaling; defer multi-monitor/DPI claims until separately tested.
- [Windows 10 behavior may differ] -> Do not infer Windows 10 support from this PoC; require a Windows 10 test environment for a compatibility claim.
- [Cleanup failures could leave shortcuts or input hooks active] -> Include hide, pause, and process-exit checks and verify ordinary desktop input resumes.

## Migration Plan

Not applicable: this is a new capability with no released implementation or persisted data to migrate. A failed PoC should halt dependent MVP work until the behavior contract or technical approach is reconsidered.

## Open Questions

- Which Win11 build, monitor arrangement, and scaling values are available for the first acceptance run? Record these when the test machine is prepared; they do not change the current behavior contract.

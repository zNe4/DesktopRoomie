# DesktopRoomie — A00 and A01 execution roadmap

Version 0.1 · 2026-10-04 · Planning draft based on the client's answers

**Checkpoint reconciliation (2026-10-23):** The A00 part of this proposal is historical: A00-M01 through M03.4 are closed with owner technical acceptance on 2026-10-23. See [integrated acceptance](DesktopRoomie-A00-M03.4-integrated-acceptance.md), [host ADR](DesktopRoomie-A00-M03.4-host-architecture-decision.md) and [STATUS](STATUS.md). A01 sections remain proposed goals, not proof of implemented companion features or fresh authorization. Original gate descriptions are preserved as historical context.

Parent: DesktopRoomie roadmap v0.1. This document expands the first adventure and proposes a short technical prelude. It records proposed defaults where the client delegated the choice. It is a roadmap for implementation on the client's machine, not a report of implemented or tested software.

## 1. Product agreement

**A00 — Prove the desktop host:** a deliberately technical demonstration that resolves the platform risks.

**A01 — First visit:** a recognizable, pleasant desktop companion, first Vanilla (Spine 2D) and then Hina (GLB/glTF 3D), selectable one at a time. Both can be moved, interact physically, perform a small repertoire and coexist with normal work. A01 must feel like a companion even though its decision-making remains simple. This 2026-11-21 scope revision preserves A00 acceptance and the existing renderer checkpoints; it is a future plan, not execution authorization.

The accepted target is **Archcraft/Arch Linux with Openbox 3.6.1 on X11 and Picom v13**, as documented by A00. Display scaling was not explicitly tested; arbitrary scaling, mixed DPI, monitor hotplug, other window managers and Wayland are not validated. bspwm and KDE remain separate potential compatibility work.

Rust owns body state, movement/action execution, settings, and the desktop application where practical. Python may help prepare/validate assets. No Python runtime or second language is added solely to satisfy a polyglot checklist. Later model services retain their planned role.

The owner supervises and approves; ChatGPT owns research, architecture, roadmap documentation, bounded missions and independent review; Codex plans implementations and performs approved coding. The A00 platform gate is resolved; A01 code requires a separate mission under [WORKFLOW](WORKFLOW.md).

## 2. The boundaries we will build

### Capability first; motivation later

Manual controls, scripted demonstrations, and a small idle scheduler will call the same action interface. Later behavior systems can call it without reimplementing movement.

Initial conceptual actions include move to a point, stand/sit, show a sleep pose, begin/end a hold, react to pet/poke, and request a presentation layer. These are design names, not a frozen API.

The executor reports completion, cancellation, or failure. A new command cannot leave two conflicting movement actions active. User dragging overrides autonomous movement; pause and explicit user settings outrank the idle scheduler.

### Separate presentation concepts

| Concept | Meaning in this plan |
| --- | --- |
| Foreground | Draw above ordinary application windows, subject to the tested host policy |
| Background | Draw behind ordinary application windows while remaining part of the desktop scene |
| Hidden | Intentionally not visible or pointer-interactive |
| Keyboard focus | Which application receives typing; the sprite must not take this automatically |
| Pointer interaction | Mouse events on the visible sprite, or continued pointer capture during an intentional drag |
| Workspace | A virtual desktop; distinct from a physical monitor |
| Movement mode | Ground with gravity, or a bounded plane without gravity; independent of presentation layer |

Moving to the background is not moving off-screen, minimizing the character's internal state, or creating another body. Background means behind ordinary windows generally in A01. Placing her precisely behind Firefox but above another selected window is separate, later work.

### Proposed interaction and control defaults

- Left-button drag picks her up after a small movement threshold. Holding keeps her attached to the pointer. Releasing ends the hold reliably, including outside the original sprite region.
- A short left click produces a small poke/reaction. Pet is initially a deliberate right-click-menu action; a stroke gesture can be added after evaluating accidental activation.
- Right click opens a compact menu. Menu actions include Pet, Poke, Pause movement, size preset, movement mode, layer policy, workspace placement, Hide, Reset position, and Quit as the corresponding capability becomes available.
- Sprite hover, movement, animations, layer changes, and workspace changes never request keyboard activation. Pointer interaction should work while typing remains assigned to the previous application. Menu keyboard behavior is explicitly tested; no unexamined toolkit focus default is accepted.
- Pause stops autonomous displacement and falling. Manual repositioning and controls remain available. Resuming reevaluates the current valid position instead of replaying accumulated motion.
- Begin with three size presets, selected after viewing the artwork at the real display scale. Every preset must fit the allowed area.
- The default floor is the usable lower edge of the selected display. The user can move the floor upward within valid limits. Panels/reserved regions are accounted for where reported and verified.
- One selected monitor is the A01 movement area. No cross-monitor roaming. Manual “send to workspace” is included; automatic workspace travel and following the user everywhere are deferred.
- Foreground is the initial placement. A menu can force Foreground or Background. A character-controlled policy allows body layer requests; forced user policy wins. A01 demonstrates those requests with controls or a script.
- Proposed fullscreen default: yield to the fullscreen application and restore the previous presentation afterward without activation. The exact behavior is verified in A00, not assumed from a layer flag.
- A hidden or fully covered sprite must remain recoverable through a launcher/control command independent of right-clicking her. The exact mechanism is selected in A00; a custom global-hotkey system is unnecessary.

These are proposed defaults, adjustable during the first interaction review. The non-negotiable requirements are no unsolicited keyboard focus, reliable user control, persistent settings, and keeping the complete body within valid bounds.

**Accepted foundation:** The existing A00 probe already provides a single managed transparent X11 body, pointer capture/drag and focus safety, Above/Normal/Below, fullscreen coexistence on the recorded host, Hide/Show, Bring Top, Bring Here and Recover. A01 must preserve these, while character animation, dynamic body sizes, floor/gravity, autonomous movement, presentation-policy arbitration and persistent preferences remain future features. Bring Here explicitly relocates to the caller's frozen workspace; it is not automatic following or arbitrary selected-workspace placement.

## 3. A00 — Prove the desktop host

**Runnable result:** a small transparent test body with a deliberately plain appearance and controls for the platform features. It is the explicit exception to the companion-feeling requirement.

### A00-G1 — Establish the actual target

| Minigoal | Work | Acceptance evidence |
| --- | --- | --- |
| A00-G1.1 | Record session/WM versions, compositor or its absence, active display geometry/scaling, panels, workspace count, and focus configuration. Do not collect unrelated private desktop data. | A short environment record that can explain later differences. |
| A00-G1.2 | Create the smallest Rust build/run skeleton and a candidate host approach. Compare a second approach only if the first fails a named requirement. | One documented command launches and stops the test body on the user's machine. |

**Dependency:** none. Missing compositor/display facts are gathered here rather than guessed.

### A00-G2 — Prove unobtrusive rendering and input

| Minigoal | Work | Acceptance evidence |
| --- | --- | --- |
| A00-G2.1 | Draw a borderless transparent test image. Verify alpha rendering under the actual compositor configuration; establish a documented supported configuration if necessary. | No opaque rectangle or unwanted frame on the real desktop. |
| A00-G2.2 | Give the image a bounded interactive silhouette and pass input through empty areas. Keep the body non-activating. | Click a control in the transparent part of its bounding rectangle; the underlying app receives it. Type continuously while the body appears, moves, and is hovered. Typing stays in the original app. |
| A00-G2.3 | Prove pointer press/move/release handling and explicit menu dismissal without stuck capture or unintended keyboard activation. | Grab/release the test body, including a release outside its original area, then immediately use another app normally. |

**Dependency:** G1. No polished sprite pipeline is needed to prove these behaviors.

### A00-G3 — Prove placement and select the host

| Minigoal | Work | Acceptance evidence |
| --- | --- | --- |
| A00-G3.1 | Manually switch above/below ordinary windows; test fullscreen, hide/show, and recovery while covered. | A recording or checklist shows actual stacking and focus behavior, including unsupported cases. |
| A00-G3.2 | Move the test body between two virtual desktops, without changing the user's current workspace unexpectedly. Inspect usable bounds. | One instance changes workspace; it does not duplicate or steal activation. |
| A00-G3.3 | Record the selected renderer/host approach, required configuration, known limitations, and reusable boundaries. | A reproducible test build and a short decision record explaining why it meets the target. |

**Dependency:** G2. Layer and workspace tests can share this one executable.

**A00 exit gate:** transparency, reliable pointer handling, non-activation, recovery, and a valid on-screen area work on the target. Manual layering and workspace movement have an explicit pass/fail result.

If layering fails, try one identified fix or alternative with a clear hypothesis. The client has already allowed foreground plus hide as a fallback. Record that reduced scope clearly and retain background switching as pending; do not silently count it as implemented. A workspace failure likewise remains a named limitation for review. Focus theft or an unrecoverable input grab is not an acceptable fallback.

A00 ends when the capability matrix is resolved sufficiently to choose the A01 host. It does not expand into testing every WM or building a universal desktop abstraction.

## 4. A01 — First visit

**Runnable result:** a privately loaded chibi Vanilla and Hina, one active at a time, who can be picked up, held, released, walk, sit/rest, react and remain comfortably present while the user works. Hina enters the sequence only after the usable Vanilla baseline. The two representations share movement, interaction, host and control logic; no dialogue, TTS, LLM, corpus or multiple active bodies are required.

The parent roadmap's G1/G2/G3 labels are retained. Each minigoal leaves the current executable runnable. Visual and interaction feedback can trigger small revisions before proceeding.

### A01-G1 — A reliable desktop home

| Minigoal | Implementation outcome | Completion check |
| --- | --- | --- |
| A01-G1.1 — User control | Promote the proven host into a single companion instance with launch, quit, hide/show recovery, and a minimal right-click menu. | Launch twice without creating accidental duplicate companions; recover her while hidden/covered; quit cleanly. |
| A01-G1.2 — A bounded space | Define the selected display's usable area, three provisional sizes, body bounds, and user-defined floor. | Position and size changes never place part of the visible body outside the valid area. A floor too high to fit her is rejected or safely constrained. |
| A01-G1.3 — Layer ownership | Implement the passing foreground/background capabilities, forced-user policy, character-request policy, and fullscreen behavior. | A scripted body request changes layers when allowed; a forced user choice blocks it. Keyboard focus remains unchanged. |
| A01-G1.4 — Workspace placement | Add manual send-to-workspace and a recovery command that can bring the body to the current workspace deliberately. | The user can locate and move the same instance without an involuntary workspace switch. |
| A01-G1.5 — Remember preferences | Persist size, floor, chosen movement mode, layer policy, workspace preference, and safe position. Add active-pack selection through G2.7. Validate stored values and recover from missing/invalid settings. | Restart restores valid preferences. A removed workspace or changed display geometry results in safe placement rather than an unreachable body. |

**Order:** G1.1 → G1.2 → G1.3/G1.4 → G1.5. An A00 fallback applies explicitly to the corresponding minigoal.

**Checkpoint:** a controllable, persistent desktop home using provisional art.

### A01-G2 — A recognizable, animated body

| Minigoal | Implementation outcome | Completion check |
| --- | --- | --- |
| A01-G2.1 — Visual and asset contract | Reuse R00-M12 and the scoped R00-M13 offscreen renderer results; define a minimal backend-neutral presentation contract: semantic actions/capabilities, time, orientation, frames and alpha, dimensions, anchors, hit regions, completion and cancellation. Keep the procedural body as a public fixture. | The first animated fixture loads without hardcoded character names in host/behavior; frame and hit data have explicit identity and coordinate contracts. |
| A01-G2.2 — First visual set | Prove Vanilla's existing Spine export offscreen, then present it through the accepted host. Map idle/look, walk, sit/rest and sleep to supported clips or reviewed fallbacks. | Correct alpha, scale and anchors, no clipped extremities or frame jitter; animated hit silhouette and focus-safe input demonstrated. |
| A01-G2.3 — Interaction performances | Add held, falling, landing and touch reactions as G3 needs them. Use existing clips or simple reviewed procedural fallbacks. | Movement and animation agree; transitions can be interrupted without broken poses or snapping. |
| A01-G2.4 — Pack quality | Check Vanilla's repertoire at each preset and keep private assets separate from code and sample assets. | Usable Vanilla baseline; suitable public fixtures remain independently runnable. |
| A01-G2.5 — Second representation feasibility | After the usable Vanilla baseline, audit Hina's pinned GLB files and applicable rights; evaluate geometry, skinning, clips, materials, halo, camera, anchors and input coverage. Identify missing required assets and compare renderer options. | Inventory and bounded 3D implementation decision with a redistributable test fixture; no assumed animation coverage. |
| A01-G2.6 — Second animated body | Prove 3D animation and rendering independently (depth, skinning, materials, transparency and orthographic framing as required), then load Hina through the common presentation contract. Extend that contract only for demonstrated gaps. | Hina works on the same X11 host with the same desktop movement, action and input code. Native animation, hit regions, alpha and resource use verified. |
| A01-G2.7 — Character selection | Add explicit active-pack selection and safe replacement in the running owner. Validate candidate resources/geometry before activation; coordinate gesture cancellation, frame/input region, bounds and cleanup; persist valid selection. | Vanilla → Hina → Vanilla without an application restart or focus/workspace theft; failure preserves or safely restores a usable body; repeated switches and restart are tested. |

**Dependencies:** R00-M13 C2-C2 technical acceptance and consolidated preservation supply the offscreen atlas baseline. DesktopRoomie-Spine owns the optional runtime integration. The owner accepted the private offscreen Vanilla idle pose and directional rendering in [R00-M13 P3](renderer/R00-M13-P3/P3-ACCEPTANCE.md). The native continuous playback preview passed technical acceptance on 2026-11-22. P4-D animation and directional transitions passed technical acceptance. Interactive desktop integration is next and requires its own assignment. [P4-D acceptance](renderer/R00-M13-P4-D/P4-D-ACCEPTANCE.md). Private asset inspection and runtime adoption require explicit authorization, and applicable licensing conditions still need confirmation. The A01 sequence remains G2.1 → G2.2 → G2.3/G3 interaction slices → G2.4 and the usable Vanilla checkpoint → G2.5 → G2.6 → G2.7 → G3.7. Runtime sizing needs G1.2. No Hina implementation or corpus task runs in parallel. Hina development is independent of Spine. The exact mission IDs and library choices are assigned only when each checkpoint is ready. [Spine backend separation decision](research/R00-M12-spine-backend-separation-decision.md)

The existing private Vanilla Spine export (.skel, .atlas, .png) is the initial asset candidate; evaluate its version, runtime/license compatibility and authored clips rather than assuming a frame-sheet pipeline. Hina's candidate models are in [BlueArchiveModels](https://github.com/lihaohong6/BlueArchiveModels), pinned for the initial filename inventory at `06bb8e91b0b93ce9f8bf26c80ee94046fd1cb734`: `Hina.glb`, `Hina (Swimsuit).glb`, `Hina (Dress).glb`. Actual contents and rights are not yet verified. Start with standard Hina; alternate appearances and any permitted extraction from the owner's Steam installation are follow-ups only when an asset gap warrants them. Do not modify the game, bypass access controls or publish its assets.

**Common boundary:** the runtime owns desktop-space position, velocity, action and interaction policy; each backend evaluates its own animation and provides visual output plus matching bounds/anchors and hit information. Keep the surface alpha convention and transport explicit (wgpu readback versus X11 pixel format). Define native SHAPE input regions from the committed presentation, excluding noninteractive effects where appropriate; preserve pointer grabs, cancellation and input fences. No requirement for one shader, a common skeleton, a full general-purpose 3D engine or a new window system. The common contract is tested before and refined by the second real backend. Spine 2D is distinct from A04's logical reflex Spine.

**Checkpoint:** usable Vanilla first, then usable Hina through the same contract, with a validated selector and public fixtures for both paths.

### A01-G3 — Physical interaction and a little independent life

| Minigoal | Implementation outcome | Completion check |
| --- | --- | --- |
| A01-G3.1 — Pick up and hold | Implement explicit pointer states, grab offset, drag threshold, cancellation of current movement, and reliable release. | Pick her up at different points without a jump to the cursor center. Dragging stays within bounds and ends without a stuck hold. |
| A01-G3.2 — Fall and land | Add modest gravity, a user-defined floor, landing transition, and boundary constraints. Handle pause/resume and floor changes. | Drop from several heights; she lands on the configured floor with no clipping or accumulated-time leap after a pause. |
| A01-G3.3 — Directed movement | Execute move-to, stop, turn, sit, and rest commands through a small developer controller. Report completion/cancellation and validate destinations. | Send her to a point, interrupt by grabbing, and release. The cancelled walk does not unexpectedly resume as a second conflicting action. |
| A01-G3.4 — Plane mode | Offer an optional user-selected bounded 2D plane without gravity, using the same movement executor. It is a desktop-plane illusion, not 3D perspective or real-window navigation. | She can remain where placed and move toward a valid 2D destination. Returning to ground mode resolves her position consistently and keeps her within bounds. |
| A01-G3.5 — Deliberate touch | Connect the click/menu gestures to poke and pet performances, with hover/gaze where assets permit. | Petting and dragging cannot accidentally start each other; the visual response is immediate and coherent. |
| A01-G3.6 — A small idle routine | Add a replaceable, simple scheduler for quiet idles, brief walks, looking, sitting, and a sleep pose. Manual actions and pause override it. | Let her run without developer controls. She varies her behavior and responds to interaction without constantly wandering or restarting actions. |
| A01-G3.7 — Cross-backend companion acceptance | Following G2.7, tune transitions and defaults; exercise shared controls, layer policy, workspace placement, settings recovery, display bounds, input safety and performance on both visual packs. | Complete the acceptance session below on Vanilla and Hina and resolve disruptive defects. |

**Order:** G3.1 → G3.2 → G3.3 → G3.4/G3.5 → G3.6 on Vanilla; then G2.5–G2.7; then G3.7 on both. G3 requires G1 controls/bounds and the corresponding G2 assets. Early interactions can use provisional poses. The same G3 code owns gestures, moving/gravity, floor and idle scheduling for both renderers; capability-aware mappings may differ, but behavior must not branch on character names or model formats.

C2 delivers the placement portion of plane mode as the direct-host default and adds optional vertical gravity. Directed movement and user-facing live mode selection remain future work. [C2 acceptance](A01-C2-ACCEPTANCE.md)

The sleep pose here is a body action. Needs-driven sleep, reduced senses, fatigue, hunger, preferences, and meaningful reasons to approach/retreat remain in later adventures. A01's scheduler is intentionally replaceable by those systems.

## 5. Suggested delivery sequence

| Checkpoint | Included work | What the client can try |
| --- | --- | --- |
| C0 | A00 (accepted) | A technical body demonstrating verified platform capabilities |
| Renderer baseline | [R00-M13 C2-C2](renderer/R00-M13-P2-C2-C2/C2-C2-ACCEPTANCE.md) (accepted) | Synthetic offscreen atlas evidence. [P3](renderer/R00-M13-P3/P3-ACCEPTANCE.md) supplies private static pose evidence. [P4-C1 acceptance](renderer/R00-M13-P4-C1/P4-C1-ACCEPTANCE.md) supplies native playback evidence. A01 presentation and host integration require their own acceptance. |
| C1 | G1.1–G1.2; G2.1; initial G2.2 | First visible Vanilla slice with controls, size, anchors and valid input coverage |
| C2 | Accepted physical placement slice of G3.1–G3.2 and G3.4 | Place the body freely in plane mode or let it fall vertically in ground mode. [C2 acceptance](A01-C2-ACCEPTANCE.md) |
| C2-RF | Accepted maintenance checkpoint | Shared press admission, explicit interruption handling, launch diagnostics and the canonical renderer arrangement. [C2-RF acceptance](A01-C2-RF-ACCEPTANCE.md) |
| C3 | G3.3/G3.5; G2.2/G2.3 | Direct movement, sit/rest, pet and poke with Vanilla |
| C4 | G1.3–G1.5; G3.4 if retained | Layers, workspaces, plane mode and restored preferences |
| C5 | G2.4; G3.6 | Usable Vanilla baseline and repeatable host/input acceptance subset |
| C6 | G2.5 then G2.6 independent 3D proof | Audited Hina pack and animated 3D prototype (offscreen) |
| C7 | Remaining G2.6; G2.7 | Hina on the same host; safely switch between Vanilla and Hina |
| C8 | G3.7 | A01 companion release: both packs pass the shared acceptance gates |

These C labels are local to the A01 delivery sequence, not R00-M13 renderer checkpoints. C0 and the bounded C2 placement slice are accepted. The remaining checkpoints and deferred C1 sizing and geometry work require separate assignments. Work through one checkpoint at a time. Within a checkpoint, interleave only the connected host/body/interaction slices necessary for the runnable result. C5 is now the Vanilla baseline, not A01 completion; C6–C8 are sequential additions. Each checkpoint receives a bounded approved mission or sequence of missions. Exact files, libraries, commands and acceptance thresholds are selected from evidence when that checkpoint starts.

Future facing selection must support per-pack horizontal inversion. Future animation configuration must support action-to-clip mappings and configurable clip ranges. C1 sizing and geometry, including anchors and raised floors, remain deferred. The tested artwork’s 1024 px floor alignment can be revisited when a concrete product need arises.

## 6. A01 acceptance session

1. Launch while typing in another application. No focus change, unexplained window frame, or opaque rectangle appears.
2. Click through transparent regions around the sprite and continue normal work. Hover and autonomous movement do not activate the companion.
3. Pick her up, hold her, drag toward every boundary, and release. The complete body remains on-screen and the pointer is released correctly.
4. Change the floor and size. Drop her again and verify the expected landing position. Pause, reposition, and resume.
5. Request walking, sitting, petting, poking, and the sleep pose. Interrupt actions and verify coherent recovery.
6. Try plane mode if retained, then return to ground mode without losing her.
7. Switch foreground/background where supported, force a layer, and issue a conflicting body request. Verify user precedence. Hide her and recover her without clicking the sprite.
8. Move her to another workspace and locate her deliberately. Test fullscreen behavior and return to ordinary windows.
9. Quit/relaunch. Check saved preferences and safe restoration under an altered display/workspace setup.
10. Leave her running during a normal work session. Judge whether she feels pleasantly present. Review observed idle/animation resource use and fix noticeable interference before calling A01 finished.
11. Repeat the common interaction checks with each visual pack. Verify looping, non-loop completion, cancellation, facing and anchors; test moving silhouettes, clicks on body/transparent gaps, hover and semantic touch regions. Optional authored clips or gaze require an explicit capability/fallback disposition; core walk, pickup, drop and touch must work.
12. Switch Vanilla → Hina → Vanilla repeatedly through the selector. Confirm one active managed owner, stable focus, workspace, layer and feasible placement, correct new dimensions, no stuck gestures or obsolete hit regions, and bounded resource use. Test switching during an active gesture (safe cancellation), failed candidate loading, hidden/recovered body behavior and saved selection on restart. If the old anchor cannot fit, constrain it safely under the shared bounds policy.

Use a short repeatable smoke check at each checkpoint and the combined session for release. Focus, input release, animated click-through, bounds, switching and recovery are correctness gates; visual charm and pacing need the client's direct evaluation. In particular, image and input region publication must have a documented consistency/failure policy: X11 requests are not presumed atomic. Measure frame time, readback/upload and SHAPE cost, input latency, CPU/GPU/RAM/VRAM and repeated-switch resource use on the actual supported host; set quantitative thresholds before the relevant native gate. No AI or dialogue service is needed.

## 7. Window interaction: preserved follow-up, not forgotten scope

Create an **A01-W extension** after the stable body, with its own acceptance gates:

| Order | Minigoal | Demonstration |
| --- | --- | --- |
| W1 | Observe the geometry and lifecycle of one user-selected ordinary window. | A debug outline tracks movement/resizing and notices minimize/close/workspace changes. |
| W1.1 | **Window-relative stacking (deferred feasibility):** attempt to place Vanilla above one selected ordinary managed window and below another without changing keyboard focus. | With two overlapping test applications, request and verify a bounded between-windows order; record whether Openbox maintains it across raise/focus, minimize/restore, close, and workspace changes, or safely fall back to global layering. |
| W2 | Perch on a selected reachable edge. | Vanilla stays attached while the window moves; if the supporting edge disappears or becomes invalid she returns safely to the floor. |
| W3 | Climb to that edge through an explicit action. | A manually requested climb has valid start/end positions, animation, cancellation, and fallback. |
| W4 | Move a selected window through an explicit permitted action. | A controlled test window moves as intended without trying to fight WM policy or affecting unrelated windows. |
| W5 | Request selected window operations with a matching performance. | A tested minimize/other operation accompanies the intended animation. Close needs its own explicit interaction design. |

W1.1 is a **z-order** capability, not geometric perching (W2) or automatically reading applications. Global Above/Normal/Below in A00-M03 is a prerequisite, but does not imply arbitrary interleaving among managed windows. An X11 relative-restack request is subject to Openbox policy and may not persist when the user raises or focuses another window. Research the relevant EWMH/X11 request path and real Openbox results just in time, including target identity, transient/group relationships, disappearing targets, conflicting layer policies, input/focus isolation, and event-driven reconciliation. Avoid constant restacking, undocumented WM tricks, and surveillance of unrelated windows. A stable sandwich is an aspiration until independently verified; fall back visibly to proven global layers if unsupported.

These are future goals, not promises that all windows expose usable titlebars or controls. Geometric perching and asking the WM to move a window are different capabilities. Literal titlebar-button clicking is an additional theme/application-dependent experiment, not a required implementation of semantic window actions. No autonomous manipulation is introduced just because the technical capability exists.

The future “she dislikes this video, retreats behind Firefox, then returns when hungry” scenario connects three later inputs: perception of content, a preference/need-driven decision, and the layer capability proved here. A01 can demonstrate the final layer action without pretending the earlier two systems exist.

## 8. Technical grounding and unresolved facts

Official documentation establishes available mechanisms, not successful behavior on the client's installation:

- Openbox's [per-application documentation](https://openbox.org/help/Applications) shows above/below layers and virtual-desktop placement. It supports choosing the current session as a first test target.
- The [EWMH specification](https://specifications.freedesktop.org/wm/latest-single/) defines stacking states, workspace information, frame extents, and move/resize requests. These are ingredients for experiments, not a universal guarantee of window control. Its above/below guidance favors user preferences; automatic layer changes should be an explicit user-enabled companion feature.
- The [ICCCM focus model](https://xorg.freedesktop.org/archive/current/doc/xorg-docs/icccm/icccm.html) distinguishes keyboard-focus policies. The host must be configured and tested to preserve the client's typing focus.
- The [X Shape extension](https://xorg.freedesktop.org/archive/X11R7.7/doc/xextproto/shape.html) provides independent input-region shaping. Transparency alone does not establish the input behavior we want.

Before the first coding mission, obtain:

1. The current distro and Openbox version, compositor name or absence, and focus policy.
2. Active monitor count, resolution/scaling, and any panel/dock reserving space. A01 will use one chosen monitor even if more are connected.
3. The reference images when starting G2; they do not block A00.

**Current disposition (2026-10-23):** All A00 host minigoals are complete and owner-approved for the recorded Openbox/X11/Picom target, with limitations in [M03.4 integrated acceptance](DesktopRoomie-A00-M03.4-integrated-acceptance.md). The [ratified ADR](DesktopRoomie-A00-M03.4-host-architecture-decision.md) preserves the Rust/x11rb host. Frozen accepted executable `f3458549dbbdd4b9ef42ed85d3bfaeb6ed683863` passed [matching CI (760 tests)](https://github.com/zNe4/DesktopRoomie/actions/runs/39688537222). A00 documentation was merged into `main` at `ea43dd21a01bbf78d8b8cb2129e0d7c429d411e7`. The original M03.2-next language above is superseded. Bring Top, Bring Here and Recover are distinct accepted controls; optional shortcuts remain Openbox configuration. A01-W1.1 relative-window stacking and all new A01 coding await separate authorization.

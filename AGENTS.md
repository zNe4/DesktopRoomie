# Project Vanilla / DesktopRoomie — Agent instructions

DesktopRoomie (`zNe4/DesktopRoomie`) is the reusable software; Project Vanilla is its private character implementation. Work from the current repository root; `~/Desktop/Utils/ProjectVanilla` is intentional. Do not rename or relocate it. The Rust/X11 probe is a technical foundation, not the complete companion.

## Bootstrap and authority

Read this file → [STATUS](docs/STATUS.md) → the explicit assignment and its approved specification → the applicable [INDEX profile](docs/INDEX.md#reading-profiles). Before assigned actions, selectively read applicable [ARCHITECTURE](docs/ARCHITECTURE.md), [INVARIANTS](docs/INVARIANTS.md) and [WORKFLOW](docs/WORKFLOW.md) obligations. Record applicability or justified non-applicability in the handoff. Documentation-only tasks do not exempt binding obligations; load deeper contracts/evidence when a claim or action depends on them.

[WORKFLOW](docs/WORKFLOW.md) owns roles, mission authority, verification, review, evidence and publication procedures. STATUS is a checkpoint, not execution authority. Approved specifications and explicit approved decisions define scope; roadmaps, research, idea inventories and historical next-task prose grant none. Fresh sessions must reconstruct authority without previous conversations; use [document responsibilities](docs/WORKFLOW.md#document-responsibilities) to resolve conflicts rather than silently weakening requirements.

For DR-W02, load the applicable [ratified contract](docs/plans/DR-W02-SPECIFICATION.md#part-d--ratified-i3-interface) and WORKFLOW rules for [context](docs/WORKFLOW.md#assignments-and-context-loading), [candidate identity](docs/WORKFLOW.md#identifiable-candidates-and-incremental-review) and [evidence transfer](docs/WORKFLOW.md#evidence-and-handoffs).

Resolve which policy applies through [effective authority](docs/WORKFLOW.md#effective-authority) before relying on any standing grant.

## Mandatory guardrails

- Work one assigned mission at a time. Inspect actual branch, HEAD, tracked/untracked status, relevant interfaces and approved contract before editing. Preserve owner changes and verified behavior; prefer small auditable changes. Do not advance missions, implement roadmap features or refactor unrelated code.
- Follow [WORKFLOW authority and Git gates](docs/WORKFLOW.md#mission-scoped-publication) and explicit assignment restrictions. Stop on branch/base mismatch, divergence, unexpected remote movement, unrelated dirty owner changes or ordinary push rejection. Do not reconcile automatically.
- Preserve implemented ownership under ARCHITECTURE and technical guarantees under INVARIANTS and applicable mission contracts: pure logic/native host separation, one explicit state owner, focus isolation, safe pointer capture/release and cleanup, click-through, checked coordinates/bounds, event-driven processing and honest errors. Consequential architecture or guarantee changes require architect resolution and owner ratification; do not invent Brain/Spine/memory/service infrastructure during unrelated work.
- External/comparative research and architecture/roadmap adoption belong to the assigned architect, not an implementer's initiative. Repository/dependency/API inspection remains implementation work. Report unresolved research/design dependencies without triggering unrelated studies. Build independently; third-party source/assets/prompts/architecture reuse needs approved scope and provenance/license review.
- Keep public engine and private content separate. Do not put copyrighted NEKOPARA assets, extracted dialogue/voice, trained character models or private sensor data in the public repository. Use synthetic fixtures. Authorized private review evidence stays outside public artifacts under WORKFLOW.
- Run all applicable required checks; never fabricate execution or acceptance. Rust changes use the [verification procedure](.agents/skills/desktoproomie-verify/SKILL.md) and mission-specific requirements. Documentation-only work uses scoped content/diff/path checks. Automated, injected, CI, independent review and owner-native results have distinct proof boundaries; actual X11/compositor acceptance remains owner-controlled.

Return the [compact evidence-backed handoff](docs/WORKFLOW.md#evidence-and-handoffs), including final Git state and whether a commit was made. Stop at the assignment's next gate; independent review and owner-controlled gates remain distinct.

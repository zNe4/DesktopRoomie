# Mission workflow and authority

The accepted [D00-M01 context contract](DesktopRoomie-D00-M01-documentation-context-hygiene.md) is extended by the owner-ratified [DR-W01 R1 specification](plans/DR-W01-SPECIFICATION.md). Persistent procedure lives here; [AGENTS](../AGENTS.md) supplies mandatory bootstrap guardrails. A proposed document, branch name or historical next step is never execution authority.

## Document responsibilities

One maintained home owns each live rule/fact; other documents route to it. Historical records retain their original dates, decisions and proof boundaries. Report conflicts with both sources rather than choosing a weaker requirement.

| Home | Authority and responsibility |
| --- | --- |
| Approved mission specification and ratified decisions | Assigned requirements, allowed changes and acceptance gates. Explicit amendments identify what they supersede; chronology alone grants no authority. |
| AGENTS / WORKFLOW | Mandatory bootstrap restrictions / canonical collaboration, escalation, verification, review and publication procedures. |
| [STATUS](STATUS.md) | Sole maintained checkpoint summary, accepted versus unaccepted candidates, limitations and next gate; no implementation permission. |
| [INDEX](INDEX.md) | Navigation and loading profiles, not a checkpoint ledger or roadmap. |
| [ARCHITECTURE](ARCHITECTURE.md) / source | Descriptive implemented ownership / actual implementation. Correct descriptive disagreement only within authorized scope; do not infer architectural approval from code. |
| [INVARIANTS](INVARIANTS.md) | Traceable cross-mission review obligations; detailed behavior remains in its approved contract. No inferred override of an explicitly approved change. |
| Acceptance, review and decision records | Exact candidate, historical decision, observation, approval and finding provenance. Separate executable identity from later evidence/documentation revisions. |
| Implementation notes / roadmaps / research / idea inventory | Historical rationale / proposals / evidence and recommendations / possibilities; none automatically authorizes implementation. |
| README / skills | Public entry point / operational procedures. Reference canonical policy, never grant authority. |

When consolidating, preserve unique facts and revision identities in their owning records before removing duplicates; do not bulk-modernize historical contracts. Reconcile stale live publication labels against verified local and live remote Git state, identifying revisions and evidence checked. A local commit alone does not prove publication. If remote state cannot be verified, mark it unverified and escalate. Preserve historical labels as dated observations and route current summaries to the correction. Reconciliation of labels grants no Git mutation permission or technical acceptance.

## Roles and scope

Assignments name actual actors/sessions, independent of provider or tool access:

- **Architect:** external/comparative research, architecture recommendations/decisions, authoritative design/roadmap documents and bounded specifications for owner ratification. Implementers may propose alternatives but cannot adopt them independently.
- **Implementer:** repository/dependency/API inspection, scoped read-only planning, approved implementation/tests/debugging and implementation-specific evidence. No broad external research, architecture adoption or roadmap change on its own initiative; no unrelated R00 study.
- **Verifier:** applicable deterministic checks and honest input/result/limit recording; may be the implementer, with overlap disclosed. Verification is neither independent review nor acceptance.
- **Independent reviewer:** separate actor/session from candidate authorship, with exact artifacts and relevant contracts. An architect may review another actor's implementation; an author cannot independently approve their own candidate. Missing independent capacity leaves the gate pending.
- **Owner:** ratifies decisions/scope, relays evidence where necessary, authorizes mission-scoped publication, performs or explicitly qualifies required real-host acceptance, and controls acceptance and merge. Owner approval does not silently erase findings or remove independent review.

Record role overlaps. Delegation, parallel work and model choice require assignment authority; tool availability grants none. Work one assigned mission at a time. Resolve consequential ambiguity before dependent work; routine implementation choices within an unambiguous contract need no new architecture decision. Preserve accepted behavior and local owner work.

## Assignments and context loading

Use compact assignments that identify the assigning authority, mission, role and output, approved specification path/revision and amendments, expected branch and full starting SHA, allowed paths and actions, exclusions, required checks, acceptance and stopping gates, escalation conditions, and publication authority or prohibition. Reference durable contracts. Identify the prior reviewed candidate and open finding IDs when applicable. Toolkit assignment descriptors and generated reports are derived from these inputs and confer no authority.

Bootstrap and role routes are in [INDEX](INDEX.md#reading-profiles). Before assigned actions, selectively read applicable ARCHITECTURE and INVARIANTS sections and relevant WORKFLOW obligations; record applicability or justified non-applicability. Technical edits/reviews additionally load affected contracts; documentation edits load the owning document/authority sources; publication/acceptance loads exact evidence/review records. Do not assume unread linked rules are satisfied. Historical evidence is loaded when a current claim, obligation or finding depends on it.

At useful transitions, advise on continuing or starting a fresh session and on suitable reasoning effort when the role, assignment and risk warrant it. Prefer fresh sessions for distinct missions or checkpoints and wherever independence is needed. A focused correction may continue in the same session when prior coverage is traceable. Before resetting, make decisions, identities, unresolved findings and evidence anchors durably accessible. Provide one self-contained continuation that references accessible canonical material. Choose session boundaries by role and assignment, without automatic resets, message-count triggers or provider-specific rules. Required reasoning, verification, review independence and explicit assignment still apply.

Reconstruct authority from repository records and the explicit current assignment, without relying on prior conversations, old prompts or historical next-task prose. Explicitly identified, owner-authorized private review evidence may supply provenance under the evidence rules below. Identify missing approval, context, access or capability explicitly. Limit work to unaffected authorized inspection until a required dependency is resolved.

## Risk and verification

Use deterministic tools with minimal model reasoning for hashes, identities, diffs, inventories and path/link checks. Model judgment interprets requirements, consequences and evidence; mechanical success does not establish semantic correctness. Record the highest applicable risk profile and rationale in assignment/handoff. These reasoning/review-depth defaults are advisory; they cannot reduce required gates or independent review.

| Profile | Advisory effort and review depth |
| --- | --- |
| Low — mechanical documentation/navigation, no semantic/policy change | Minimal mechanical reasoning, focused authority/provenance review, scoped diff/context and links/whitespace. Independent documentation review and owner approval remain required. |
| Moderate — bounded behavior or substantive documentation/policy within approved architecture | Standard reasoning and requirement-to-evidence mapping; review affected contracts, changed behavior and adjacent interactions. Required automated checks, meaningful tests, independent source/documentation review, matching CI and owner-native gates apply as specified. |
| High — architecture/guarantee changes, authority ambiguity, evidence conflict or safety-sensitive ownership/lifecycle/IPC/rendering regression | Deep reasoning and expanded cumulative review of affected ownership, failure paths, contracts and proof boundaries. Pause dependent execution for unresolved design/authority/guarantee questions; architect resolves and owner ratifies scope/contract changes. |

Escalate missing evidence, unreproducible identities, guarantee contradictions, scope/baseline changes and publication-state violations. Increase depth for uncertainty/interactions regardless of file type. Model/reasoning choice is an assignment choice, not a permanent provider rule. Never replace a required check with reasoning or a cheaper proxy.

Documentation-only changes require baseline/status, complete tracked/untracked scoped diff and content/consistency review, `git diff --check` (plus checks covering new files), internal links/anchors and prohibited-path inspection; no unnecessary Cargo/native runs. Rust changes require all four desktop-probe Cargo checks in the [verification skill](../.agents/skills/desktoproomie-verify/SKILL.md), relevant component checks and mission-specific tests. Apply formatting only when authorized/appropriate using `cargo fmt --manifest-path experiments/desktop-probe/Cargo.toml`. Build success alone is insufficient.

Actual X11-session checks depend on the WM and compositor. Automated tests cannot prove focus, click-through, managed movement or pointer recovery on the desktop; owner observations, injected failures and CI remain distinct. Preserve required meaningful pure-logic/transition tests and test identities; never weaken checks to accommodate a move. Record actual outcomes, pending/untested cases and accepted limitations without fabricating host acceptance.

## Lifecycle

1. Architect supplies just-in-time research/design when needed, then a bounded specification and owner-ratified decisions; scoped read-only planning and independent design review precede execution where required.
2. Implementer executes the explicit assignment after inspecting baseline/status/contracts; verifier records applicable checks and full scoped diff.
3. Independent review examines an exact identifiable candidate; corrections follow the incremental review procedure. No automatic next mission.
4. Only with explicit publication authority, publish verified scoped work under the restrictions below. Independently review the exact pushed-SHA diff and matching CI, even if pre-publication review already occurred.
5. Owner performs required host acceptance after source/CI review, or the specified documentation/cold-start gate. Record actual evidence and qualifications, then owner approval of the exact candidate. Publication and CI are not acceptance.
6. Update evidence/checkpoint only within authorized paths, preserving tested-source versus evidence identities. Owner manages merge and the next assignment. DR-W01's independent cold-start exercise is a separate DR-W01-D gate; implementing these documents does not satisfy it.

## Mission-scoped publication

**Default:** no branch creation/switch, commit, push, merge, discard or scope advancement without explicit authority. Old examples and previous missions grant no standing permission.

A specific owner assignment may authorize creation/switch to a named mission branch, expected starting branch/full base SHA and explicit commit/push permission. Only verified mission-scoped paths may be committed; use an ordinary non-force push to `origin` on that branch. Inspect actual branch, HEAD, tracked/untracked changes and live remote state before editing; confirm the approved baseline. Fast-forward-only synchronization requires explicit instruction and safety. Inspect complete diff, status, HEAD and intended staged paths before committing; check remote again before publication.

On branch/base mismatch, divergence, unexpected remote movement, unrelated dirty owner changes or rejection of an ordinary non-force push (including a non-fast-forward rejection): **stop and report**. Do not automatically merge, rebase, force, discard or reconcile. Preserve unrelated owner work.

The implementer must never directly push `main`, merge, force-push, rewrite published history, delete branches or create releases/tags. Do not change Git configuration or relocate the repository during a documentation mission. Owner controls acceptance and merges. Report any actually observed CI and exact publication result; a successful push/CI is not acceptance.

## Identifiable candidates and incremental review

Use a full commit SHA or a frozen uncommitted snapshot bound to a pinned full baseline commit, reproducible exact Git tree identity, complete changed-path inventory including untracked additions, and locally retained reconstruction material sufficient to reproduce that tree. Use the independently supplied expected tree and the supported raw-byte, path and mode contract. A mutable branch, descriptive label or editable snapshot metadata alone is insufficient. DR-W02 P01 and section 5 supersede only the routine patch/content hash requirement in DR-W01 section 6 and the former paragraph here. Historical evidence and explicit mission-specific integrity requirements remain binding. Separate tested code/build inputs from later documentation/evidence and publication revisions.

Review records identify reviewer, candidate, contract revisions, actual scope, prior reviewed candidate, stable finding IDs/severity/status, evidence consumed and limits. A previously reviewed candidate with open findings is a valid comparison anchor, not an accepted baseline. Carry unresolved findings forward; renaming candidates never resets them.

For corrections, make the prior-reviewed-to-new delta, affected context and approved-baseline-to-new cumulative reconstruction accessible. Keep cumulative reconstruction locally and make it available when the receiver needs it. Prefer direct authorized repository or local access. When direct access is unavailable, transfer the minimum the receiver needs. Review the correction, affected context, applicable regressions and retained findings with stable IDs. Reuse prior coverage for identifiable unchanged material within its actual scope. A changed candidate SHA or snapshot hash alone leaves traceable prior coverage valid. Expand review to the affected scope when identity traceability or prior coverage cannot be established, or changes to requirements, dependencies or interactions invalidate the review basis. Mechanical checks cannot establish semantic coverage. A cumulative PASS requires a traceable review basis.

Distinguish fixed, open, rejected-with-approved-rationale and deferred findings. Blocking findings prevent technical acceptance. Deferring a mandatory requirement requires explicit architect/owner contract change, never an invented PASS. Preserve independent exact pushed-SHA/CI review and owner acceptance gates.

## Evidence and handoffs

Preserve mission-required raw evidence/reproducibility artifacts in approved locations with revision identities. No universal redundant archives, full logs or file hashes are required beyond the mission/candidate identification needs. Evidence preservation is separate from consumption: provide a compact claim-to-evidence map; reviewers inspect what substantiates the claims/findings and state what was consumed versus merely checked as preserved. Evidence presence is not inspection.

Prefer direct authorized repository access, direct authorized local access, compact summaries, focused patches, individual files and, exceptionally, complete archives, in that order. The receiver identifies the additional material needed and requests missing access explicitly. Use one self-contained transfer unit whenever practical if the necessary specification is inaccessible. Prefer deterministic toolkit results to repeated manual inventories, hashes or logs.

Every inter-agent assignment and handoff identifies **COPY** for text the owner must transfer, **UPLOAD** for explicitly authorized files the receiver needs, **RETAIN LOCALLY** for reconstruction and evidence kept in place, and **AVAILABLE ON REQUEST** for supplementary material. Collapse empty categories where actions remain clear and state explicitly when no upload is required. Apply recipient-specific disclosure authority and retain historical reconstruction material without automatic transfer or deletion.

Separate local checks, matching clean-environment CI, independent review, owner-native observations, controlled/injected tests and pending/untested cases. Record full reviewed executable SHA independently of documentation-only revisions. An empty source/build/CI diff proves unchanged inputs, not new checks or host acceptance. Historical dates/contracts and failed observations stay historical; add lifecycle pointers only within authorized scope.

For fresh-session/cold-start work, the assignment may explicitly identify owner-authorized private review evidence for the intended reviewer. Record stable revision/hash, scope, access location, authorization, availability and actual consumption. Missing required access leaves the affected gate pending. Keep private artifacts outside public repositories/diffs; include only authorized non-sensitive references/summaries publicly. Private provenance is not hidden execution authority or a replacement for the explicit assignment; previous conversations are unnecessary.

Return a compact handoff with mission/spec revision; actor/role overlap and applicable context/risk; branch/base/candidate; scoped changes; actual commands/results and pending checks; evidence paths and consumed/preserved limits; review anchor/open findings; limitations; next authorized gate; starting/ending HEAD and final status; and authorized publication state, new commit/pushed SHA/result or explicit no commit/push. Link detail rather than pasting logs. Never infer acceptance across executable changes.

Where producer records do not establish them, report actual actors, commands, outcomes and capability limits, and distinguish evidence consumed from evidence merely located or retained. Record actual Git state and publication results separately from publication authority. The toolkit's derived handoff reports mechanical binding and recorded outcomes from selected producers alongside attributed human statements. Preserve visible failures, unbound or incomplete evidence and pending gates under the [I3 outcome and transfer contract](plans/DR-W02-SPECIFICATION.md#i38-output-outcome-and-transfer-contract). A [manual handoff](plans/DR-W02-SPECIFICATION.md#i32-purpose-and-command) remains available with the same identity, review-chain and transfer discipline.

## Automation boundary

[DR-W01](plans/DR-W01-SPECIFICATION.md#10-dr-w02-boundary) defines the prerequisite for separately specified, reviewed and owner-approved tooling. Exact I3-A acceptance satisfies that prerequisite for the approved toolkit scope. The [ratified DR-W02 contract](plans/DR-W02-SPECIFICATION.md#part-d--ratified-i3-interface) and [local verification toolkit](../tools/verification/README.md) define the supported interfaces and boundaries. Each use remains subject to applicable assignment authority. Derived outputs remain subordinate to canonical inputs and cannot supply semantic review, execution authority, finding dismissal, scope advancement, publication or acceptance. The separate authorization requirements for execution, automation, agent orchestration or expansion, publication and acceptance remain binding. Merge remains owner-controlled.

# Mission workflow and authority

## Effective authority

Apply the proposed DR-W03 rules below only after verifying the [local activation record and effective point](plans/DR-W03-SPECIFICATION.md#candidate-and-activation). Until then load the pre-activation workflow with `git show 8c9efe14dfae20a7be3bc93c7a9ff177e6bee8d6:docs/WORKFLOW.md`. Report a missing or conflicting authority record before relying on any new grant.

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

When consolidating, preserve unique facts and revision identities in their owning records before removing duplicates; do not bulk-modernize historical contracts. Reconcile stale live publication labels against verified local and live remote Git state, identifying revisions and evidence checked. A local commit alone does not prove publication. If remote state cannot be verified, mark it unverified and escalate. Preserve historical labels as dated observations and route current summaries to the correction. Reconciliation establishes publication state only.

## Roles and scope

The owner authorizes one bounded mission at a time. A new owner-authorized delivery assignment grants its implementer scoped implementation, verification, corrections, local commits, arranging independent review, publication when designated and gated, and routine closeout, subject to express restrictions and mission-specific gates. A reviewer, verifier, architect or preparation-only assignee acts within the assigned role and scope. Role overlap requires an applicable grant.

- **Architect:** conducts assigned external/comparative research and resolves consequential architecture, ownership, guarantee and mandatory requirement questions for owner ratification.
- **Implementer:** delivers the assigned scope and preserves owner work. Architectural adoption, roadmap advancement and unrelated research require separate authority.
- **Verifier:** runs applicable deterministic checks and records inputs, results and limits. The implementer may verify with overlap disclosed.
- **Independent reviewer:** issues a semantic verdict, findings and the routine technical acceptance disposition under the [lifecycle](#lifecycle). Review requires an independent actor/session and exact candidate access. Candidate authors cannot issue independent PASS, including from another session.
- **Owner:** controls consequential architecture, scope expansion, mandatory requirement changes, actual host acceptance or its explicit qualifications, merges, releases and workflow ratification.

Escalate consequential ambiguity before dependent work and preserve finding dispositions. Broader delegation, parallel implementers, new orchestration and private evidence disclosure require separate authority.

## Assignments and context loading

Use compact assignments that identify assigning authority, mission, role, output, canonical specification and approved revision/amendments, branch and full starting SHA, allowed paths, exclusions, applicable checks and next gate. Identify the publication binding and any cleanup grant when applicable, deviations from standing authority, and the prior reviewed candidate and open findings when relevant. Reference canonical requirements and stop conditions. Include tool instructions only when operation depends on them. Toolkit descriptors and reports derive from these inputs.

Bootstrap through [INDEX](INDEX.md#reading-profiles). Before assigned actions, selectively load applicable ARCHITECTURE, INVARIANTS and WORKFLOW obligations and record applicability or justified non-applicability. Load affected technical contracts for implementation/review, owning documents and authority sources for documentation, and exact candidate/review/evidence records for publication/acceptance. Load historical material where a current claim, requirement or finding depends on it. Missing required authority, evidence or access blocks dependent work.

Keep launch settings, model identity, reasoning level and session advice in separately maintained advisory guidance. Prefer inexpensive capable models and proportionate reasoning, with premium models reserved for exceptional difficulty. Preserve required reviewer independence, access and capability.

Prefer the existing session for focused corrections with traceable coverage. Start a distinct session when independence requires it. Evaluate other session changes by role and context needs. Before resetting, preserve decisions, identities, open findings and evidence anchors. Reconstruct from the assignment, repository and explicitly authorized evidence without depending on previous conversations. No automatic resets or message-count thresholds.

## Risk and verification

Use deterministic tools with minimal model reasoning for hashes, identities, diffs, inventories and path/link checks. Model judgment interprets requirements, consequences and evidence; mechanical success does not establish semantic correctness. Record the highest applicable risk profile and rationale in assignment/handoff. These reasoning/review-depth defaults are advisory; they cannot reduce required gates or independent review.

| Profile | Advisory effort and review depth |
| --- | --- |
| Low — mechanical documentation/navigation, no semantic/policy change | Minimal effort for scoped deterministic checks. Apply the lifecycle classification. |
| Moderate — bounded behavior or substantive documentation/policy within approved architecture | Standard reasoning and requirement-to-evidence mapping; review affected contracts, changed behavior and adjacent interactions. Required automated checks, meaningful tests, independent source/documentation review, matching CI and owner-native gates apply as specified. |
| High — architecture/guarantee changes, authority ambiguity, evidence conflict or safety-sensitive ownership/lifecycle/IPC/rendering regression | Deep reasoning and expanded cumulative review of affected ownership, failure paths, contracts and proof boundaries. Pause dependent execution for unresolved design/authority/guarantee questions; architect resolves and owner ratifies scope/contract changes. |

Escalate missing evidence, unreproducible identities, guarantee contradictions, scope/baseline changes and publication-state violations. Increase depth for uncertainty/interactions regardless of file type. Never replace a required check with reasoning or a cheaper proxy.

Documentation-only changes require baseline/status, complete tracked/untracked scoped diff and content/consistency review, `git diff --check` (plus checks covering new files), internal links/anchors and prohibited-path inspection; no unnecessary Cargo/native runs. Rust changes require all four desktop-probe Cargo checks in the [verification skill](../.agents/skills/desktoproomie-verify/SKILL.md), relevant component checks and mission-specific tests. Apply formatting only when authorized/appropriate using `cargo fmt --manifest-path experiments/desktop-probe/Cargo.toml`. Build success alone is insufficient.

Actual X11-session checks depend on the WM and compositor. Automated tests cannot prove focus, click-through, managed movement or pointer recovery on the desktop; owner observations, injected failures and CI remain distinct. Preserve required meaningful pure-logic/transition tests and test identities; never weaken checks to accommodate a move. Record actual outcomes, pending/untested cases and accepted limitations without fabricating host acceptance.

Native regression testing of previously accepted, unchanged behavior defaults to owner-driven manual testing, supplemented by existing logs and simple read-only state queries where necessary. Applying this default on a changed path requires independently reviewed equivalence for the behavior being reused. New correctness guarantees, causation claims, mandatory independent witnesses and explicit acceptance gates retain their specified evidence requirements. Specialized automated verification must justify its cost through a concrete correctness requirement or meaningful reduction in total effort. For each manual run, retain executable hashes, actual argv, session identity and raw logs. Record environment and source identities where material to the claim.

**Content verification classes** (effective for a content family only after independent review, owner ratification, authorized installation of this section, and engineering qualification of that family's admission envelope):

| Class | Boundary and required evidence |
| --- | --- |
| 1 · Ordinary compatible content | Same qualified executable, evaluator, host behavior and admission envelope. Use shared automated structural, identity, timing and bounded sampled admission against the last approved profile/content, including changed joins. Obtain focused owner visual approval of changed playback, seams, transitions and contact, with no material new coverage or interaction concern. Keep compact provenance and a rollback selection. When the qualified executable, evaluator and admission envelope are unchanged, **no engine edit, rebuild, independent engineering review, CI run or unrelated host/native regression is required** (this carves Class 1 content out of the Lifecycle Semantic engineering review gate). |
| 2 · Supported-feature or guarantee impact | A change that exercises supported features beyond their qualified envelope, affects movement, framing, contact, support or material coverage/interaction, or leaves compatibility uncertain requires architect disposition and affected-path engineering verification. Use independent semantic review and focused native evidence as applicable. Admission rejection blocks adoption pending resolution. Unsupported inputs need an authorized admission or engine change. |
| 3 · Engine or admission capability | Changes to code, dependencies, supported content features at the engine boundary, evaluator, schema, validator, renderer, loader, host or bundle/content admission contract use the established engineering checks, independent semantic review, matching CI where applicable and the mission's owner-native gates. |

Prefer restart activation. For compatible content packaged with a build, a rebuild alone leaves unrelated accepted engineering evidence eligible for reuse only when a **deterministic** source, build-input, manifest, lockfile and toolchain diff demonstrates that only the admitted content input changed and no affected execution path changed; the changed content still completes Class 1 admission and focused owner visual approval, and actual new executable and build identities are recorded with the content record. Toolchain, dependency, code or unexplained differences require affected-scope Class 2/3 review. Class 1 provenance consists of exact candidate/prior content and bundle hashes, evaluator and tool/executable identities, admission result and limitations, owner disposition, activation selection and rollback. Focused visual approval can include an owner runtime trial. Automated admission cannot infer artistic approval, continuous validity or native input behavior.

**Derived and new asset families.** Content that changes pinned bundle bytes (such as new animation/expression data, derived skeletons or altered artwork) remains outside Class 1 and must fail the identity gate until a separately assigned Class 3 capability binds approved base and derived bytes and establishes compatibility of format/features, rig/skin/slot/constraint and attachment references, pinned clips and timing, anchors/framing, atlas layout/PMA/resource bounds, and sampled geometry/alpha of affected poses and joins (including indirect artwork changes). Once that capability is qualified, ordinary additions inside its envelope may use Class 1. New runtime controls, additional supported features and guarantee changes remain engineering work.

## Lifecycle

Obtain architect resolution, independent design review and owner ratification for consequential decisions before implementation where required. Inspect the assigned baseline and contracts, verify the complete candidate, and retain exact identity.

| Candidate | Review basis for the exact candidate | Acceptance disposition |
| --- | --- | --- |
| Semantic | Independent PASS for changes to code, tests, architecture, policy and documentation affecting behavior, requirements, guarantees, decisions, limitations, acceptance claims or meaning of evidence. Carry unresolved findings and traceable prior coverage. | Reviewer supplies the semantic verdict and routine technical acceptance disposition. Acceptance remains pending until every applicable gate passes. |
| Mechanical | Deterministically prove equivalence or faithful transcription of established results against an authoritative source. Verify complete scope, links, provenance and exact identities. Route uncertain or substantive changes to semantic review. | Once all applicable gates pass, record mechanical verification and completed acceptance on that basis. No new semantic verdict is issued. |
| Mixed | Bind the complete exact candidate to independent PASS for all semantic content and deterministically verify the mechanical remainder, including that it has no effect on reviewed requirements, interactions, tests or build inputs. Review only uncovered or invalidated semantic scope. | Record the semantic verdict and mechanical result separately. Acceptance remains pending until every applicable gate passes. |
| Preparation-only | Follow the assigned preparation checks and stop at the assigned review gate. If semantic review is separately assigned, record its verdict within that scope. | Preparation alone grants no implementation, publication, activation or completed mission acceptance. |

Apply the [Class 1 content exception](#risk-and-verification) to the Semantic engineering review gate when its conditions are met.

Record independent verdict, publication receipt, matching CI, native evidence and completed acceptance as separate facts. Resolve blocking findings and pass required pre-publication gates before pushing. A required owner-native gate defaults to after independent PASS and required publication/CI checks, or after independent PASS and local verification for a local-only mission. Follow a different sequence when explicitly approved. Required failed, missing or unbound evidence blocks completed acceptance. After all gates pass, record the exact accepted identity and qualifications. Routine closeout transcribes established results and follows the mechanical row where equivalence is demonstrable. The next mission requires its own assignment.

## Mission-scoped publication

A delivery assignment designates the mission branch, exact destination repository and full ref, and expected starting remote ref SHA. Use `origin` and the same named branch unless the owner explicitly grants an exception. Missing designation or a missing or different live ref blocks publication. Branch creation/switch, synchronization and discard require separate explicit direction. Preserve fast-forward-only synchronization.

Before editing, inspect branch, HEAD, tracked/untracked state and applicable live remote state. Before committing, verify complete diff, intended staged paths/tree, status and HEAD. Confirm the staged/committed tree matches the exact candidate basis. Immediately before pushing:

- Resolve the effective push endpoint, including push URLs and rewrites. Verify it is the single authorized destination and read the live expected ref from that endpoint. A tracking ref or a read from a different endpoint cannot establish this.
- Verify the exact local HEAD and remote ancestor. Inspect every commit and its changes in the outgoing remote-to-HEAD range, including omissions or transient changes hidden by the final tree. Require the entire range to be mission-authorized and verified. Reject unrelated or unauthorized commits, including any already present at the local starting HEAD.
- Bind the intended SHA, tree and complete scoped diff to the [lifecycle review basis](#lifecycle) and satisfy all pre-publication gates. Use an ordinary non-force push of only the intended ref. Required CI produced by this push is a post-push check.

Verify the actual ref at the authorized endpoint, exact commit/tree and scoped diff, and successful required CI for that SHA. Record the run identity and actual outcomes. Unchanged publication uses these deterministic checks and existing review coverage. Drift invalidates the affected binding.

On branch/base mismatch, divergence, unexpected remote movement, unrelated dirty owner changes or ordinary push rejection, **stop and report**. Do not automatically reconcile, merge, rebase, force or discard. Implementers must never directly push `main`, merge, force-push, rewrite published history, delete branches or create releases/tags. Preserve Git configuration and repository location during documentation missions.

## Identifiable candidates and incremental review

Use a full commit SHA or a frozen uncommitted snapshot bound to a pinned full baseline commit, reproducible exact Git tree identity, complete changed-path inventory including untracked additions, and locally retained reconstruction material sufficient to reproduce that tree. Use the independently supplied expected tree and the supported raw-byte, path and mode contract. A mutable branch, descriptive label or editable snapshot metadata alone is insufficient. DR-W02 P01 and section 5 supersede only the routine patch/content hash requirement in DR-W01 section 6 and the former paragraph here. Historical evidence and explicit mission-specific integrity requirements remain binding. Separate tested code/build inputs from later documentation/evidence and publication revisions.

Review records identify reviewer, candidate, contract revisions, actual scope, prior reviewed candidate, stable finding IDs/severity/status, evidence consumed and limits. A previously reviewed candidate with open findings is a valid comparison anchor, not an accepted baseline. Carry unresolved findings forward; renaming candidates never resets them.

For corrections, make the prior-reviewed-to-new delta, affected context and approved-baseline-to-new cumulative reconstruction accessible. Keep cumulative reconstruction locally and make it available when the receiver needs it. Prefer direct authorized repository or local access. When direct access is unavailable, transfer the minimum the receiver needs. Review the correction, affected context, applicable regressions and retained findings with stable IDs. Reuse prior coverage for identifiable unchanged material within its actual scope. A changed candidate SHA or snapshot hash alone leaves traceable prior coverage valid. Expand review to the affected scope when identity traceability or prior coverage cannot be established, or changes to requirements, dependencies or interactions invalidate the review basis. Mechanical checks cannot establish semantic coverage. A cumulative PASS requires a traceable review basis.

Distinguish fixed, open, rejected-with-approved-rationale and deferred findings. Blocking findings prevent technical acceptance. Deferring a mandatory requirement requires explicit architect/owner contract change, never an invented PASS. Preserve all specific mission gates and required owner-native acceptance.

## Evidence and handoffs

Preserve mission-required raw evidence/reproducibility artifacts in approved locations with revision identities. No universal redundant archives, full logs or file hashes are required beyond the mission/candidate identification needs. Evidence preservation is separate from consumption: provide a compact claim-to-evidence map; reviewers inspect what substantiates the claims/findings and state what was consumed versus merely checked as preserved. Evidence presence is not inspection.

Prefer shared authorized repository or local access to commits and evidence, followed by compact summaries, focused patches, individual files and, exceptionally, complete archives. The receiver identifies the additional material needed and requests missing access explicitly. Use one self-contained transfer unit whenever practical if the necessary specification is inaccessible. Prefer deterministic toolkit results to repeated manual inventories, hashes or logs.

Identify actual transfer actions when direct access is insufficient. Use **COPY** for necessary owner-forwarded text, **UPLOAD** for explicitly authorized files, **RETAIN LOCALLY** for anchors and **AVAILABLE ON REQUEST** for supplementary material where useful. State when no upload is required. Preserve recipient-specific disclosure limits and the toolkit output schema when invoking it.

Separate local checks, matching clean-environment CI, independent review, owner-native observations, controlled/injected tests and pending/untested cases. Record full reviewed executable SHA independently of documentation-only revisions. An empty source/build/CI diff proves unchanged inputs, not new checks or host acceptance. Historical dates/contracts and failed observations stay historical; add lifecycle pointers only within authorized scope.

For fresh-session/cold-start work, the assignment may explicitly identify owner-authorized private review evidence for the intended reviewer. Record stable revision/hash, scope, access location, authorization, availability and actual consumption. Missing required access leaves the affected gate pending. Keep private artifacts outside public repositories/diffs; include only authorized non-sensitive references/summaries publicly. Private provenance is not hidden execution authority or a replacement for the explicit assignment; previous conversations are unnecessary.

Return a compact handoff with mission/spec revision; actor/role overlap and applicable context/risk; branch/base/candidate; scoped changes; actual commands/results and pending checks; evidence paths and consumed/preserved limits; review anchor/open findings; limitations; next authorized gate; starting/ending HEAD and final status; and authorized publication state, new commit/pushed SHA/result or explicit no commit/push. Link detail rather than pasting logs. Never infer acceptance across executable changes.

Where producer records do not establish them, report actual actors, commands, outcomes and capability limits, and distinguish evidence consumed from evidence merely located or retained. Record actual Git state and publication results separately from publication authority. The toolkit's derived handoff reports mechanical binding and recorded outcomes from selected producers alongside attributed human statements. Preserve visible failures, unbound or incomplete evidence and pending gates under the [I3 outcome and transfer contract](plans/DR-W02-SPECIFICATION.md#i38-output-outcome-and-transfer-contract). A [manual handoff](plans/DR-W02-SPECIFICATION.md#i32-purpose-and-command) remains available with the same identity, review-chain and transfer discipline.

## Retention and disposable outputs

Preserve unique reviews, decisions, native evidence, unresolved findings, historical provenance and exact reconstruction anchors. Preserve existing holds and paused refs, ledgers and dependencies under their access controls.

Cleanup is opt-in. A delivery assignment may grant routine removal of exact disposable paths or a named generated-output class within specified canonical roots and exclusions. Code-path permission, age, ignore status and estimates confer no deletion authority. Cleanup beyond the named bounds, including broad inventory-wide cleanup, requires separate owner authority.

Immediately before removal, enumerate exact targets and verify canonical containment, ownership and stable path identity. Refuse symlink traversal, mount crossings and targets replaced since inspection. Keep the subtree quiescent through removal. Check active users, concurrent builds, open or mapped files where observable, locks, worktrees, cross-links and dependencies inside and outside the subtree. Retain any target whose inactivity, containment, identity, dependencies or disposal basis cannot be established. Verify an accessible exact retained copy for duplicates, or retained inputs, instructions and required result identities for reproducible outputs. Keep tracked material and held, unique or paused evidence out of cleanup. Record paths, checks and actual outcomes.

## Lightweight measurement

When already available, use token usage, owner interventions, transfer counts/bytes and elapsed effort to assess the workflow. Keep sources, units and limitations with any reported observation. Reuse existing evidence and avoid new measurement infrastructure or inferred savings from incomparable work.

## Automation boundary

[DR-W01](plans/DR-W01-SPECIFICATION.md#10-dr-w02-boundary) defines the prerequisite for separately specified, reviewed and owner-approved tooling. Exact I3-A acceptance satisfies that prerequisite for the approved toolkit scope. The [ratified DR-W02 contract](plans/DR-W02-SPECIFICATION.md#part-d--ratified-i3-interface) and [local verification toolkit](../tools/verification/README.md) define the supported interfaces and boundaries. Each use remains subject to applicable assignment authority. Derived outputs remain subordinate to canonical inputs and cannot supply semantic review, execution authority, finding dismissal, scope advancement, publication or acceptance. New automation, agent orchestration or scope expansion requires separate authorization. Existing tooling remains read-only with respect to source and Git state. The mission grant and gates above govern actor actions.

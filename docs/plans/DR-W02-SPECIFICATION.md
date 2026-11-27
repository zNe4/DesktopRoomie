# DR-W02 — Deterministic verification and context efficiency

## Record and authority

- Project: DesktopRoomie (`zNe4/DesktopRoomie`).
- Architecture: **DR-W02-P-R2 — independently reviewed PASS; owner ratified 2026-11-26.**
- I1 interface: **DR-W02-I1-P — proposed; independent review and owner approval pending.**
- Architecture/design baseline: `a01` at `84f29691fa2ceffa0c35c2b333c6d22421603d94`, tree `13ffe414cd4d61a326b2240333f12a52999452a9`.
- This document consolidates R1 and the five reviewed R2 amendments. The I1 interface appendix is new proposal material, not part of the R2 PASS.
- No executable implementation, staging, commit, push, merge, branch change or mission advancement is authorized by this document. Each implementation requires its own approved interface and pinned assignment.
- Read [AGENTS](../../AGENTS.md), [STATUS](../STATUS.md), [WORKFLOW](../WORKFLOW.md), [DR-W01](DR-W01-SPECIFICATION.md) and applicable architecture/invariant obligations. Historical contracts and mission-specific requirements remain binding. P01 below explicitly supersedes the routine identity requirement it names; do not infer additional supersessions. Policy routing and operational integration belong to I3. Do not pretend that the toolkit already exists.
- D3-C-I2 remains paused and technically unaccepted at `197126db36190cfe72f46febfed7ae31c947b8a7` (`checkpoint/d3c-i2`). No resumption is authorized.

### Review and ratification provenance

The architect verified remote integration of DR-W01 via PR #3 into `a01`. The owner subsequently supplied matching local branch/HEAD/tree, clean status and live remote references. These are reported observations at the design baseline, not guarantees about a later checkout.

DR-W02-B initially returned PENDING (F01, proposal unavailable). The self-contained R1 resubmission closed F01 but received FAIL on F02 (Medium, blocking: unbound frozen candidate reference and ambiguous supersession of DR-W01 identity requirements). R2 consisted of five focused amendments: replace P01; replace section 5; append the empty-category simplification to P04; append reusable evidence references to the review responsibility; extend acceptance with negative identity/nonmutation tests. The independent reviewer returned PASS for R2, closed F02, retained F01 closure and unaffected R1 coverage, and reported no new findings. The owner then explicitly ratified R2 as independently reviewed and authorized specification persistence and I1 interface design, **not executable implementation**.

The review verdict and owner decision were supplied in the collaboration conversation; no new independent verification of their underlying private session records is claimed here. The consolidation author is the architect, not its independent reviewer. The exact consolidated document and new I1 appendix require focused fidelity/interface review. Practical identity behavior, nonmutation and the final portability gate remain untested. DR-W01's published status reconciliation remains separate; no claim of a new DR-W01 closeout or matching CI review is made here.

# Part A — Ratified DR-W02-P-R2

## 1. Purpose

Reduce AI usage, context consumption, repetitive verification work and manual file transfers through reusable deterministic local tooling and provider-independent operational policies.

Preserve evidence integrity, meaningful technical verification, independent semantic review and owner authority.

The workflow must operate without assuming access to any particular AI provider, conversational history, model, filesystem connector or archive inspection capability.

## 2. Investigation results

The architect verified DR-W01 integration into a01 through GitHub. The owner subsequently reported a clean local checkout matching the pinned remote baseline.

The local tooling inventory identified:

- `.agents/skills/desktoproomie-verify/SKILL.md`
- `.github/workflows/desktop-probe-ci.yml`

No standalone verification scripts were found by the scoped inventory.

Available local dependencies:

- Git 2.56.1.
- Python 3.14.10.

Representative D3-A, D3-B and DR-W01-F acceptance records establish recurring mechanical procedures involving scope checks, inventories, candidate reconstruction, test identities, documentation links and evidence preparation.

D3-C-I2 remains paused and technically unaccepted, separately preserved at `197126db36190cfe72f46febfed7ae31c947b8a7`.

## 3. Ratified workflow amendments

The following amendments were independently reviewed and owner ratified as R2. The toolkit and operational policy integration are not yet implemented. Existing obligations not explicitly superseded remain binding.

### P01 — Trusted local evidence and reproducible identity

Assume good-faith operation within an owner-controlled development environment.

Prefer Git-native content identities, frozen candidate snapshots and deterministic local comparisons over separate cryptographic evidence infrastructure.

Upon ratification, this policy explicitly supersedes the routine requirement for exact patch/content hashes for uncommitted snapshots in:

- DR-W01, section 6.
- `docs/WORKFLOW.md`, under Identifiable candidates and incremental review.

The replacement identity requirement is defined in section 5 below.

Separate SHA-256 patch manifests, per-file checksum manifests and archive checksums are not mandatory for routine verification.

Existing historical evidence and explicit mission-specific integrity requirements remain unchanged unless separately amended.

Distinguish locally reported verification, independently inspected evidence and owner-provided observations. Trust does not authorize unsupported claims.

### P02 — Minimum necessary context transfer

Agents shall request only material necessary for their assigned responsibilities.

Prefer, in order:

1. Direct repository access.
2. Direct local file access.
3. Compact textual summaries.
4. Focused patches.
5. Individual source or evidence files.
6. Complete archives, exceptionally.

Locally preserved evidence need not be uploaded automatically.

The receiving agent determines what additional evidence is necessary. Missing material must be requested explicitly rather than assumed available.

### P03 — Incremental review by default

Following independent review of an identifiable candidate, corrections normally require:

- Incremental changes relative to the reviewed candidate.
- Stable finding IDs and reported dispositions.
- Relevant affected source and contract context.
- Applicable regression evidence.

The complete cumulative diff must remain accessible or reproducible locally.

Uploading or rereading the cumulative diff is unnecessary when prior coverage remains traceable and valid.

Expand review when candidate identity, prior coverage, changed requirements, dependencies or affected interactions invalidate the existing review basis.

Preserve unresolved findings and exact pushed-candidate review requirements. Mechanical comparison cannot establish semantic review coverage by itself.

### P04 — Explicit transfer instructions

Every inter-agent assignment and handoff must distinguish:

- COPY: text the owner must transfer.
- UPLOAD: files the receiving agent actually requires.
- RETAIN LOCALLY: reproducibility material not needed in the receiving context.
- AVAILABLE ON REQUEST: supplementary evidence.

Explicitly state when uploads are unnecessary.

If a required specification is not already accessible to the recipient, supply it with the assignment as one self-contained transfer unit whenever practical.

Avoid requiring the owner to reconstruct instructions from multiple conversations.

Empty transfer categories may be collapsed into a single concise statement, provided the owner's required actions and any locally retained evidence remain unambiguous.

Agents must not reproduce empty handoff sections merely for formatting consistency.

### P05 — Context-independent execution

Assume each agent starts without conversational history or shared memory.

The repository is the canonical source of operational policies, approved contracts and project knowledge.

Each assignment must identify authority, mission, applicable specification, baseline, scope, required checks, exclusions and stopping conditions.

Undocumented conversational decisions cannot silently authorize execution.

Agents must identify missing context, capabilities or evidence and request the minimum necessary material.

Tooling must expose documented interfaces usable by humans and different coding/review agents.

Provider, model and reasoning-effort choices cannot alter mandatory verification or acceptance requirements.

No agent-specific hidden state is required.

## 4. Tooling architecture

Use Python 3, its standard library and Git.

Proposed entry point:

`tools/verification/verify.py`

No additional package dependencies, database, service, AI SDK or application runtime dependency.

The toolkit is a local deterministic verification instrument, not an autonomous agent.

Initial responsibilities:

### status

Inspect repository identity, branch, HEAD, tracked and untracked state, and expected baseline.

Remote verification is explicit and optional unless required by the assignment. Unavailable remote verification must not be reported as PASS.

### scope

Compare the actual candidate against its pinned baseline and authorized path inventory.

Report unauthorized changes, additions, deletions, protected-path discrepancies and unsupported file representations.

### docs

Check applicable whitespace, relative Markdown links, supported anchors and inclusion of linked files in the intended publication candidate.

External network links are not fetched by default.

Unsupported syntax or unresolved targets must be reported, not silently accepted.

### tests

Compare recorded, configuration-specific, target-qualified test-identity multisets.

Report lost and added identities, malformed or incomplete inventories, and recorded command outcomes.

Test counts alone cannot establish identity preservation.

The initial toolkit does not execute arbitrary input-supplied commands or infer semantic test adequacy.

### review

Prepare complete or incremental patches, as requested, and a compact evidence-backed handoff.

Retain cumulative reconstruction material locally.

Optional scratch reconstruction and archive creation support specific review needs; neither is mandatory for every mission.

Do not automatically bundle or transmit all evidence.

Deterministic tooling should emit reusable evidence references and compact mechanical results directly.

Agents should explain engineering judgments, exceptions, unresolved findings and limitations rather than manually reproduce mechanically generated information.

Evidence references must identify their candidate and remain resolvable within the authorized environment. Unavailable evidence must be reported when relevant.

Exact CLI syntax, input formats and implementation-level module decomposition must be specified and approved before their implementation checkpoint begins.

## 5. Candidate identity

Committed candidates use full Git commit identities.

Uncommitted candidates use:

- Pinned full baseline commit SHA.
- Reproducible Git tree identity for the exact frozen candidate.
- Complete changed-path inventory.
- Locally retained reconstruction material sufficient to reproduce that identity.

Human-readable candidate labels are navigation references, not content identities.

The Git tree identity must bind the complete candidate path set, file contents and supported Git file modes. The identity procedure must account for tracked and untracked additions, deletions, executable modes and symlinks, without silently omitting candidate material.

Repository exclusions and unsupported representations must be explicit. Unsupported or ambiguous material blocks the affected identity claim.

The verifier must be able to independently reconstruct or recompute the frozen identity without relying on previous sessions, conversational memory or unverifiable candidate labels.

Use isolated Git infrastructure where necessary. Identity calculation must not create commits, modify the live index, modify the live worktree or silently mutate the live repository.

The verifier must detect:

- Alteration of retained candidate contents.
- Changes to retained candidate paths or supported modes.
- Working-tree drift relative to the frozen candidate.
- Reconstruction material that does not reproduce the declared candidate.
- Incremental or cumulative patches that reconstruct an incorrect target identity.

A retained candidate must remain accessible or reproducible for authorized independent inspection.

Additional standalone cryptographic manifests are unnecessary unless explicitly required by the applicable contract or an unresolved integrity concern.

Git object format, canonical snapshot representation, handling of filters and attributes, supported file representations, isolated calculation procedure and exact CLI encoding must be defined and approved before I1 implementation.

These details must preserve exact candidate content identity without introducing parallel identity infrastructure.

Routine identity validation is performed locally. Reviewers need not receive or recalculate every identity unless required to establish the review basis.

## 6. Authority and permissions

The toolkit may:

- Read authorized repository and evidence inputs.
- Calculate comparisons and inventories.
- Generate patches and reports.
- Write into explicitly designated scratch/output locations.
- Perform isolated reconstructions when requested.

The toolkit must not:

- Modify live application source, documentation or Git index.
- Silently overwrite retained evidence.
- Execute arbitrary commands supplied through data inputs.
- Access unrelated private assets.
- Automatically transfer evidence.
- Reconcile branches or mutate publication state.
- Commit, push, merge or advance missions.
- Dismiss findings, grant review PASS or accept technical work.

Network access is not required for ordinary local verification.

Derived reports cite their authoritative inputs and remain subordinate to approved specifications, assignments and actual evidence.

## 7. Failure and recovery

Mechanical checks distinguish:

- PASS: stated mechanical expectation satisfied.
- FAIL: expectation contradicted.
- BLOCKED: required input or capability unavailable or unusable.
- NOT RUN: check not executed.
- NOT APPLICABLE: explicitly excluded by an applicable requirement or authorized applicability determination.

Missing, stale, conflicting, malformed or unsupported inputs must not become successful results.

An interrupted or incomplete run must not produce an overall mechanical PASS.

Prevent unintended output overwrites, path traversal, unauthorized symlink traversal and writes outside designated locations.

Preserve completed evidence and make incomplete output identifiable.

Recovery requires correcting the underlying problem and rerunning affected checks. Do not silently reconcile candidate state or weaken expectations.

Reports identify candidate, verifier revision, actual check outcomes, evidence references and limitations.

## 8. Review and trust boundaries

Mechanical verification is not independent semantic review.

The verifier may also be the implementer, provided the overlap is disclosed.

An independent reviewer must be separate from candidate authorship and must state what was actually inspected.

A modified verification tool cannot be the sole proof of its own correctness. Use independent fixture expectations, direct Git primitives or previously trusted verification procedures where applicable.

Preserve existing technical checks, owner-native acceptance, exact pushed-SHA review, matching CI obligations and publication restrictions.

DR-W02 provides no new execution or acceptance authority.

## 9. Implementation checkpoints

- DR-W02-A: Selective investigation, completed.
- DR-W02-P: Architecture specification.
- DR-W02-B: Independent architecture review and owner ratification.
- DR-W02-I1: Repository identity, scope and patch generation.
- DR-W02-I2: Documentation and test-inventory verification.
- DR-W02-I3: Compact handoffs and permanent workflow amendments.
- DR-W02-F: Practical validation, acceptance and closeout.

Each implementation checkpoint requires an explicit pinned assignment, approved interfaces, permitted paths, verification criteria and independent review.

Do not authorize implementation before architecture approval.

## 10. Acceptance criteria

Demonstrate:

1. A representative documentation mission verified without bespoke verification scripts.
2. A representative Rust workflow producing reliable scope and test-inventory comparisons.
3. An incremental correction review without unnecessary cumulative upload.
4. Detection of missing test identities, unauthorized changes, stale candidates and incomplete evidence.
5. Safe handling of malformed inputs and interrupted verification.
6. Compact handoffs with explicit transfer instructions.
7. Preservation of existing technical obligations and owner authority.
8. Independent toolkit source review and practical validation.

Use synthetic fixtures where possible. Do not resume D3-C-I2 for validation.

Include negative identity tests demonstrating that the verifier detects:

- Modified retained snapshot bytes.
- Added or removed snapshot paths.
- Changed supported file modes.
- Working-tree drift.
- Incorrect incremental reconstruction.
- Incorrect cumulative reconstruction.
- Reused human-readable labels referring to different content.

Verify that identity calculation leaves the live repository, index and worktree unchanged.

### Mandatory portability and cold-start exercise

A separate independent fresh session must operate using only:

- The exact repository candidate.
- An explicit assignment.
- Identified and authorized evidence.

The exercise must demonstrate:

- Reconstruction of mission authority and applicable requirements.
- Candidate identification.
- Selective discovery of required context.
- Incremental review carrying an unresolved finding.
- Honest handling of unavailable evidence or tools.
- Detection of stale or conflicting inputs.
- No dependence on previous conversations or hidden agent-specific state.

Include a different provider/model or materially different tool-access profile.

Record actual inputs, capabilities, consumed sources, outcomes, limitations and corrections. Rerun affected cases after corrections.

The author cannot independently award this gate.

## 11. Optimization assessment

Evaluate the reduction in:

- Bespoke verification scripts.
- Repeated mechanical operations.
- Unnecessary file transfers.
- Cumulative review material consumption.
- Repeated context reconstruction.

No numerical savings threshold is assumed without measured evidence.

Do not reduce mandatory technical verification or review depth to obtain apparent efficiency gains.

## 12. Exclusions

Outside DR-W02 scope:

- Agent orchestration frameworks.
- Automated inter-agent communication.
- Background services and databases.
- Mandatory universal review archives or checksum manifests.
- Automated semantic review.
- Autonomous mission advancement or finding dismissal.
- Application/runtime architecture changes.
- D3-C-I2 continuation.

# Part B — DR-W02-I1-P: proposed core interface contract

**Status: PROPOSED. Not part of the reviewed R2 verdict. No implementation authority.**

Risk: High (candidate/evidence identity). Existing runtime obligations apply as preservation boundaries; no application changes, native tests or Rust verification are planned for this documentation-only design. Approve the interface below independently before any executable assignment. No third-party research or dependencies are required for the proposed local design. I2/I3 interfaces are deferred until their respective checkpoints.

## I1.1 Deliverable and limits

A small Python 3.11+ standard-library CLI, invoked from the repository root with `python3 -B tools/verification/verify.py`. Git 2.43+ on Linux; the owner's reported versions exceed these proposed minimums. Verify the minimums/capabilities with tests before making compatibility claims. No installation, daemon, GUI, network requirement, dependencies, application changes, CI edits, policy-file edits or automatic upload. Proposed implementation scope is `tools/verification/` (CLI, tests and README); the eventual assignment must pin a baseline and exact allowed paths/actions. No source is implemented by this proposal.

I1 implements `status`, `freeze`, `scope`, `validate`, `diff` and `replay`. These are narrowly scoped subcommands supporting the ratified status/scope/review responsibilities. I2 handles documentation/test inventories; I3 handles final handoff formatting and policy routing. `replay` is explicit for existing supplied patches; `diff` verifies its own generated patch before calling it usable. Neither creates a duplicate archive or runs application checks.

## I1.2 Input authority and CLI

All commands take the fixed positional subcommand followed by named arguments. No shell evaluation, arbitrary command fields, scripts, globs or executable names supplied by the data inputs. Paths in CLI arguments are local paths. Options `--repo` and `--assignment` are required for status/freeze/scope/validate; repo must be the actual worktree root. Other inputs are explicit, not searched automatically. `--out` must identify a new directory outside the live repository and outside all evidence inputs; its parent must be an existing authorized, non-symlink directory. No default output collection or overwrites. Every command, including `status`, writes a final `result.json` to its own new output directory and prints a compact JSON pointer/result to stdout. `status` does not retain a candidate store. Diagnostics go to stderr. `--help` is available for each command.

Proposed command grammar (angle brackets denote arguments):

```text
status   --repo <root> --assignment <file> --out <new-dir> [--remote]
freeze   --repo <root> --assignment <file> --label <label> --out <new-dir>
scope    --repo <root> --assignment <file> --snapshot <dir> --tree <id> --out <new-dir>
validate --repo <root> --assignment <file> --snapshot <dir> --tree <id> --out <new-dir> [--live]
diff     --from <snapshot-dir> --from-tree <id> --to <snapshot-dir> --to-tree <id> --out <new-dir>
replay   --from <snapshot-dir> --from-tree <id> --to <snapshot-dir> --to-tree <id> --patch <file> --out <new-dir>
```

A snapshot directory created by `freeze` contains both base and candidate trees; `diff`/`replay` may select either of these using the explicitly supplied full tree ID. Both endpoints must share the same object format, repository identity and pinned base. `diff` can produce a cumulative patch (base to candidate) or incremental patch (prior candidate to new candidate) by selecting endpoints. Previous reviewed identity and coverage come from the review record, not from guessing which directory is latest. No combined patch is forced upon a reviewer. `scope` checks the frozen candidate, not a mutable working tree; `validate --live` separately establishes present-day raw candidate parity and current baseline. `validate` without `--live` only verifies retained material and pinned baseline binding, not the current candidate's worktree parity. No successful offline check establishes remote state.

The assignment JSON is a **derived invocation description**, not authority. An agent creates or receives it from the explicit approved assignment and verifies consistency with the referenced canonical specification. Required schema (unknown keys, duplicate keys, invalid types or missing fields block):

```json
{
  "schema_version": 1,
  "mission": "EXAMPLE-I1",
  "specification": {"path": "docs/plans/example.md", "revision": "approved-revision"},
  "repository": {"origin_url": "https://github.com/OWNER/REPO.git", "branch": "example", "base_commit": "0000000000000000000000000000000000000000"},
  "allowed_changes": ["path/to/file"],
  "required_changes": [],
  "remote_required": false
}
```

Example values only, not current authority. Paths are exact repository-relative paths; no recursive prefix/glob semantics in I1. `required_changes` must be a subset of `allowed_changes`; absent required modifications block/fail the expected scope rather than disappear. Everything outside `allowed_changes` is protected; compare actual base/candidate entries, including their modes. Treat a rename as deletion plus addition, both authorized separately. Origin identity uses the explicitly supplied exact configured origin URL (no implicit equivalence among SSH, HTTPS or optional suffixes). The spec path must be supported, accessible and identified by its approved revision in the handoff; the CLI does not interpret prose approval or decide if the descriptor is authorized. The agent records any conflict and stops. The descriptor is retained with each freeze. Do not use executable assignment content or rely on hidden session variables.

`status` checks branch, HEAD, origin URL, clean index relative to HEAD, supported repository envelope, changed path inventory (including untracked), and reports live raw status plus mismatches. Use raw enumeration and object comparisons rather than live `git status` or live `git diff`, which may invoke filters; status does not need to retain a snapshot. A dirty worktree alone is not failure when changes are explicitly allowed; any disallowed change is a scope failure. `--remote` is explicit authorization from the caller to perform read-only `git ls-remote origin refs/heads/<branch>`; no other command contacts a network. Permit only the owner-authorized configured HTTPS/SSH Git transport; reject custom remote helpers, executable URL forms and unexpected URL rewrites. The explicit remote action may use the normal trusted Git transport and its authentication configuration; it is not an arbitrary command interface. No fetch, automatic synchronization or `gh` required. Compare the single returned full SHA to the expected baseline; absent/ambiguous/unavailable results cannot pass. If remote is required and not requested or cannot be established, `status` cannot return overall PASS. Other commands report remote NOT RUN and do not claim to discharge that gate; owner/agent must retain and check the matching status observation when required. A separate status run is not mandatory before freeze when its internal checks suffice and no separate remote observation is required.

## I1.3 Canonical representation and supported envelope

Use Git **SHA-1 object format** in I1 (the current baseline uses SHA-1). Detect actual repository format; block unsupported formats. This is Git's native content identity, not an additional security claim or hash manifest. Do not choose a new object format or rewrite the repository. Retain full lowercase 40-hex object IDs, reject abbreviated IDs. Baseline identity is the specified full commit plus its resolved tree; candidate identity is the full tree ID. A label is descriptive only. The authoritative expected ID comes from the prior handoff/review record, never solely from the snapshot's own editable metadata.

Canonical tree entries represent the exact raw bytes of regular files, symbolic-link target bytes (link itself, not destination) and Git modes `100644`, `100755`, `120000`. On Linux map regular files to executable if the owner-execute bit is set, otherwise nonexecutable. Do not claim to preserve timestamps, UID/GID, ACLs, hard-link relations, special permission bits or empty directories; these are outside Git tree identity. Git directories are implicit tree nodes. Support valid UTF-8 repository-relative path names with spaces and Unicode, not control characters, NUL, backslash, absolute paths, empty components, `.` or `..`, or case-insensitive `.git` components. Reject unsupported paths before reading their contents; report safely escaped names. Linux case-sensitive path semantics apply. Reject gitlinks/submodules, special files, nested repositories, sparse checkout, unmerged or changed live index, assume-unchanged and skip-worktree flags, and unsupported worktree layouts rather than silently losing coverage. I1 supports a conventional non-bare, nonsparse worktree with ordinary `.git` directory; linked worktrees are deferred. No staged modifications in I1: require index path/blob/mode equality to HEAD, not merely `git status` output. This restriction is an explicit proposed simplification; it does not require automatic unstaging. An incompatible checkout blocks, and the owner decides recovery.

Candidate set = every baseline tracked path still present in the worktree plus every untracked, nonignored file under the repository root, with tracked deletions removed. Enumerate using NUL-delimited Git plumbing (`ls-tree`, `ls-files --stage`, `ls-files --others --exclude-standard`) plus explicit filesystem checks; do not parse human status output as a source of identity. Use actual configured ignore rules (repository `.gitignore`, `.git/info/exclude`, global excludes if configured), report that boundary and relevant policy locations; no ignored asset contents are read. Explicit required additions cannot silently be excluded by ignore rules. Detect nested repo entries/directories returned by Git and block; never walk private asset symlinks. Reject an untracked unauthorized path before reading its contents. All tracked paths remain in scope even if later ignored. Untracked files outside `allowed_changes` block freeze; changed tracked paths outside it fail scope and prevent a successful freeze. Detect raw-byte changes even if Git porcelain hides them. File/directory replacements may be represented as a deletion plus additions if all paths are representable and authorized; do not descend through a symlink ancestor. If a tracked path is blocked by a non-directory ancestor, treat as absent only when the ancestor replacement itself is explicitly enumerated and represented; otherwise BLOCKED. Empty directories and ordinary ignored build outputs are outside the tree, not proof of no unrelated machine changes.

Read regular files and symlink leaves without following links, using directory-relative no-follow access (or equally safe Linux filesystem primitives). Do not read outside the authorized root through directory or leaf symlinks. A symlink leaf may target outside the root because only the literal target bytes are read; do not dereference it at any step, including patch verification. If the no-follow envelope cannot be established, block. Reject unsafe output destinations and evidence traversal before writes.

### Filters and attributes

Baseline blobs are the committed raw Git object bytes. Candidate bytes are actual raw filesystem bytes, not cleaned, normalized, smudged, text-converted or LFS-expanded by Git. Hash using `git hash-object --stdin --no-filters` (with `-w` only in isolated storage). Disable external diff and text conversion for generated patches. Never execute a filter, hook, external diff, filesystem monitor, or checkout a snapshot. Git attributes/configuration may affect a later owner staging operation; raw-byte identity is deliberately independent of that operation. Report the raw representation explicitly and require a comparison with the actual staged/committed tree before any later publication equivalence claim. A transformed tracked file may appear as a raw difference even when porcelain is clean; report the discrepancy, do not normalize to force PASS. An unrepresentable/unsupported patch blocks patch verification, not an excuse to omit a path. Attributes are ordinary candidate files if tracked or included. No claim that the raw snapshot is the exact publication tree until verified. The current owner-controlled repository is the trust boundary; do not treat arbitrary untrusted Git repositories/configs as safe to execute.

## I1.4 Freeze and retention procedure

Use a new private output directory outside the source tree and a self-contained isolated bare Git object store, with no alternates pointing to live objects, no source index updates, no commits or publication refs. Restrict output permissions to owner access (0700 directories/0600 files where applicable). Git's isolated files must be inaccessible to other users by the enclosing permissions. Store raw blob/tree objects, not a second full source archive. Shared identical blobs in the base and candidate are naturally deduplicated within this store. No network or application execution.

1. Check the explicit assignment, repo and baseline. Read HEAD tree using Git plumbing; reconstruct it in the isolated store from raw committed entries and verify the resulting tree equals the pinned commit's tree. Copy raw blobs by object reads and rehash in isolated storage; no checkout, filters or hooks.
2. Enumerate the candidate set, check supported path representations and capture raw entries. Store raw blobs in the isolated store; construct canonical tree via a temporary isolated index (`update-index --index-info` with NUL records and `write-tree`) or equivalent native Git tree plumbing. Verify all captured blob IDs match the bytes inserted, and validate canonical tree identity. No application code is executed.
3. Compare path sets, raw blob IDs and supported modes with the base. Record actual changed paths and protected-path differences. Fail on unauthorized/missing required changes. Run a stability check before sealing: re-enumerate, recheck branch/HEAD/index and compare live path set, supported modes and raw contents to the captured tree. No atomic filesystem snapshot is claimed: the caller must keep the checkout quiescent, and later live validation remains required when asserting parity. Detect observed changes and stop; no retry that silently adopts a different candidate.
4. Write `snapshot.json` with schema version, mission, label, object format, baseline commit/tree, candidate tree, derived changed entries, ignore boundary, representation, assignment reference and verifier identity; retain `assignment.json` and isolated `objects.git/`. A label is scoped to the mission and retained directory; never overwrite or reuse an existing reference. An independent prior record binding label to expected tree catches reuse across directories. The CLI cannot discover arbitrary external duplicate labels; consumers must use explicit expected trees and must not infer identity from labels.
5. Emit `result.json` only after success/failure is finalized. A successful freeze is identifiable by a complete result with PASS; failed or interrupted output is incomplete evidence, not a snapshot usable as PASS. No mandatory patch at freeze time; a valid store is reconstruction material and `diff` creates the complete patch on demand. A later correction can use the previous store without repeating the earlier review.

Source-side Git commands are read-only; disable optional locks, filesystem monitor and hook-triggering operations, avoid source index refresh, and ignore ambient Git repository/index/object-directory override variables. Isolated commands use explicit git-dir/index paths, no inherited alternates, system/global Git configuration, custom hooks, external diff/textconv, or network. Use fixed locale and explicit deterministic diff options. The source's actual ignore configuration is read only for the stated scope semantics. Any unsupported config that prevents the defined nonmutation/read-only behavior blocks the operation. Do not mutate live Git config. No use of `git add`, `git stash`, `git checkout`, `git worktree add`, `git commit`, `git fetch`, `git gc` or `git reset` in the live repository.

## I1.5 Validation, diff and replay

`validate` requires an independently supplied expected full tree ID and validates metadata, baseline binding, completeness and object contents, not just file existence. Resolve retained tree and all reachable entries, verify raw blob bytes against their declared native Git object IDs and rebuild the canonical trees in new isolated scratch storage. Compare rebuilt IDs to declared base and externally expected candidate identity. Detect missing, altered or invalid objects, modes/path sets, incorrect metadata and conflicting expected identities. Validate baseline commit/tree against the supplied source repository and assignment (without using a mutable branch as its identity). The retained store need not contain a commit object: only base and candidate trees and their reachable objects are required. Without the source or a required independently identified baseline record, baseline binding cannot PASS. No external digest manifest is necessary. `--live` additionally repeats the exact candidate enumeration/raw content and mode comparison against the expected tree and verifies pinned live HEAD/index; does not re-freeze or change the snapshot. Scope uses validated retained objects and recomputes changed entries rather than trusting a recorded list. If retained metadata or the evidence store itself is changed, the independently supplied expected identity and base binding still govern.

`diff` and `replay` require complete successful endpoint snapshots with explicitly selected expected IDs and compatible base/repository metadata. Revalidate retained object graphs and metadata before use, including base-tree agreement between the snapshots. They are offline object comparisons, not proof of the live baseline or review coverage. For cumulative use select the pinned base tree from the destination snapshot as source; for incremental use select the previous reviewed candidate tree from its retained snapshot. Explicit endpoint IDs are required even when the directories are the same. Copy only necessary objects to isolated scratch; use Git tree-to-tree diff with binary payloads, full object IDs, no rename detection, no external diff/textconv, no color, fixed prefixes/context, deterministic algorithm and quoting; disable configurable indent heuristics/order overrides and any other nondeterministic rendering. The caller must supply the independently known base tree as the source endpoint for a cumulative patch; matching metadata alone does not establish authority or baseline provenance. No user-defined diff drivers. The proposed fixed representation is Git unified binary-capable patch with three context lines, `a/` and `b/` prefixes, `--full-index`, `--binary`, `--no-renames`, `--no-ext-diff`, `--no-textconv`, `--no-color`, `--diff-algorithm=myers`, `--no-indent-heuristic`, `core.quotePath=true`, stable locale. Git-version-dependent formatting is allowed if the endpoint identities and strict replay agree; no cross-version patch-byte identity claim. Mode-only, binary, symlink, add/delete and normal content changes must be verified. If no changes exist, emit an empty patch and PASS only if the validated endpoint trees are identical.

Before `diff` reports success, and for any supplied `replay` patch, reconstruct the `from` tree into a scratch index (no checkout), apply with strict Git cached patch application (`git apply --cached --binary --whitespace=nowarn`; no `--3way`, `--reject`, `--unsafe-paths`, whitespace fix, fuzz or permissive fallback), then `write-tree` and compare the full resulting tree ID with the independently declared `to` ID. Whitespace diagnostics are a separate documentation/technical obligation; `nowarn` here preserves bytes, not a whitespace PASS. Reject malformed paths, unsafe patches and target identity mismatch even if the patch applied. Empty patch only passes identical trees. This one forward replay validates generated reconstruction, not independent semantic review. Reverse reconstruction is optional and can use swapped endpoints with a new `diff` or a separately authorized check; do not repeat full reconstructions without a concrete requirement. Retain only requested patch, metadata and compact results; remove tool-owned temporary scratch only under its designated output root. Existing evidence directories and snapshot objects are never modified.

## I1.6 Output, status and recovery

Common result schema v1 (JSON, UTF-8, stable key order, sorted paths and checks, no ambient host secrets). Required fields: `schema_version`, `command`, `mission`, `derived: true`, `verifier`, `baseline`, `candidate_tree` (null where not established), `checks`, `mechanical_outcome`, `evidence`, `limitations`. Endpoint operations also include explicit `from_tree`/`to_tree`. `verifier` includes tool schema/version, source baseline/HEAD if available, and native Git tree identity of the tool's executable source set as actually used (for an unpublished verifier, raw files identified by repository-relative paths and modes; use the same isolated object procedure or report identity BLOCKED). Do not claim a clean HEAD identifies dirty verifier source. Avoid recursive self-validation by computing the verifier source tree as a raw mechanical input, not running the verifier on itself. Record Git and Python versions. `checks` contains stable check ID, PASS/FAIL/BLOCKED/NOT RUN/NOT APPLICABLE, short reason and relevant evidence references. `evidence` references are relative to the declared output/snapshot or explicit authorized input; no automatic bundling. Scope change entries include path, old/new mode and native blob ID (null for absent), change classification, authorization result. Report complete actual inventory when established, not just counts. Detailed stdout/stderr from failures can be retained on demand; do not require large logs on successful ordinary checks.

Exit code 0 = all checks required by the invoked operation PASS; 1 = a required mechanical expectation FAIL; 2 = BLOCKED, invalid input, unsupported or incomplete (including missing required checks); if both FAIL and BLOCKED occur, return 2 and preserve both. NOT APPLICABLE requires explicit reason; optional NOT RUN cannot imply it passed. Nonzero native command results are not discarded; classify by actual reason and preserve the relevant diagnostics. Unexpected exception or interruption returns nonzero, with no successful final record. Atomic final-result creation in the new directory marks completion; an interruption before this leaves an incomplete directory that later readers reject. No automatic repair, no overwrite/resume of incomplete results; caller chooses a new output directory and reruns after resolving the issue. A PASS applies only to the named operation and inputs, not other gates or mission acceptance. If inputs or the designated output cannot be safely opened, report a structured failure on stdout without creating or changing files. No dynamic timestamps or random paths in canonical identity; observed times/locations may be separately recorded, and exact JSON reproducibility is understood relative to identical declared inputs/versions/observations.

## I1.7 Required independent test matrix before I1 acceptance

Use standard-library `unittest` and disposable synthetic Git repositories under authorized temporary directories. Fixtures create their own commits/index changes only in those fixture repos; no test mutates the real checkout. No application, GPU, native tests, network or private assets. Remote behavior tested via a local bare fixture or controlled injected outcomes (clearly labeled); live remote observations remain separate. Expected tree identities and patch effects must be established by direct independent Git plumbing and raw filesystem comparisons, not solely by the implementation under test. Test fixture code, supported envelope and actual toolchain must be reviewed. At minimum:

| ID | Required demonstration |
| --- | --- |
| I1-T01 | Clean pinned conventional repo, matching branch/base/origin, stable sorted inventory; no mutation. |
| I1-T02 | Tracked edit, untracked addition, deletion, rename as add/delete, binary, executable mode, symlink literal target, Unicode/spaces; complete raw tree matches independent expectations. |
| I1-T03 | Ignored data excluded; tracked ignored path retained; required ignored addition detected; unauthorized untracked content not read. |
| I1-T04 | Wrong branch/HEAD/origin, staged changes, unmerged index, assume-unchanged/skip-worktree, sparse checkout, gitlink/nested repo, unsupported path/format/representation; visible non-PASS. |
| I1-T05 | Unauthorized change/add/delete/mode change and missing required change; all protected identities preserved only when actually unchanged. |
| I1-T06 | Raw bytes distinct from filter/attribute-normalized Git content; no filter/hook/external diff/fsmonitor execution; raw identity not conflated with publication. |
| I1-T07 | Symlink leaf target represented without traversal; ancestor escape, unsafe output path, path traversal and special files blocked. |
| I1-T08 | Retained blob/tree missing, altered bytes, changed path/mode, mismatched external expected identity, conflicting identity-bearing metadata or incomplete result rejected (annotations alone are not identities). |
| I1-T09 | Live changes after freeze, change during capture, changed base/index or repeated label with different expected identity detected; no false atomicity claim. |
| I1-T10 | Cumulative and incremental diff creation and strict replay; same-tree empty patch; binary/mode/symlink/new/delete changes; wrong patch and wrong target reject. |
| I1-T11 | Existing output/collision, malformed/duplicate JSON fields, invalid IDs, missing inputs, interruption and Git failure produce non-PASS and no usable false completion. |
| I1-T12 | Before/after live fixture worktree, index bytes, refs, object store/config and unrelated ignored files unchanged by verification, including failure cases; inspect writes and test no-follow behavior independently. |
| I1-T13 | Optional remote omitted, required remote omitted, local fixture remote match/mismatch/unavailable; no default network access. |
| I1-T14 | Self-contained retained material validated from a fresh process with only expected identities and declared inputs; no conversational state; output schema, evidence references, exit semantics and actual tool revision checked. |

Proposed routine commands (not executed or authorized now): `python3 -B -m unittest discover -s tools/verification/tests -v`, CLI help and targeted synthetic end-to-end checks, scope/diff/whitespace inspection and relevant documentation link checks. Avoid writing Python bytecode into the live source tree during verification (e.g. use `python3 -B` for test/CLI invocations or an explicit isolated cache setting); test the nonmutation boundary. All existing project checks apply if the eventual assignment changes their affected components; no Cargo/native execution is necessary for a tooling-only change unless a stronger mission obligation applies. Record real outcomes, not illustrative counts.

## I1.8 Approval and handoff

Independent reviewer assesses Part A consolidation fidelity against R1 + R2 and the new Part B interface contract. Resolve all blocking findings before owner I1-P ratification. Then an explicit pinned implementation assignment must identify the approved spec revision, actual branch/base, owner-approved existing local spec state, exact allowed files, permitted scratch locations, required checks and no publication unless explicitly authorized. Persist only approved documentation; no automatic edits to AGENTS/WORKFLOW/STATUS/INDEX or paused work. The next review can consume this local document directly; no archive, raw logs, checksums or cumulative chat transfer is required unless the reviewer asks. I1-P review is not the final independent fresh-session exercise.

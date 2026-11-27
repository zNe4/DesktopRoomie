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

# Part C — Ratified I2 interface

## I2.1 Authority, effective contract and gates

The owner ratified the complete effective DR-W02-I2 interface on **2026-11-27**, following independent design review **PASS** in `DR-W02-I2-P-R4-INDEPENDENT-REVIEW.md`. This section consolidates the original I2 proposal Part B and amendments R1–R4 into the authoritative I2 interface. It is sufficient with the existing specification and repository policies for a fresh implementation assignment; historical proposals are not required execution context.

R1 superseded conflicting or deferred original Part B §§4–7 details. R2 replaced only R1's universal bracket-opener restriction with two bounded literal forms and recognition/reference protections. R3 added only the bounded half-open seconds interval. R4 added only the bounded protocol-payload indentation exception. All unaffected requirements are preserved here. Historical evidence remains retained unchanged outside the repository.

Final amendment: `DR-W02-I2-P-R4.md`, SHA-256 `3e1cae579e3e7e814139f915418d66b4c67cdeb6c0c8e0a2558c921a2313508f`. Final independent review SHA-256: `9d9d14b20baa7de373e9daa19f7fd91d60559057219bdc3e9914f0a8d0f52eda`. I2-P-F01, I2-P-F02 and I2-P-F03 are CLOSED at design level; no new findings or known blocking corrections remain.

This is approved design, **unimplemented behavior**. Design PASS does not establish parser execution, exhaustive corpus/rendering compatibility, exact GitHub rendering equivalence, valid repository links/anchors or absence of implementation defects. The consolidation itself awaits independent consolidation review; author mechanical verification is not independent approval. Implementation requires a separate explicit pinned assignment with approved interfaces, allowed paths, checks and stopping conditions. No commit, push, merge, branch change, implementation or publication is authorized by this section. Independent implementation/source review, executed fixtures, the separate portability/cold-start exercise and owner acceptance remain required. D3-C-I2 remains paused and technically unaccepted.

Consolidation baseline: branch `a01`, approved local I1 HEAD `bfbee253ccac654b5d389671fe36fa1ff9963fba`, tree `04d5b3e17fb100425e970037fc80a38e79270758`, direct parent/published anchor `84f29691fa2ceffa0c35c2b333c6d22421603d94`. The owner approved I1 on 2026-11-27 following independent source review PASS, closure of I1 F01–F03 and 32 locally and independently passed tests. These are retained I1 observations, not new test execution or publication claims. The architect's live published-anchor reconfirmation on 2026-11-27 is complementary remote evidence. Earlier proposal/pending labels in the preserved specification prefix describe their historical checkpoints; this section records I2 ratification without changing existing canonical requirements.

## I2.2 Objectives and foundation

Extend I1 with two independent mechanical verification capabilities:

- Documentation: verify applicable whitespace, relative Markdown links, supported anchors and inclusion of linked files in the intended publication candidate. External network links are not fetched by default. Unsupported syntax or unresolved targets must be reported, not silently accepted.
- Test inventories: compare recorded, configuration-specific, target-qualified test-identity multisets; report lost and added identities, malformed/incomplete inventories and recorded command outcomes. Counts alone cannot establish identity preservation. Do not execute arbitrary input-supplied commands or infer semantic test adequacy.

This section defines I2; I3 interfaces remain deferred to their own checkpoint. Shared requirements include independently supplied candidate identities, full changed-path coverage, no live index/worktree mutation during verification, standard library and Git, explicit safe output locations, no overwriting evidence, and honest distinctions among PASS, FAIL, BLOCKED, NOT RUN and NOT APPLICABLE. Changed tooling cannot solely prove itself. Preserve the independent portability gate, runtime architecture and D3-C-I2 pause.

### Architecture and implementation boundary

Extend the existing verification tool, with no new framework. Add two commands to the existing six, using the common I1 foundation for snapshot validation, Git object identity, scope, strict inputs, exclusive evidence writes, outcome classification and verifier identity.

Implementation responsibilities (a separate implementation assignment must authorize exact paths):

| Path | Responsibility |
| --- | --- |
| `tools/verification/verify.py` | New commands and helpers |
| `tools/verification/tests/test_verify.py` | Synthetic fixtures and regression tests |
| `tools/verification/README.md` | Exact interfaces and limitations |

Retain executable helpers in `verify.py` because the present `verifier(store)` identifies only that file. Splitting executable modules would require expanding source identity coverage and is outside this interface. Existing I1 CLI and guarantees remain unchanged.

## I2.3 CLI and shared inputs

Both new commands use the I1 `scope` input convention:

```sh
python3 -B tools/verification/verify.py docs \
  --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --out NEW_DIR

python3 -B tools/verification/verify.py test-inventory \
  --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE \
  --matrix FILE --baseline-inventory FILE --candidate-inventory FILE --out NEW_DIR
```

- Baseline: pinned assignment commit and verified baseline tree.
- Candidate: independently supplied full tree identity.
- Content: validated snapshot objects, not mutable working files.
- No network or repository mutations.
- Evidence: fresh, exclusively created output directory outside repositories and evidence inputs; reuse I1 safety and validation, not weaker alternatives.
- Preserve common result schema and exit codes (`0` PASS, `1` FAIL, `2` BLOCKED/invalid/unsupported/incomplete).
- A validated snapshot identifies the examined candidate, not a future staged or published tree; verify the latter separately.

Only `status --remote` contacts the network. Existing six I1 command contracts and assignment schema remain unchanged. Reuse their raw-byte, full SHA-1, supported-mode, no-follow, scope, identity, verifier-source and output safety guarantees. The baseline is the pinned assignment commit and verified baseline tree; inventory endpoints must match the verified baseline and candidate respectively.

## I2.4 Documentation scope

| Check | Scope |
| --- | --- |
| Whitespace | Added lines in changed Markdown files, including new files |
| Markdown links | All Markdown files in candidate |
| Anchors | Referenced Markdown targets |
| Target inclusion | Exact candidate tree |
| External URL availability | NOT RUN |

Candidate-wide link checking detects invalidation of unchanged inbound links when targets or headings change or disappear. Avoid maintaining a reverse-link index.

## I2.5 Markdown language, resolution and anchors

The goal is a conservative, useful verifier for repository documentation, not full CommonMark/GFM rendering. A supported construct has the exact semantics below. The bounded literal and protocol-payload rules in I2.6 apply with their stated precedence. Unrecognized potentially meaningful link/anchor syntax is BLOCKED; it cannot silently vanish from verification. Ordinary prose outside link/heading/code contexts need not be rendered. Candidate-wide scan includes every regular `.md` or `.markdown` path (ASCII case-insensitive extension); a Markdown symlink is BLOCKED, not followed. Read raw candidate blobs, strict UTF-8, reject NUL and invalid encoding. LF and CRLF delimit lines, but bare CR is unsupported. Line positions are 1-based physical lines and 1-based Unicode code-point columns. Empty regular Markdown files are valid.

### Contexts and tokenization

Process physical lines in order. Recognize top-level fenced code before inline parsing: opener has 0–3 spaces, at least three identical backticks or tildes; optional info string after the run (backtick opener info cannot contain a backtick). Closer has 0–3 spaces, same marker, run at least opener length, then only spaces/tabs. Everything between, including fence lines, is excluded from link/heading parsing. Unclosed fence BLOCKED, with opening location. Fence-looking lines in nested blockquotes/list contexts that cannot be established as this top-level grammar are unsupported. Do not mistake inline backtick runs for fences. Inline code spans begin/end with maximal backtick runs of equal length on the same physical line; different-length runs are literal inside; unmatched runs or apparent multiline spans BLOCKED. For link labels and headings, a code span contributes its content as text; replace internal whitespace runs by one ASCII space and strip one leading/trailing space when both are present and content is not all spaces. No links inside code spans. Tildes outside fences are not code delimiters.

Outside code, a backslash escapes exactly one ASCII punctuation character (ASCII 0x21–0x2F, 0x3A–0x40, 0x5B–0x60, 0x7B–0x7E); escaped characters are literal, not syntax. Other backslashes are literal prose, but unsupported in destinations. Backslash escapes do not continue a link onto another line. A trailing backslash is ordinary prose outside a link. Unescaped link-significant tokens are processed left-to-right, consuming complete recognized constructs; nested link/image constructs are unsupported. A potential link opener `[` or `![` outside code must be a complete supported inline construct, one of the bounded literal forms under I2.6, or BLOCKED; unconsumed `]` outside code also BLOCKED unless escaped. Task-list markers `[ ]`, `[x]`, `[X]` immediately after a list marker plus space are recognized as non-link syntax. Reference-style links/definitions (including shortcuts), multiline links, link-containing HTML, explicit HTML anchors, comments and raw HTML blocks are unsupported, not skipped. Recognize `<http://...>` / `<https://...>` as external autolinks only (no whitespace, angle brackets inside or newline); other angle-tag-like constructs, including HTML comments/declarations, are BLOCKED. A bare HTTP(S) URL in prose is not an inline Markdown link under this contract; external fetching is never performed. Plain comparisons such as `a < b` are not HTML. Angle constructs starting with `<` immediately followed by ASCII letter, `/`, `!`, or `?`, or any URI/email-autolink-looking construct, must be recognized or BLOCKED. Unrecognized constructs that might alter interpretation of later lines (HTML blocks, nested/unclosed code contexts) make affected remainder uncertain and must mark affected checks BLOCKED, rather than invent definitive missing links/anchors. Continue independent safe checks/files. No interpreting link-like content in unsupported contexts as verified.

Allow ordinary paragraphs, table cells, list/blockquote prose with same-line links if context is unambiguous. Except for the complete protocol-payload spans defined in I2.6, indented lines (4+ spaces or leading tab) or nested-container code/heading syntax that could alter link/anchor interpretation are BLOCKED when they contain link/anchor/code/HTML-significant tokens. Do not treat an indented code example as a verified link, or skip a potentially genuine nested link. Unsupported heading contexts (Setext underline immediately after nonblank prose, headings in blockquotes/lists, indented heading-like lines) mark that document's heading inventory uncertain. The conservative rules can block valid Markdown; report actual incompatibilities, not waive them. Blank lines and plain thematic breaks do not create anchors. Treat a Setext-looking line as unsupported when preceded by nonblank text not itself a recognized heading, fence or thematic break. No special table/list rendering is claimed.

### Inline links and destinations

Supported syntax is `[label](destination)` or `![label](destination)` on one line, no whitespace between `]` and `(`. Label may be empty for images only; nonempty otherwise. It may contain escaped punctuation, ordinary text, inline code, and paired simple emphasis `*text*`, `**text**`, `_text_`, `__text__`, `~~text~~` (nonempty, no nesting; underscores inside alphanumeric words literal). For link resolution label styling is immaterial; unescaped nested square brackets and nested links/images BLOCKED. Destination is either a nonempty bare token excluding whitespace, unescaped parentheses, angle brackets, quotes and backslash, or a nonempty `<...>` token excluding angle brackets, CR/LF and control characters. Angle destination may contain spaces. No unescaped balanced parentheses in bare destinations, no backslash escapes in destinations (use percent encoding), no optional title, no leading/trailing syntactic whitespace inside outer parentheses, no multi-line destination. Report unsupported alternatives, not partial destination success. Link/image label formatting that cannot be safely recognized is BLOCKED. HTML entities in destinations and heading/label text (named or numeric entity-looking sequences) are unsupported; no implicit entity decoding. Bare `&` not starting an entity-like sequence is literal.

HTTP/HTTPS destinations with valid scheme spelling (case insensitive), nonempty authority and no controls/whitespace are classified external, NOT RUN for availability; do not resolve or fetch. Other schemes, protocol-relative `//`, absolute filesystem/repository-root `/`, query-bearing relative destinations and empty destinations are BLOCKED. Fragment-only `#fragment` resolves to source Markdown; a lone `#` or empty fragment is BLOCKED. Split a relative destination on the first literal `#` before decoding; a second literal `#`, any literal `?` in a relative destination, invalid percent triplet, or raw backslash is BLOCKED. Percent-decode path and fragment exactly once as strict UTF-8, never `+` as space. Reject decoded NUL/control, backslash, slash encoded as `%2F`, encoded `?`/`#`, and residual `%` (prevents double-decoding ambiguity); reject encoded dot-segments (`%2e` forms producing `.` or `..`). Literal `.` and `..` segments are allowed, provided traversal stays within candidate root. Empty interior path segments BLOCKED. Encoded spaces and Unicode are supported; exact case-sensitive paths, no Unicode normalization. A trailing slash denotes directory and cannot refer to a regular file. Resolve segment by segment against candidate tree and implicit directory prefixes, never filesystem. Root escape BLOCKED. Encountering any symlink path or symlink ancestor BLOCKED before processing further traversal. Missing path/prefix FAIL; a file used as ancestor FAIL. A directory with no fragment may resolve (including candidate root if reached by valid relative traversal); fragments on directories/non-Markdown files, or on image destinations, BLOCKED. No fragment means target inclusion only; no requirement to infer README landing pages. Exact decoded fragment compared to supported target anchor set, case-sensitive. Missing anchor FAIL only when target heading inventory is complete; otherwise BLOCKED. Locally present but absent from snapshot never counts as present.

### Headings and anchor allocation

Support top-level ATX headings with 0–3 leading spaces, 1–6 `#` followed by space/tab or end of line, optional closing run of `#` preceded by whitespace and followed only by whitespace. Strip opening and closing markers and surrounding ASCII space/tab. Heading text may contain ordinary Unicode text, escaped punctuation, the simple paired emphasis and inline code above, or supported inline links/images whose label plain text is used (image alt text); no nesting of formatting inside formatting. Unescaped unmatched formatting delimiters that could change anchor text, HTML/entity syntax, malformed inline links, and unsupported heading contexts BLOCKED for anchor inventory. Intraword underscores remain literal; unescaped asterisks used as ordinary punctuation that cannot be distinguished from formatting are conservatively unsupported. Empty heading text or empty resulting slug BLOCKED. All heading lines in a file contribute to collision allocation even if no link currently references them. An uncertain heading inventory cannot establish any fragment PASS for that file, and is itself a BLOCKED scan finding. Plain prose Unicode is supported; no claim of complete renderer equivalence.

Slug algorithm: use Python Unicode `str.lower()` on visible heading text (not casefold; no NFC/NFKC normalization). Keep Unicode general categories L*, M*, N* plus ASCII `-` and `_`. Convert each ASCII space to one hyphen; map tab to one space first; remove Unicode punctuation/symbols (except the two retained ASCII characters). Other Unicode whitespace/control/format/separator characters are unsupported in heading text, not silently dropped. Do not collapse consecutive hyphens, trim generated hyphens or discard leading digits. Allocate in document order with a set of already allocated anchors: try base slug, then base + `-1`, `-2`, ... choosing first unused. This includes collisions with literal numbered headings. E.g. `Foo`, `Foo-1`, `Foo` → `foo`, `foo-1`, `foo-2`; `Foo`, `Foo`, `Foo-1` → `foo`, `foo-1`, `foo-1-1`. Report actual allocated values, record Python version via I1 verifier identity; Unicode database version in documentation evidence. This deterministic subset is the ratified repository contract, not universal GitHub slug compatibility. Unsupported constructs and material mismatches with repository expectations require return to design rather than being silently reclassified as supported.

## I2.6 Bounded literal recognition and protocol payloads

### Literal recognition precedence

Apply the I2.5 escape, code-context and Markdown-context rules before literal-bracket recognition.

Within nonexcluded content:

1. Recognize supported inline links, images and other I2.5 constructs. Their normal validation remains mandatory regardless of whether their labels resemble a literal form.

2. Unsupported reference syntax takes precedence over literal recognition. Reference definitions, full references, collapsed references, shortcut references with definitions, and malformed or unsupported link/reference-shaped constructs must not become literals merely because their contents match the exceptions below.

3. Only after these checks may the bounded literal forms below be consumed as plain text.

4. All remaining constructs retain their I2.5 classification, including BLOCKED for unrecognized bracket openers.

A failed parse of an apparent link, image or reference must never fall back to literal recognition.

### Reference protection

Before concluding that bracket-shaped text is literal, establish that the document contains no unsupported reference definitions in nonexcluded content.

Reference-definition candidates must be recognized before literal exemptions, including definitions appearing after their uses, with supported indentation or continuation forms. Unsupported or ambiguous definition-like contexts remain BLOCKED under I2.5.

This is a document-level fail-closed rule: an unsupported definition prevents a successful document verification regardless of whether its corresponding use can be resolved.

No reference-resolution implementation, label-normalization engine or general Markdown parser is introduced by these literal rules.

An apparent reference/image opener or a closing bracket followed by link/reference continuation syntax must not qualify for a literal exception. Inspect adjacent syntax across physical line boundaries within the applicable Markdown context. An unsupported continuation remains BLOCKED rather than being treated as separate literal text.

Do not join unrelated paragraphs or consume content across blank lines.

### Literal numeric subscript

Permit an unescaped bracket pair as literal text when:

- Its opening bracket immediately follows an ASCII identifier matching `[A-Za-z_][A-Za-z0-9_]*`.
- Its contents consist exclusively of one or more ASCII decimal digits.
- The bracket pair is complete on the same physical line.
- No image, link, reference, definition or unsupported continuation takes precedence under the recognition precedence or reference protection rules.

Examples: `data[0]`, `data[1]`.

Consume only the recognized bracket pair. Continue scanning surrounding content normally.

Whitespace-separated, nested, escaped, negative, symbolic or otherwise unmatched subscripts receive no new exemption.

### Literal protocol array

Permit a standalone bracket-delimited array of at least two comma-separated ASCII identifiers.

Identifier grammar: `[A-Za-z_][A-Za-z0-9_]*`.

Array grammar:

```text
    "[" WS IDENT (WS "," WS IDENT)+ WS "]"
```

WS comprises zero or more ASCII spaces, tabs or normalized physical line breaks.

Additional restrictions:

- Only horizontal whitespace may precede the opening bracket on its first physical line or follow the closing bracket on its final physical line.
- The complete array occupies one physical line or contiguous nonblank physical lines.
- All intervening text must conform exactly to the array grammar.
- The I2.5 context restrictions still apply.
- No nesting, quoting, escaping, trailing commas, destinations, markup or arbitrary expressions are permitted.
- The recognition precedence and reference protection rules take precedence.

Consume only the complete recognized literal array. Resume normal scanning immediately afterward.

Do not treat arbitrary balanced brackets as literal prose. Do not exempt paths or whole documents.

### Literal half-open time interval

After applying existing context, escape, link/image recognition and unsupported-reference precedence rules, permit an unescaped opening bracket to begin a literal half-open interval matching:

```text
    INTERVAL = "[" DIGITS HWS "s" HWS "," HWS DIGITS HWS "s" HWS ")"
    DIGITS   = [0-9]+
    HWS      = [ \t]*
```

The complete interval must occur on one physical line in nonexcluded prose.

This grammar permits only unsigned ASCII decimal integers with the literal lowercase seconds unit. It does not support other units, decimal fractions, signs, arbitrary expressions, nested constructs or multiline intervals.

No numerical ordering or mathematical validation is required.

Existing formatting may surround the interval. Formatting inside the interval is not introduced by this exception.

Recognize and consume only the exact interval span. Resume normal scanning immediately after its closing parenthesis.

### Interval recognition and failure precedence

Retain the link/reference protections above, including document-level unsupported-reference-definition detection.

A supported inline link or image beginning at the same opener retains precedence over interval recognition, even when the label begins with an interval-shaped substring.

An apparent but malformed or unsupported link, image or reference must not be reclassified as a literal interval after a failed parse.

Do not allow the exception to consume an image opener, a nested bracket opener or an unmatched surrounding construct.

An interval immediately followed by an unescaped closing square bracket, opening square bracket or opening parenthesis receives no automatic literal exemption. Apply the existing construct/unsupported-syntax rules.

A subsequent independent link must remain visible to normal scanning. Do not suppress it or greedily associate unrelated prose with the interval.

No changes to link destinations, reference handling, anchor calculation, Markdown contexts or other literal grammars are authorized.

### Protocol lexical primitives

```text
    IDENT = [A-Za-z_][A-Za-z0-9_]*
    UINT  = [0-9]+
    HWS   = [ \t]*
```

Define a protocol word as exactly one of:

```text
    IDENT
    UINT
    IDENT HWS "(" HWS UINT HWS ")"
    "(" HWS IDENT HWS "<<" HWS UINT HWS ")" HWS "|" HWS IDENT
```

These are lexical forms, not executable expressions. No evaluation, numerical range validation or protocol semantics are introduced.

### Single-line payload layout

Recognize a physical line consisting of:

```text
    INDENT "data" HWS "=" HWS "[" HWS WORD
           (HWS "," HWS WORD)+ HWS "]" SUFFIX HWS
```

INDENT consists of at least four ASCII spaces.

WORD is one of the forms defined under Protocol lexical primitives.

SUFFIX consists of zero, one or two closing parentheses.

The complete line must match. The displayed grammar line break does not represent a physical line break.

No comments, trailing commas, arbitrary expressions, nested arrays, string literals, escaping or additional trailing content are permitted.

### Multiline payload layout

Recognize a contiguous sequence of physical lines with the following exact structure:

1. Opening line: INDENT, literal `data`, optional horizontal whitespace, `=`, optional horizontal whitespace, `[`, optional trailing horizontal whitespace, then end of line.
2. At least two word lines, each containing exactly one WORD and optional horizontal whitespace. Every nonfinal word line ends with a comma; the final word line has no comma.
3. Closing line: exactly the opening line's indentation, `]`, zero to two closing parentheses, optional trailing horizontal whitespace, then end of line.

The opening indentation consists of at least four ASCII spaces.

Every word line begins with a common indentation consisting exclusively of ASCII spaces and strictly greater than the opening indentation.

No intervening blank lines or unrelated content are permitted.

Do not accept incomplete payloads or consume content while searching indefinitely for a closing delimiter.

### Payload context and precedence

Preserve the escape, excluded-code, inline-link/image and unsupported-reference rules in I2.5 and above.

For nonexcluded content, the protocol-payload exception may override the I2.5 indentation restriction only for bracket spans belonging to complete payload layouts defined under Single-line payload layout or Multiline payload layout.

Do not classify the surrounding lines or pseudocode block as excluded code.

The indentation exception does not override other unsupported-context restrictions. In particular, ambiguous list/container contexts remain subject to the effective prior grammar.

Complete recognition must precede literal consumption. A failed recognition attempt grants no partial exemption.

Supported links and images retain their normal validation requirements. Unsupported references, reference definitions and malformed constructs retain their existing fail-closed treatment. These rules take precedence over the protocol-payload exception.

Consume only the recognized bracket-delimited payload as literal prose. The `data =` prefix, surrounding pseudocode and closing-parenthesis suffix are not excluded from ordinary verification.

No unrelated bracket construct, link, reference, line or document may become exempt because a nearby payload matches.

## I2.7 Whitespace and compatibility requirements

The real STATUS link to `plans/DR-W01-SPECIFICATION.md#12-final-acceptance-and-dr-w01-f-closeout--2026-11-26` resolves to the heading `12. Final acceptance and DR-W01-F closeout — 2026-11-26`: remove period and em dash but retain both adjacent spaces. The slug is exactly `12-final-acceptance-and-dr-w01-f-closeout--2026-11-26`; verify collision context. Additional required examples: `Résumé — Étape 2` → `résumé--étape-2`; formatted heading text consisting of bold `Result` followed by code `x_y` → `result-x_y`; `[**report**](report.md#result-x_y)` resolves normally; `[a](a%20b.md)` resolves to `a b.md`; `[a](a%2Fb.md)` and `[a](a%2520b.md)` are BLOCKED. Link-like text inside a matched code span or fenced block is excluded; an unclosed fence is BLOCKED. These are grammar expectations, not executed parser results.

The complete effective grammar must support the historical numeric subscripts and single/multiline protocol arrays at `docs/DesktopRoomie-A00-M03.3-staged-implementation-roadmap.md:169–170` and `docs/DesktopRoomie-A00-M03.2-approved-implementation-plan.md:206, 212–213`; the exact formatted seconds intervals at `docs/A01-C1-C-B2-D2-C-ACCEPTANCE.md:117` and `experiments/gpu-worker/acceptance/README.md:253`; and the protocol request, response and ICCCM payloads at `docs/DesktopRoomie-A00-M03.2-approved-implementation-plan.md:226–232, 243–249, 402`, retaining surrounding context. These are source locations, not path exclusions.

No historical documentation rewrite, path exclusion, broad literal exemption, general indented-code/arbitrary pseudocode parser, protocol implementation change or silent grammar expansion is authorized. Any additional material incompatibility or required grammar expansion must return as a concrete finding to the architect for independent review and owner ratification. The bounded rules add no expression evaluation, numerical range validation or protocol semantics.

### Added-line whitespace

Compare regular Markdown blob content against the same path at baseline; new or previously nonregular paths use empty baseline. Deleted paths have no candidate-line whitespace check. Unchanged blob paths are skipped for whitespace, not for link scan. Use deterministic `difflib.SequenceMatcher(None, old_lines, new_lines, autojunk=False)` over raw physical lines (line endings retained); inspect candidate lines in insert/replace opcodes, not equal or delete. Check trailing ASCII space/tab before line ending or EOF and ASCII space immediately before tab anywhere in leading indentation; LF and CRLF accepted, no Markdown-hard-break exemption. New files cover every line. Report added blank lines at EOF (line payload empty or only spaces/tabs), not the normal single final line terminator. This is a specified added-line check, not a claim of identical Git diff alignment; mandatory separate `git diff --check` obligations remain unchanged. Unsupported encodings/line endings BLOCKED, no auto repair.

## I2.8 Test inventory inputs and comparison

### Identity model

A test identity is an exact case-sensitive tuple `(configuration, target, test name)`. Do not normalize, shorten or infer names. Compare multisets, not sets: duplicate occurrences retain multiplicity. Identical names in different binaries/packages/configurations cannot compensate for each other. Equal counts can conceal lost identities.

### Independent expectation matrix

The matrix is a recording expectation, never an executable instruction. Do not execute argv. Strict schema v1:

```json
{
  "schema_version": 1,
  "configurations": [
    {
      "id": "verification-default",
      "list_argv": ["example-list-command"],
      "run_argv": ["example-test-command"],
      "listing_only_reason": null,
      "baseline_targets": [{"id": "verification-suite", "empty_reason": null}],
      "candidate_targets": [{"id": "verification-suite", "empty_reason": null}]
    }
  ]
}
```

Identifiers are opaque; targets must distinguish packages/binaries/harnesses where necessary. Both endpoints use the same configuration definitions. Additional candidate targets may be explicitly declared; removing a baseline target cannot produce preservation PASS. Example commands are illustrative recording values, not claims about a CLI or execution authority.

### Recorded inventories

Baseline and candidate use the same strict JSON schema. Example is schematic (real tree and argv must match verified endpoint and matrix):

```json
{
  "schema_version": 1,
  "tree": "FULL_TREE_ID",
  "configurations": [
    {
      "id": "verification-default",
      "listing": {"argv": ["example-list-command"], "state": "completed", "exit_code": 0},
      "execution": {"argv": ["example-test-command"], "state": "completed", "exit_code": 0},
      "targets": [
        {
          "id": "verification-suite",
          "complete": true,
          "count": 3,
          "tests": ["test_alpha", "test_beta", "test_gamma"]
        }
      ]
    }
  ]
}
```

- `tree`: full SHA-1 matching appropriate verified endpoint.
- `configurations`: exactly expected configurations.
- `listing`, `execution`: recorded invocation and outcome; exact argv match to matrix.
- `targets`: exactly expected targets for that endpoint.
- `complete`: explicit completeness declaration.
- `count`: nonnegative integer matching number of entries.
- `tests`: complete ordered recording of exact names, compared as a multiset.

Command states: `completed`, `not_run`, `unavailable`. Completed requires recorded exit code; others require null exit code. Matrix may use `run_argv: null` for explicitly listing-only verification; execution must be null, classified NOT APPLICABLE. This cannot satisfy a separate mission's test execution requirement. Reuse strict keys, duplicate JSON-key rejection and type validation from I1.

Matrix target entries are exact objects `{ "id": string, "empty_reason": string|null }`. Each configuration requires `listing_only_reason`, as shown above. Strict keys at every level, schema_version integer 1 (not bool), no duplicate JSON keys. IDs/test names exact Unicode strings, nonempty, not all whitespace, no leading/trailing whitespace or Unicode control characters (including NUL); no case or Unicode normalization. JSON strings containing lone surrogates BLOCKED. Argument arrays are nonempty lists of nonempty strings, not all whitespace, no NUL/control/lone surrogate; leading/trailing spaces within an argument retained, exact argv equality, never execute. Null run_argv requires nonempty human applicability reason in listing_only_reason; nonnull run_argv requires listing_only_reason null. Reasons are nonblank strings, no control/lone surrogate. Matrix origin/authority is externally established by assignment/owner; not proved by verifier.

Matrix configurations must be nonempty and unique; baseline and candidate target lists each nonempty and unique within configuration. Same configuration IDs required at both endpoints. A target present in baseline but removed in candidate is FAIL even if its baseline test count was zero; never silently permit removal by redefining matrix. Candidate additions allowed. Endpoint inventory exact configuration and target sets must match that endpoint's matrix, independent of comparison. Missing/extra/duplicate records BLOCKED. Each target has exact keys id, complete, count, tests; complete must be literal true, count integer >=0 not bool and equal to list length. A zero count is authorized only by a nonnull independently declared empty_reason for that endpoint/target (nonblank); nonempty target requires null empty_reason. Both baseline and candidate must each have at least one recorded test occurrence across their complete matrices; entirely zero endpoints BLOCKED as non-applicable to preservation, not a vacuous PASS. A legitimate empty target can coexist with nonempty targets. A mission with no applicable tests should not invoke this command as proof of preservation; record N/A externally with approved reason. No empty matrix escape hatch.

Listing required at both endpoints for every configuration. Required execution at both endpoints iff run_argv nonnull. Record object exactly `{argv,state,exit_code}` with state one of completed/not_run/unavailable; completed exit_code signed integer (not bool), zero PASS, nonzero FAIL; not_run/unavailable require null exit_code, individual outcome NOT RUN/BLOCKED respectively, and required aggregate category BLOCKED. No state/argv substitution. Listing nonzero yields FAIL for command outcome and BLOCKED for completeness of that endpoint/configuration; do not compare its names as authoritative. Required execution nonzero yields FAIL but does not invalidate independently complete successful listing. Listing-only execution must be literal null and command outcome NOT APPLICABLE with matrix reason. Wrong shape/state/argv or absent record BLOCKED, never inferred success. An inventory with invalid tree/shape, incomplete targets or invalid listing cannot establish global completeness. Compare only validated pairs; partial differences are labeled partial and cannot establish full preservation. Recorded names, counts, command states and reason declarations remain evidence assertions, not proof that commands executed or recording captured all names. No collector or removal suppression.

### Comparison

For each identity i with baseline multiplicity B(i) and candidate multiplicity C(i), lost = max(B(i) - C(i), 0), added = max(C(i) - B(i), 0). Standard-library `Counter` suffices. Produce sorted identity-level differences grouped by configuration and target and aggregate counts. Any lost identity is a mechanical preservation failure. Additions do not establish meaningful coverage. Intentional removals require a separate approved contract decision; no exception/suppression mechanism in I2.

### Evidence boundary

Verify internal consistency, completeness relative to independently established expectations and association with expected tree identities. The tool cannot independently establish that recorded commands ran, that collection captured every emitted test or that test bodies and semantics are preserved. These remain separate evidence and source-review obligations. Consume normalized recordings; retain raw listing/execution evidence locally. No framework-specific Cargo, Python or JS output adapters in I2. Automatic inventory collection is deferred.

## I2.9 Results, evidence schemas and outcome reduction

Preserve I1 common result schema: `schema_version`, `command`, `mission`, `derived`, `verifier`, `baseline`, `candidate_tree`, `checks`, `mechanical_outcome`, `evidence`, `limitations`. Existing check shape `{id, outcome, reason, evidence}`; baseline `{commit, tree}`; verifier `{version, schema_version, source_tree, source_paths, source_head, git, python}`. Actual schema is authoritative in I1.

Both new commands use the CLI in I2.3 and common I1 result envelope, strict I1 inputs, independent expected tree, safe fresh output path and scope validation. Before scanning, require identity, baseline, snapshot, assignment compatibility and authorized changed paths using actual I1 foundation; no live worktree content used as candidate. Retain I1's existing identity/exclusion/write behavior. Do not change six I1 commands, existing check IDs or first-error handling for them. New commands use a dedicated reducer. Required check IDs for new commands, exactly once each in listed order in common `checks` (same I1 check shape):

| ID | Applicability / proof |
| --- | --- |
| I2-IDENTITY | All shared identity/assignment/snapshot/verifier and scope preconditions; PASS only on successful validation |
| I2-DOC-SCAN | Complete candidate Markdown path coverage, supported grammar/encoding; BLOCKED on incomplete/unsupported scan |
| I2-DOC-WHITESPACE | All applicable added Markdown lines; FAIL on violations |
| I2-DOC-TARGETS | All supported local link/image target inclusion checks; FAIL on missing target |
| I2-DOC-ANCHORS | Complete referenced fragment checks; FAIL on definitive missing anchor |
| I2-DOC-EXTERNAL | Always NOT RUN (external availability disabled); record discovered external links |
| I2-TEST-MATRIX | Valid non-vacuous independently supplied matrix; BLOCKED on invalid shape/cardinality, FAIL on removal of baseline target |
| I2-TEST-BASELINE | Baseline inventory tree, structure, expected target/configuration coverage and empty/count policy |
| I2-TEST-CANDIDATE | Candidate equivalent |
| I2-TEST-LISTING | Both endpoint listing outcomes for all configs |
| I2-TEST-EXECUTION | Both endpoint execution outcomes for all configs; N/A only when all are explicitly listing-only |
| I2-TEST-PRESERVATION | Target-qualified identity multiset comparison, including removed zero-test targets |

The docs command has six required IDs total (I2-IDENTITY plus five DOC IDs); test-inventory has seven (I2-IDENTITY plus six TEST IDs). Do not emit checks for other command. If an I1 envelope requires additional universal metadata/checks, preserve that contract; do not use generic I1-OPERATION PASS to substitute a required I2 check. Reason field nonempty for every check; evidence uses existing I1 shape, references corresponding command-specific evidence file. A check with no applicable items (e.g. no changed Markdown, no local links, no fragment links) is N/A only after complete relevant scan establishes zero items; evidence includes zero counts and reason. Scan with zero Markdown files is N/A only after validated tree enumeration proves absence. No N/A based on missing inputs. If no applicable Markdown checks, result can PASS with explicit N/A coverage since absence is mechanically established; it does not assert checked links exist. For inventory all-empty configurations are never N/A PASS. Required checks not attempted because preconditions fail become BLOCKED with dependency reason (not N/A).

### Evidence schema (v1)

Use strict JSON objects with exactly the named fields, UTF-8 I1 jsonbytes and exclusive writes. Arrays use deterministic ordering (paths/IDs/names by Unicode code-point lexical order, source locations then kind/destination, endpoints baseline then candidate, configurations/targets sorted, check order above). Counters nonnegative integers, no bool. Outcomes use existing five exact spellings `PASS`, `FAIL`, `BLOCKED`, `NOT RUN`, `NOT APPLICABLE`. Every reason is nonempty. Evidence is derived, not acceptance. Both evidence files have shared keys:

- `schema_version: 1`, `command: "docs"|"test-inventory"`, `mission: string|null`, `baseline: {commit,tree}|null`, `candidate_tree: full SHA-1|null`, `expected_tree: full SHA-1|null`, `complete: boolean`, `issues: array`.
- Identity fields represent verified values only (except expected_tree, which is syntactically valid supplied identity); null where unavailable. Baseline object only when both identities verified. `complete` means all required categories have been determined (can include definitive FAIL); false for unresolved required BLOCKED/NOT RUN or incomplete scan/comparison. Deliberate external NOT RUN and authorized N/A do not make evidence incomplete.
- Each `issues` element exactly `{check_id, outcome, reason, path, line, column, configuration, target, endpoint}`. Nullable context fields when inapplicable; endpoint baseline/candidate/null; path candidate-relative or null; no local absolute/private paths. Record all non-PASS item issues incl N/A/NOT RUN where meaningful; category zero-applicability reason also in common checks. No synthetic success from empty array. Any required category with BLOCKED and FAIL items retains both issues. Precondition errors can have null context; do not expose private file contents.

`documentation.json` additional keys:

- `unicode_version: string` (unicodedata.unidata_version).
- `paths: [{path, mode, blob, scan_outcome, reason, heading_complete, whitespace_applicable, added_lines_checked}]` for every candidate Markdown entry (incl symlink with BLOCKED, false heading_complete, zero checked). `mode`, `blob` validated I1 values; `heading_complete`, `whitespace_applicable` booleans; added_lines_checked counts actual inspected candidate lines. Scan PASS means supported grammar scan, not successful target resolution.
- `anchors: [{path,line,slug}]` for recognized allocated anchors; incomplete heading inventories may contain partial anchors but cannot establish fragment PASS.
- `links: [{path,line,column,kind,destination,target,fragment,target_outcome,anchor_outcome,reason}]` for each recognized link/image/autolink, `kind` one of link/image/autolink, destination exact token contents (without angle delimiters), target normalized candidate path or null (root represented by empty string), fragment decoded string or null; outcomes target/anchor separately, external target NOT RUN and anchor N/A; no fragment anchor N/A; resolution uncertainty BLOCKED. Missing target FAIL and dependent anchor BLOCKED if fragment required. Unsupported constructs recorded in issues, not invented links.
- `whitespace: [{path,line,column,rule}]` for each actual violation, rule `trailing-whitespace`, `space-before-tab`, `blank-at-eof`.
- `counts: {markdown_paths,scanned_paths,added_lines_checked,local_links,external_links,fragment_links,anchors,whitespace_violations}`. Counts equal actual recorded items; scanned_paths counts PASS grammar scans; local_links counts recognized nonexternal destinations (including blocked relative/scheme ambiguity); fragment_links counts local links with nonnull decoded fragment; other counts correspond to respective arrays/sums. Malformed fragments recorded as issues, not treated as verified absent. Counts describe partial coverage if complete=false. Empty arrays plus validated coverage establish zero items, not omitted work.

`test-inventory.json` additional keys:

- `inputs: {matrix,baseline_inventory,candidate_inventory}` each SHA-256 lowercase hex of actual safely read raw input bytes, null if unreadable/unavailable. Do not execute any recorded argv. Raw inputs retained by caller; hashes bind evidence to exact inputs, not truth of recording.
- `configurations: [{id,baseline_targets,candidate_targets,listing_only_reason}]` for validated matrix configurations; target lists are the exact validated `{id,empty_reason}` objects. Empty array only if matrix not validated, with BLOCKED issue; matrix removal FAIL does not prevent recording valid shape.
- `commands: [{endpoint,configuration,kind,argv,state,exit_code,outcome,reason}]` for each expected endpoint/configuration listing/execution; kind listing/execution; argv/state/exit_code null when unavailable or N/A (validated record otherwise); malformed values not copied as verified; outcome BLOCKED with issue. Listing-only null values N/A. If matrix invalid no expected rows can be enumerated; issue records why.
- `targets: [{endpoint,configuration,target,complete,count,outcome,reason}]` for each expected target; complete true only when record valid, successful listing and empty policy established; count valid recorded count or null; no invented counts. Invalid/absent target BLOCKED. Removed baseline targets represented in matrix and baseline target rows; no fictitious candidate record.
- `comparisons: [{configuration,target,baseline_count,candidate_count,lost_count,added_count,outcome,reason}]` for each union target, nullable counts if unknown. Candidate-only target compares to baseline zero when independently absent from baseline matrix and candidate validated; removed baseline target compares to zero only when absence is explicitly matrix-declared and baseline validated, outcome FAIL even if count zero. Otherwise both endpoints need valid complete records to compare; BLOCKED if not. No inferred zero for missing expected record.
- `differences: [{configuration,target,name,lost,added}]` for nonzero differences of validated comparisons, exact multiplicities. `counts: {baseline_tests,candidate_tests,lost,added,compared_targets,expected_targets}`; baseline/candidate sums over validated targets, lost/added over validated comparisons, compared_targets counts rows with definitive counts/outcome PASS or FAIL, expected_targets counts union pairs. Partial aggregates are explicitly partial through complete=false; no global PASS from them. Matrix validation failure may leave zero counts/empty arrays but mandatory BLOCKED issue.

Input-validation failures and partial execution: when output path is safe and I1 envelope can honestly be created, emit common result and command evidence with known fields, nulls/empty arrays plus reasons for unperformed categories. Never fabricate identity or write into unsafe directory. If output cannot safely be created, preserve I1 refusal behavior (exit 2 and diagnostic, no output promise). If a later exclusive write fails, exit 2; partial files are not a complete result. No overwrite or cleanup of pre-existing evidence. Missing/invalid required evidence or check IDs prevents PASS. Generate evidence/checks consistently from actual recorded items; required IDs invariant validated before final result write.

### Reduction

Within each required category, retain item outcomes and reasons; BLOCKED (including a required NOT RUN item) takes precedence over FAIL, FAIL over PASS, N/A only if all items proven inapplicable. Retain FAIL items alongside BLOCKED in evidence; if one category has both, reason explicitly mentions both and counts. Overall exit 2 / mechanical_outcome BLOCKED if any required category BLOCKED, missing, invalid, incomplete or required NOT RUN. Otherwise exit 1 / FAIL if any required category FAIL. Otherwise exit 0 / PASS only when exact required check inventory present and all applicable required checks PASS, with authorized N/A and external NOT RUN permitted. Required IDs with invalid/missing evidence are BLOCKED. External NOT RUN never masks failure. Example: definitive missing link plus unsupported syntax elsewhere → both evidence findings, BLOCKED exit 2. Failed required test execution plus unavailable other endpoint → both findings, BLOCKED exit 2. A nonzero listing itself is FAIL and dependent incompleteness BLOCKED, aggregate exit 2. This follows binding I1.6 mixed precedence; no retrofit of I1's six operations. No semantic acceptance.

## I2.10 Required verification and acceptance boundaries

Preserve all 32 existing I1 test identities and bodies. New coverage driven by requirements, not an arbitrary test count.

| Group | Required coverage |
| --- | --- |
| Documentation positives | Relative links, images, fragments, duplicate anchors, new files |
| Documentation negatives | Broken links, deleted targets, removed anchors, whitespace |
| Candidate isolation | Locally existing but excluded files, symlinks, root escapes |
| Parser limitations | Unsupported syntax, malformed destinations, code spans and fences |
| Inventory positives | Exact preservation, additions, reordered recordings |
| Inventory negatives | Lost identities, equal-count substitution, lost multiplicities |
| Configuration isolation | Identical names across targets/configurations |
| Completeness | Missing configurations/targets, truncated recordings, inconsistent counts |
| Command evidence | Failed, unavailable, unexecuted commands |
| Safety | Invalid identities, duplicate keys, output collisions, no input mutation |
| I1 regressions | All six CLI contracts and all 32 original tests |

Independent implementation review must additionally use synthetic fixtures not supplied solely by implementation author. Preserve the separate portability gate. Cargo/native checks are inapplicable to the tooling-only checkpoint.

### Grammar, inventory and evidence fixtures

In addition to the coverage above, require fixtures for exact real em-dash anchor, Unicode text and punctuation, duplicate collisions in both orders, formatted labels/headings, inline code with differing run lengths, fence length/marker and unclosed/nested context, unsupported references/HTML/Setext, percent decode once and escapes, directory and symlink traversal, added-only whitespace and untouched historical lines. Confirm parser on representative repository Markdown and run a full candidate-wide scan in later implementation verification; disclose supported failures and BLOCKED syntax, do not edit historic docs or silently relax grammar to obtain PASS. If the ratified subset is practically unsuitable, return to design rather than implement additional syntax without approval.

Inventory fixtures: empty matrix, empty endpoint target list, valid zero-test target with independently declared reason and nonzero other target, unauthorized empty target, all-zero endpoint, removed zero-test target, wrong/null/empty argv, required not_run, listing failure with incomplete comparison, listing-only reason, equal-count loss, target/configuration separation, multiplicity, missing/duplicate/extra records, malformed count/type/surrogate and mismatched tree. Evidence fixtures: successful zero applicable docs checks, exact ID inventory, missing required check/evidence fails closed, valid evidence with empty arrays, mixed FAIL/BLOCKED (same and different categories), per-endpoint recording results, partial output with input errors, no output on unsafe destination, identity mismatch, output collision/no mutation. Independent reviewer uses own synthetic cases at source review; I1 32 tests and six operations preserved. Exact counts not preordained. Cargo/native inapplicable, separate portability remains pending.

### Literal numeric-subscript and array fixtures

Retain all preceding fixture requirements and expectations, including the real STATUS anchor regression.

Add separate fixtures covering:

- The actual `data[0]` and `data[1]` historical prose.
- The actual single-line protocol array.
- The actual multiline protocol array.
- A valid local inline link.
- An inline link with a numeric or array-shaped label.
- An array-shaped label linked to a nonexistent target.
- A valid and a broken inline link on a line containing a numeric subscript.
- An image with a numeric or array-shaped label, following existing image rules.
- Full and collapsed references, including numeric or array-shaped labels.
- Unsupported reference definitions before and after their uses.
- Defined shortcut references with numeric and array-shaped labels.
- Reference continuations spanning physical lines.
- Malformed link/image/reference continuations that must not fall back to literal recognition.
- Ordinary unknown bracketed prose, malformed arrays, nested arrays and symbolic subscripts, retaining BLOCKED where not otherwise supported by I2.5.
- Existing escaped and code-context behavior.

Literal fixtures must establish that the relevant bracket construct is accepted as prose, not that unrelated document checks are suppressed.

Genuine supported links must reach normal destination validation. Unsupported reference fixtures must prevent PASS.

### Interval fixtures

Preserve all existing fixtures and expectations.

Add positive fixtures covering:

- The exact formatted occurrence of `[2 s, 12 s)` from docs/A01-C1-C-B2-D2-C-ACCEPTANCE.md:117.
- The exact formatted occurrence of `[2s,12s)` from experiments/gpu-worker/acceptance/README.md:253.
- An interval followed by ordinary prose.
- An interval followed by an independent valid local link.
- An interval followed by an independent broken local link.
- A valid supported inline link whose label begins with an interval-shaped substring.
- The corresponding link with a missing destination.

Add negative or precedence fixtures covering:

- `[2s,12s]` without another supported construct.
- `[a,b)`.
- `[-2s,12s)`.
- `[2.5s,12s)`.
- `[2ms,12ms)`.
- An otherwise matching interval split across physical lines.
- `![2s,12s)`.
- `[[2s,12s)`.
- Interval-like labels used in full/collapsed references and reference definitions.
- An interval-like substring within a malformed link or image.
- Immediate bracket/parenthesis continuations.
- Existing escape and code-context behavior.

Negative fixtures must retain BLOCKED where no other existing grammar rule supports the construct. Supported genuine links must reach normal destination validation, including detection of missing destinations.

### Protocol-payload fixtures

All preceding fixture requirements and expectations remain mandatory.

Add fixtures for:

- Each of the three actual historical examples, retaining surrounding context.
- Both permitted layouts.
- Missing closing bracket and incomplete payload.
- Inconsistent or insufficient indentation.
- Intervening blank lines.
- Missing separators and trailing commas.
- Unsupported expressions, nested arrays and quoted words.
- Additional nonpermitted suffix content.
- An indented valid or broken inline link outside a payload.
- Link/image/reference-shaped syntax inside or appended to a purported payload.
- A reference definition before or after a permitted payload.
- A genuine valid or broken link immediately before or after a permitted multiline payload.
- Ambiguous container/list context.
- Existing escaped and excluded-code behavior.

Cases outside the protocol-payload exception retain their classifications under the other rules above. Genuine links must be validated wherever supported by the effective grammar; unsupported link/reference contexts must not silently PASS.

### Exclusions and gates

No external link fetching, automatic fixes, arbitrary test command execution, framework-specific output adapters, general Markdown rendering, CI integration, Git publication automation or D3-C-I2 continuation. Python standard library and Git only. Reuse the I1 foundation and executable source identity. Automatic inventory collection remains deferred. The verifier cannot establish recording truth, completeness of captured emitted names, preservation of test bodies/semantics, semantic adequacy or exact GitHub renderer equivalence.

New coverage is requirement-driven; no arbitrary new test count. Independent implementation/source review must use its own synthetic cases, preserve I1 regression coverage and actually exercise these positive/negative obligations. Run representative and full candidate-wide Markdown verification in the authorized implementation checkpoint, report actual FAIL/BLOCKED outcomes and return material incompatibilities to design. These requirements do not grant authority to change historical documents or relax the grammar. Preserve separate source review, meaningful technical verification, owner-native obligations when applicable, exact pushed-SHA/matching CI obligations when publication is separately authorized, and the final independent portability/cold-start gate in Part A. Mechanical PASS is limited to named inputs and operations; it does not grant semantic review PASS, technical acceptance, finding dismissal or mission advancement.

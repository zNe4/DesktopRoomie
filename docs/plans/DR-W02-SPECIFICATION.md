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

The owner ratified the complete original DR-W02-I2 interface on **2026-11-27**, following independent design review **PASS** in `DR-W02-I2-P-R4-INDEPENDENT-REVIEW.md`, and explicitly ratified R5 on **2026-11-28** following independent design review **PASS, no new findings** in `DR-W02-I2-P-R5-INDEPENDENT-REVIEW.md`. The explicit DR-W02-I2-P-R5-C assignment authorizes this documentation-only consolidation. This Part C is the effective R1–R5 interface: a fresh implementation agent needs this canonical specification and applicable repository policies, not private historical proposals to reconstruct its normative requirements.

R1 superseded conflicting or deferred original Part B §§4–7 details. R2 replaced only R1's universal bracket-opener restriction with two bounded literal forms and recognition/reference protections. R3 added only the bounded half-open seconds interval. R4 added only the bounded protocol-payload indentation exception. R5 adds only bounded leading flat metadata, exact inline `<br>`, multiline inline code in established top-level ordinary paragraphs, certified single top-level ordered-item continuation fences, and frozen non-Markdown text line fragments, together with their evidence interpretations and fixtures. All unaffected requirements are preserved. No new literal/reference/protocol grammar, general Markdown/YAML/HTML engine or dependency is introduced.

### Ratification and independent design-review provenance

- Original R4 amendment: `DR-W02-I2-P-R4.md`, SHA-256 `3e1cae579e3e7e814139f915418d66b4c67cdeb6c0c8e0a2558c921a2313508f`; independent review SHA-256 `9d9d14b20baa7de373e9daa19f7fd91d60559057219bdc3e9914f0a8d0f52eda`. I2-P-F01, I2-P-F02 and I2-P-F03 remain CLOSED at design level.
- Exact ratified R5 amendment: `DR-W02-I2-P-R5.md`, SHA-256 `ba311cdf21cd14680a2b68ef7ee5621b6b6229d90e52914c101f3aa8c8eb72bc`.
- R5 independent review: `DR-W02-I2-P-R5-INDEPENDENT-REVIEW.md`, SHA-256 `c350fdb9d8f1468a92dc0e36ec47d5c5121be4b7922e0d8f2edb4f271bf64d55`; reviewer Codex, separate review session, **2026-11-28 — PASS, no new material design findings**. This is design review, not amended-parser execution or independent consolidation approval.
- The owner explicitly ratified that exact R5 on 2026-11-28 and authorized only canonical documentation consolidation in the R5-C assignment. This records that supplied authority; it does not independently recreate prior review or owner sessions. Private review artifacts remain retained outside the public repository; the effective rules are consolidated here.

### Current I2-A disposition

The owner approved I2-A technical acceptance on 2026-11-28. The
[I2-A acceptance closeout](#i2-a-acceptance-closeout) records the accepted
implementation, finding dispositions, evidence and remaining gates.

### Current I2-B disposition

The owner approved DR-W02-I2-B-R1 technical acceptance on 2026-11-28.
The [I2-B acceptance closeout](#i2-b-acceptance-closeout) records the accepted
implementation, the closed finding and the evidence for the decision.

### Findings, implementation and authorization boundaries

This historical record describes the R5 consolidation checkpoint before
implementation and acceptance.

**I2-A-F01 and I2-A-F02 remain independently CLOSED. I2-COMP-F01 remains OPEN.** R5 design approval does not close the compatibility finding. The preserved I2-A-R2 candidate is tree `3b8c263438efcca88708ec0e19d4937fd74b964c`, over `a01` HEAD `1505e267a96ec3221189ed5ca932ae36cab9507e`, HEAD tree `6eabade49d30ce09ca90ab23b82a78cc36810de1`; the published anchor is `84f29691fa2ceffa0c35c2b333c6d22421603d94`. The three existing verification-tool modifications are preserved candidate material. Compatibility implementation and actual complete candidate-wide verification remain pending; **I2-A technical acceptance is pending**. The pre-R5 R2 documentation verifier's limitations are not an amended implementation result.

Design PASS does not establish parser execution, exhaustive corpus/rendering compatibility, exact GitHub rendering equivalence, valid repository links/anchors or absence of implementation defects. This consolidation itself awaits independent consolidation review. It grants no executable implementation, I2-B/test-inventory implementation, I3 or D3-C-I2 continuation, staging, documentation commit, push, merge, branch change or publication authority. Every later implementation requires its own explicit pinned assignment, allowed paths, checks and stopping gate. Independent implementation/source review, independent synthetic fixtures, the separate portability/cold-start exercise and owner acceptance remain required. D3-C-I2 remains paused and technically unaccepted. Anticipated 76 supported scans/removal of thirty compatibility blockers are design objectives, not executed results or forced PASS criteria.

### Exact limited supersessions

R5 replaces only these conflicting prior Part C requirements; its detailed effective rules appear in the sections below. All other requirements, including the inherited I1 guarantees, remain binding.

| Prior requirement | Effective limited replacement |
| --- | --- |
| I2.4 referenced-Markdown-only anchor scope | Referenced Markdown heading anchors and supported non-Markdown text line fragments. |
| I2.5 nested/list fences unsupported | Only complete certified single ordered-item continuation fences gain support; all other unsupported containers remain unsupported. |
| I2.5 same-line-only code/apparent multiline spans BLOCKED | Only the established top-level ordinary-paragraph form gains multiline support; headings, labels, links and other contexts stay physical-line-only. |
| I2.5 rejection of other angle-tag-like constructs | Only exact `<br>` in established inline prose/table context gains support. |
| I2.5 indentation/nested-context/Setext restrictions | Only complete leading metadata and certified ordered fences receive their stated exclusions; no general indentation or heading exemption. |
| I2.5 initial thematic-break interpretation | Exact physical-line-1 `---` is reserved for metadata; malformed reserved envelopes BLOCK. The precise former positive expectation and retained displaced-thematic coverage are specified below. |
| I2.5 non-Markdown fragment prohibition and universal heading-set comparison | Use the bounded target dispatch/text-envelope/line grammar below; image/directory exclusions and Markdown anchor semantics remain. |
| I2.9 referenced-fragment applicability/reasons | Same IDs/order/schema/reducer; include supported source-line fragments and exact deterministic reasons. |
| I2.10 existing fixture expectations | Add all R5 fixtures; supersede only the explicitly named initial-thematic positive. Every F02 negative remains required. |

### Original R1–R4 consolidation baseline (historical)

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
| Anchors | Referenced Markdown heading anchors and supported non-Markdown text line fragments |
| Target inclusion | Exact candidate tree |
| External URL availability | NOT RUN |

Candidate-wide link checking detects invalidation of unchanged inbound links when targets or headings change or disappear. Avoid maintaining a reverse-link index.

## I2.5 Markdown language, resolution and anchors

The goal is a conservative, useful verifier for repository documentation, not full CommonMark/GFM rendering. A supported construct has the exact semantics below. The bounded literal and protocol-payload rules in I2.6 apply with their stated precedence. Unrecognized potentially meaningful link/anchor syntax is BLOCKED; it cannot silently vanish from verification. Ordinary prose outside link/heading/code contexts need not be rendered. Candidate-wide scan includes every regular `.md` or `.markdown` path (ASCII case-insensitive extension); a Markdown symlink is BLOCKED, not followed. Read raw candidate blobs, strict UTF-8, reject NUL and invalid encoding. LF and CRLF delimit lines, but bare CR is unsupported. Line positions are 1-based physical lines and 1-based Unicode code-point columns. Empty regular Markdown files are valid.

### Leading bounded flat metadata

#### Metadata grammar

Validate raw candidate Markdown bytes under I2.5 first. Let a physical-line payload exclude its LF or CRLF terminator, if present. Delimiters are payloads exactly `---`: three ASCII hyphens, no indentation or trailing whitespace. The opener must be the first physical line at byte zero, without a preceding BOM, blank line or other prefix. The closer is the first subsequent exact delimiter line; its final line terminator is optional.

Between opener and closer require one or more fields, each occupying exactly one complete physical line:

```text
FIELD = KEY ": " VALUE
KEY   = [A-Za-z_][A-Za-z0-9_-]*
VALUE = [A-Za-z0-9_][A-Za-z0-9 _.,;()/+_'-]*
```

These are ASCII classes; `": "` is one colon followed by exactly one ASCII space. VALUE's first character is not whitespace; its remaining alphabet includes ASCII space and the displayed punctuation, with hyphen literal. Keys are unique by exact case-sensitive spelling; no case/Unicode normalization. Field order is unrestricted. No blank lines, continuation lines, tabs, quoted values, nested/flow/block scalars, YAML directives, tags, anchors or aliases are recognized. No alternate `...` closer is recognized. This is a flat metadata subset, not YAML validation or value interpretation. **Explicit R5-A alphabet correction:** the actual description contains `project's`; the investigation's printed VALUE continuation alphabet omitted the literal apostrophe and therefore did not cover that actual value. R5 adds only that character to VALUE's continuation alphabet. An apostrophe cannot begin VALUE, does not delimit a quoted value, and has no escaping or quoting semantics. All other flat-field structure and exclusions are retained. This same-family correction was included in the independently reviewed and owner-ratified R5; no broader quoting semantics are introduced.

#### Metadata precedence and failure

An exact first-line delimiter reserves a metadata candidate before thematic-break, Setext, container, fence, inline or reference processing. Prove the complete grammar before exclusion. On success exclude only opener through closer from Markdown token/heading/reference interpretation, reset prior-paragraph/Setext state, then resume on the next original physical line. Original bytes and coordinates are unchanged; I2.7 whitespace still applies inside metadata.

If fields are unsupported/malformed, a key repeats, no field exists or no exact closer exists, emit I2-DOC-SCAN BLOCKED at the opener with an explanatory reason. The heading inventory is incomplete and the document remainder is uncertain; do not fall back to ordinary thematic-break parsing or skip a guessed envelope. Continue independent safe checks/files. A nonexact or displaced opener receives no metadata exemption and is handled under existing Part C; metadata-like unsupported syntax must not be silently skipped.

**Explicit behavior supersession:** a document consisting of initial `---`, or initial `---` followed by ordinary body content instead of valid flat metadata, could previously have a supported thematic break; it now BLOCKS. In `CompleteContainerCorrections.test_F02_R2_supported_neighboring_contexts_remain_supported`, the exact positive subcase `---\n  # Visible\n[ok](#visible)\n` must consequently have BLOCKED expectation under ratified R5. Preserve its coverage as the reservation regression; use a preceding blank line to retain the separate ordinary-thematic-break positive case. This supersedes that positive only, not any F02 negative or guarantee. No I1 test body/identity is superseded.

Corpus verification finds exactly one first-line exact delimiter among all 76 candidate Markdown paths: `.agents/skills/desktoproomie-verify/SKILL.md:1`, with valid unique fields on 2–3 and exact closer on 4. Thus this intentional reservation has no additional incompatible corpus instance at the pinned candidate.

### Contexts and tokenization

Process physical lines in order after the leading-metadata recognition above. Recognize top-level fenced code before inline parsing: opener has 0–3 spaces, at least three identical backticks or tildes; optional info string after the run (backtick opener info cannot contain a backtick). Closer has 0–3 spaces, same marker, run at least opener length, then only spaces/tabs. Everything between, including fence lines, is excluded from link/heading parsing. Unclosed fence BLOCKED, with opening location. Fence-looking lines in nested blockquotes/list contexts that cannot be established as this top-level grammar or the complete certified single ordered-item continuation-fence grammar below are unsupported. Do not mistake inline backtick runs for fences. Inline code spans begin/end with maximal backtick runs of equal length on the same physical line or within the established top-level ordinary-paragraph envelope specified below; different-length runs are literal inside. Unmatched runs or multiline spans outside that exact envelope are BLOCKED. The new envelope does not introduce multiline links, labels or headings. For link labels and headings, a code span contributes its content as text; replace internal whitespace runs by one ASCII space and strip one leading/trailing space when both are present and content is not all spaces. No links inside code spans. Tildes outside fences are not code delimiters.

Outside code, a backslash escapes exactly one ASCII punctuation character (ASCII 0x21–0x2F, 0x3A–0x40, 0x5B–0x60, 0x7B–0x7E); escaped characters are literal, not syntax. Other backslashes are literal prose, but unsupported in destinations. Backslash escapes do not continue a link onto another line. A trailing backslash is ordinary prose outside a link. Unescaped link-significant tokens are processed left-to-right, consuming complete recognized constructs; nested link/image constructs are unsupported. A potential link opener `[` or `![` outside code must be a complete supported inline construct, one of the bounded literal forms under I2.6, or BLOCKED; unconsumed `]` outside code also BLOCKED unless escaped. Task-list markers `[ ]`, `[x]`, `[X]` immediately after a list marker plus space are recognized as non-link syntax. Reference-style links/definitions (including shortcuts), multiline links, link-containing HTML, explicit HTML anchors, comments and raw HTML blocks are unsupported, not skipped. Recognize `<http://...>` / `<https://...>` as external autolinks only (no whitespace, angle brackets inside or newline); apart from the exact inline `<br>` rule below, other angle-tag-like constructs, including HTML comments/declarations, are BLOCKED. A bare HTTP(S) URL in prose is not an inline Markdown link under this contract; external fetching is never performed. Plain comparisons such as `a < b` are not HTML. Angle constructs starting with `<` immediately followed by ASCII letter, `/`, `!`, or `?`, or any URI/email-autolink-looking construct, must be recognized or BLOCKED. Unrecognized constructs that might alter interpretation of later lines (HTML blocks, nested/unclosed code contexts) make affected remainder uncertain and must mark affected checks BLOCKED, rather than invent definitive missing links/anchors. Continue independent safe checks/files. No interpreting link-like content in unsupported contexts as verified.

Allow ordinary paragraphs, table cells, list/blockquote prose with same-line links if context is unambiguous. Except for complete protocol-payload spans defined in I2.6 and complete certified ordered-fence code spans defined below, indented lines (4+ spaces or leading tab) or nested-container code/heading syntax that could alter link/anchor interpretation are BLOCKED when they contain link/anchor/code/HTML-significant tokens. Do not treat an indented code example as a verified link, or skip a potentially genuine nested link. Unsupported heading contexts (Setext underline immediately after nonblank prose, headings in blockquotes/lists, indented heading-like lines) mark that document's heading inventory uncertain. The conservative rules can block valid Markdown; report actual incompatibilities, not waive them. Blank lines and plain thematic breaks do not create anchors; an exact physical-line-1 `---` is instead the reserved metadata candidate above. Outside a successfully recognized metadata envelope, treat a Setext-looking line as unsupported when preceded by nonblank text not itself a recognized heading, fence or thematic break. No special table/list rendering is claimed.

### Exact inline HTML break

A break token is exactly the four ASCII characters `<br>`. It is eligible only in a physical line already established under I2.5 as unambiguous ordinary inline prose or table content, including otherwise-supported list/blockquote prose. The token must be outside code/metadata/fences, headings, link/image labels, destinations and reference syntax, and outside unsupported or uncertain contexts.

Precisely, at least one earlier non-whitespace inline content unit on that same physical line must already have been consumed in its ordinary prose/table region. Ordinary characters other than ASCII space/tab and table separator `|`, an escape, or a complete supported inline code/link/image unit can establish that content. Indentation, container markers and table separators alone cannot establish it. A token at the first inline-content position, including a standalone/tag-only line, does not qualify; generic HTML-block/angle restrictions apply. Eligibility does not certify a surrounding table/container that was otherwise unsupported.

At an eligible position recognize `<br>` before generic angle-tag rejection. Consume only its four original characters, then resume at the next physical column. Do not delete it from a concatenated input, join tokens across it, continue a link across a line or use it to rescue a failed construct. `[a]<br>(target)` remains an unsupported incomplete link; `[a](target)<br>[b](missing)` retains both link checks.

Escapes/code exclusion retain precedence; supported autolinks retain their existing semantics. Unsupported reference definitions/references remain BLOCKED irrespective of nearby breaks. `<BR>`, `<br/>`, `<br />`, attributes, closing tags, comments, entities and arbitrary HTML receive no new support. A literal HTML break in a heading or label remains BLOCKED. Destination parsing is unchanged: a `<br>`-shaped angle destination is an angle destination containing the path token `br`, not a break; forbidden angle content in bare destinations remains forbidden. Unsupported HTML keeps its existing uncertainty propagation.

### Multiline code in established top-level ordinary paragraphs

#### Deterministic lexical paragraph envelope

This envelope is only for the added multiline-code capability; it does not replace existing same-line parsing or add table/list rendering. A new envelope starts at a known top-level position: file start, after a recognized metadata/fenced block, heading/thematic break, or a blank separator followed by an ordinary top-level line. Inherited unsupported/ambiguous container state cannot establish such a start. When leaving list/quote prose after a blank, require an unindented ordinary line to establish top-level paragraph ownership for this addition.

A blank line has an empty payload or only ASCII spaces/tabs. A candidate ordinary line is nonblank, has zero to three initial ASCII spaces and no tab in that indentation, and is not any stopping boundary below. It may contain existing supported same-line inline constructs. An envelope consists of consecutive such lines, stopping before the first nonmember or EOF. No unrelated paragraphs are joined.

Stopping boundaries are determined from original physical line payloads before prospective multiline-code masking. They apply even if the line could contain a matching closer:

- A blank line; leading tab or four or more initial spaces.
- A top-level ATX-looking heading (one to six `#`, followed by ASCII space/tab or end), a Setext-looking line (only `=+` or `-+`, with permitted outer ASCII whitespace), or an existing thematic-break form.
- A fence opener under existing top-level grammar: marker run at least three; backtick info must contain no backtick. A same-line inline backtick run disqualified as a fence by that info rule retains existing inline behavior.
- A list/quote/container-looking start after up to three spaces: `>`, or a bullet/decimal-dot/decimal-right-parenthesis marker followed by horizontal whitespace or end, including marker-only, repeated/mixed and overlong decimal forms. Detection of unsupported containers has no newly introduced depth limit.
- Any raw ASCII pipe `|` anywhere on the line. This deliberately excludes potential table rows/separators from the new capability, including ambiguous pipe-containing ordinary text; it does not alter existing same-line table/code support.
- At the first nonindent position, an angle construct satisfying I2.5's HTML/URI/email-looking test, except an existing supported HTTP(S) autolink. Generic HTML/unsupported-context rules still apply.
- Any pre-existing unsupported/uncertain block/context boundary.

An apparent reference definition such as `[id]: destination` is **not by itself a stopping boundary**. If encountered within a prospective span on an otherwise member line, it can become excluded code only when a valid closer is proved within this same envelope. Outside a proven code span it remains subject to the document-wide unsupported-reference protection. Thus a definition-looking line does not prematurely end code, and a failed code attempt cannot hide a definition or authorize a literal fallback.

#### Delimiters, shared decisions and failure

Use existing left-to-right token/escape/construct precedence. A new multiline opener can occur only in ordinary paragraph content outside any supported or apparent link/image/reference label or destination. Existing physical-line-only recognition of those constructs wins; a failed apparent construct cannot borrow a later code closer. Same-line code remains supported in all existing contexts.

A code delimiter is an entire maximal backtick run. Outside code, existing backslash-escape behavior applies. Inside code backslashes do not escape backticks. Match the first subsequent entire maximal run of equal length within the established envelope; different-length runs are literal content. If there is no same-line closer, look ahead only across member lines. Check each continuation line's boundary eligibility before using any token on it, including a possible closer. Fences/block-like starts are not swallowed as code merely because a closer occurs later on that line.

On a complete match, exclude exactly opener through closer, including intervening physical line endings, from link/HTML/reference interpretation. Convert each internal physical line ending to one ASCII space. Replace each maximal run of characters satisfying Python `str.isspace()` with one ASCII space; then strip exactly one leading and one trailing ASCII space if both are present and the content is not all spaces, preserving I2.5's code normalization. This does not create multiline headings or labels. Resume immediately after the actual closer with original 1-based physical line/Unicode column positions; never scan a normalized concatenation for new surrounding links.

All context, heading/link, literal-protection and reference-definition passes must derive and consume the **same proven exclusion intervals**. No raw line-local reference pre-scan may independently interpret a definition inside a proved multiline span. Conversely, masking must not extend into an apparent multiline link/label or erase an unsupported definition outside a matched span. Determine the shared context/code decisions before applying document-wide reference protection and before granting I2.6 literal exemptions; no speculative match grants PASS.

If an opener cannot be closed before a boundary/EOF, emit I2-DOC-SCAN BLOCKED at the opener, mark the heading inventory incomplete and the remainder from that opener uncertain. Do not treat content after the failed opener as definitive verified links/headings or search across the boundary for recovery. Independent prior checks/files remain available. Multiline code in headings, labels/destinations, tables, lists/quotes and indented or ambiguous contexts remains BLOCKED. Multiline links/labels are not introduced.

### Single top-level ordered-item continuation fences

#### Ordered-item ownership

Only this form can certify the new fence context:

```text
HEADER = N ". " BODY
N      = [1-9][0-9]{0,8}
W      = number of ASCII digits in N + 2
```

HEADER starts at physical column 1. The separator is exactly one ASCII space; BODY begins with a non-space/non-tab character and is nonempty. BODY must not start another container marker, heading or fence opener under the existing lexical tests. Its ordinary inline contents are still checked under Part C. No marker-only item, tab separator, `)` ordered marker, bullet, quote, nested/repeated/mixed prefix or other container is newly supported.

Ownership can start at file/top-level block start or at a blank-separated unindented header; within an already certified item a valid column-1 header starts a sibling even without a blank. An inherited unsupported container without such a provable boundary cannot be promoted to this form. Keep existing unsupported-container detection before any interpretation as a top-level fence; a prefix such as `1. > -` is not a certified header.

While an item is certified:

- Blank physical lines retain the owner and set a blank-separator flag. They do not make an indented fence top-level.
- Ordinary nonblank continuation prose at exactly W leading ASCII spaces retains the owner. Existing prose/indentation checks still apply; there is no new prose indentation exemption. A nested marker/heading or unsupported context cannot be treated as ordinary continuation.
- A valid column-1 sibling starts a fresh certified item with its own W and clears the blank flag.
- A nonindented top-level heading, thematic break or fence ends ownership under existing boundary semantics, including without a blank; preserve existing top-level positives.
- Other nonindented ordinary text after a blank ends ownership and may establish top-level prose. Without a blank it is a lazy/ambiguous continuation: certification is lost, and a subsequent indented fence remains unsupported until a separately proved top-level boundary.
- Other nonblank indentation or an unsupported container transition loses certification. A blank alone cannot clear an inherited ambiguous owner and authorize a later indented fence. A new unindented block after a blank or a definite existing top-level block boundary may establish a fresh context; never recover through a guessed fence closer.

#### Ordered-fence recognition and payload

A new fence opener must be on a continuation line at **exactly W leading ASCII spaces**, while ownership is certified and at least one blank physical line separates it from the preceding nonblank item content. There are no extra zero-to-three spaces relative to this margin. Use existing opener rules: at least three identical backticks or tildes; optional info; backtick info contains no backtick. Lines disqualified as fence openers by the info rule retain existing same-line inline treatment and gain no fence exemption.

The closer must have exactly W initial ASCII spaces, the same marker with run length at least the opener length, and only ASCII spaces/tabs afterward. A physical payload line is permitted if blank as defined under Multiline code in established top-level ordinary paragraphs, or if its first W characters are ASCII spaces; remaining payload, including tabs after that margin, is literal code. Tabs cannot substitute for required margin spaces. A same-marker closer-shaped line of adequate length with a different space margin is unsupported, not an implicit container exit. Shorter/different-marker runs with valid payload indentation are literal code; they do not close the block.

Prove the complete block and its indentation/closer before granting exclusion. Exclude only the certified opener, payload and closer from Markdown link/heading/reference parsing. Payload may contain apparent containers, headings, references or links as literal code. After closer, resume at the next original line with the same certified item, clearing the blank flag; another continuation fence needs a new blank separator. No metadata or inline interpretation runs inside the block. Whitespace still examines original lines.

A dedented nonblank payload, wrong-margin adequate closer, missing closer or uncertain owner yields I2-DOC-SCAN BLOCKED at the opener (or at the unsupported fence when ownership was never certified), incomplete heading inventory and uncertain remainder. Do not parse an apparent suffix/closer as top-level recovery. Every existing F02 negative expectation remains BLOCKED: inherited bullet/quote fences/headings, marker-only cases, lazy continuations, repeated/mixed prefixes at arbitrary depth, and independent FAIL retention. Genuine top-level fences and existing same-line inline-run examples remain supported.

#### Ordered-fence historical margins

All three OPENBOX examples have a one-digit N, so W = 1 + 2 = **3 ASCII spaces**, with marker column 4, not a guessed generic 0–3-space top-level fence:

| Header | Blank before opener | Opener / closer | Nonblank payload margin |
| --- | --- | --- | --- |
| `docs/host/OPENBOX.md:39`, `1. ` | 40 | 41 / 47 | Exactly three spaces on 42–46 |
| `docs/host/OPENBOX.md:51`, `2. ` | 52 | 53 / 58 | Exactly three spaces on 54–57 |
| `docs/host/OPENBOX.md:62`, `3. ` | 63 | 64 / 70 | Exactly three spaces on 65–69 |

All delimiters are three backticks; opener info is `text`; closer tails are empty. The three-space prose continuations and blank-separated sibling transitions also fit the ownership rules.

### Inline links and destinations

Supported syntax is `[label](destination)` or `![label](destination)` on one line, no whitespace between `]` and `(`. Label may be empty for images only; nonempty otherwise. It may contain escaped punctuation, ordinary text, inline code, and paired simple emphasis `*text*`, `**text**`, `_text_`, `__text__`, `~~text~~` (nonempty, no nesting; underscores inside alphanumeric words literal). For link resolution label styling is immaterial; unescaped nested square brackets and nested links/images BLOCKED. Destination is either a nonempty bare token excluding whitespace, unescaped parentheses, angle brackets, quotes and backslash, or a nonempty `<...>` token excluding angle brackets, CR/LF and control characters. Angle destination may contain spaces. No unescaped balanced parentheses in bare destinations, no backslash escapes in destinations (use percent encoding), no optional title, no leading/trailing syntactic whitespace inside outer parentheses, no multi-line destination. Report unsupported alternatives, not partial destination success. Link/image label formatting that cannot be safely recognized is BLOCKED. HTML entities in destinations and heading/label text (named or numeric entity-looking sequences) are unsupported; no implicit entity decoding. Bare `&` not starting an entity-like sequence is literal.

HTTP/HTTPS destinations with valid scheme spelling (case insensitive), nonempty authority and no controls/whitespace are classified external, NOT RUN for availability; do not resolve or fetch. Other schemes, protocol-relative `//`, absolute filesystem/repository-root `/`, query-bearing relative destinations and empty destinations are BLOCKED. Fragment-only `#fragment` resolves to source Markdown; a lone `#` or empty fragment is BLOCKED. Split a relative destination on the first literal `#` before decoding; a second literal `#`, any literal `?` in a relative destination, invalid percent triplet, or raw backslash is BLOCKED. Percent-decode path and fragment exactly once as strict UTF-8, never `+` as space. Reject decoded NUL/control, backslash, slash encoded as `%2F`, encoded `?`/`#`, and residual `%` (prevents double-decoding ambiguity); reject encoded dot-segments (`%2e` forms producing `.` or `..`). Literal `.` and `..` segments are allowed, provided traversal stays within candidate root. Empty interior path segments BLOCKED. Encoded spaces and Unicode are supported; exact case-sensitive paths, no Unicode normalization. A trailing slash denotes directory and cannot refer to a regular file. Resolve segment by segment against candidate tree and implicit directory prefixes, never filesystem. Root escape BLOCKED. Encountering any symlink path or symlink ancestor BLOCKED before processing further traversal. Missing path/prefix FAIL; a file used as ancestor FAIL. A directory with no fragment may resolve (including candidate root if reached by valid relative traversal); fragments on directories or on image destinations remain BLOCKED. Ordinary links to regular non-Markdown blobs may use only the bounded text-envelope/source-line rules below. No fragment means target inclusion only; no requirement to infer README landing pages. For Markdown targets, compare the exact decoded fragment to the supported target anchor set, case-sensitive. Missing Markdown anchor is FAIL only when target heading inventory is complete; otherwise BLOCKED. Non-Markdown target dispatch and source-line outcomes follow the rules below. Locally present but absent from snapshot never counts as present.

### Non-Markdown text line fragments

#### Source target dispatch and text envelope

Retain I2.5 destination recognition, external classification, once-only decoding and exact candidate-tree path traversal in their existing order. Resolve inclusion before dependent fragment semantics, subject to those decoding/path preconditions. Do not open the live filesystem target.

For a destination with a nonempty decoded fragment:

1. HTTP(S) remains external NOT RUN with anchor NOT APPLICABLE; no source-line interpretation/fetch.
2. Images and directories remain BLOCKED for fragments. Symlink leaves/ancestors and unsupported representations retain inherited no-follow/I1 restrictions.
3. Markdown targets, identified by the existing ASCII-case-insensitive `.md`/`.markdown` suffix rule, use existing heading inventory, exact fragment comparison and uncertainty rules. An L-shaped fragment does not bypass Markdown dispatch.
4. An ordinary `link` to a regular non-Markdown blob, mode 100644 or 100755, may use the source-line grammar below. Other target forms receive no extension.

The entire validated frozen target blob must decode as strict UTF-8, contain no NUL, and contain no bare CR (each CR must be immediately followed by LF). LF and CRLF may coexist. No extension allowlist, language parser or execution is needed. This is a **supported byte/text envelope**, not a general binary detector: some non-source data can satisfy it, and some textual formats can fall outside it. No claim about source-language validity or semantic citation accuracy follows. A no-fragment link still requires only existing target inclusion; do not impose this envelope on unrelated targets.

#### Source fragment grammar and validation

Match the complete once-decoded fragment, case-sensitive and ASCII:

```text
POS      = [1-9][0-9]*
FRAGMENT = "L" POS | "L" POS "-L" POS
```

There is no leading zero, sign, whitespace, column suffix, alternate case, extra delimiter or implicit endpoint. `L1` means inclusive first=last=1; `L1-L1` is valid. `L0`, `L01`, `l1`, `L1-2`, `L1-`, `L-1`, `L+1`, `L1-L2-L3` and other nonmatches are unsupported BLOCKED, not definitive missing-anchor FAIL. Existing decoding rules precede this grammar: `%4C1` and `L1%2DL2` may decode to supported spellings; prohibited encoded separators, residual percent signs and double-decoding ambiguity remain BLOCKED.

For a grammar match, validate the entire text envelope, then count original physical lines: empty bytes have count 0; each LF terminates one line (a preceding CR belongs to that same terminator); a nonempty unterminated final payload contributes one line; terminal LF adds no phantom line. Consecutive terminators represent actual empty lines. U+2028/U+2029 and other Unicode characters do not split physical lines. Examples: empty=0; `a`=1; `a\n`=1; `\n`=1; `a\n\n`=2.

Require `1 <= first <= last <= total`. A reversed range is FAIL; otherwise an endpoint beyond total is FAIL. Target inclusion remains PASS for these definitive fragment failures. Validate reversal before out-of-range classification when both apply. A positive request against an empty supported blob is consequently out-of-range FAIL.

No conversion of an arbitrarily long endpoint to an unbounded decimal integer is permitted. POS strings are canonical decimal, so compare their lengths then ASCII lexicographic order for reversal and comparison against the canonical decimal total. Only convert endpoints already proved within total if needed. No truncation, digit cap or interpreter conversion exception may turn a valid huge positive endpoint into BLOCKED or PASS. Preserve canonical strings in reasons without converting them.

Malformed/unsupported fragment syntax or an unsupported text envelope is BLOCKED. Missing target remains target FAIL and dependent anchor BLOCKED when a fragment is required. Unavailable/corrupt snapshot/object identity remains under I1/I2 preconditions and cannot produce a line PASS. Live edits after freezing cannot affect results; a later frozen target shrink must invalidate unchanged inbound line references. No source anchor allocation or semantic/symbol validation is introduced.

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

No historical documentation rewrite, path exclusion, broad literal exemption, general indented-code/arbitrary pseudocode parser, protocol implementation change or silent grammar expansion is authorized. Any additional material incompatibility or required grammar expansion must return as a concrete finding to the architect for independent review and owner ratification. The bounded literal, interval and protocol-payload rules add no expression evaluation, numerical range validation or protocol semantics. The separately ratified non-Markdown source-line rules in I2.5 perform only their specified line-order/bounds validation; they add no protocol or source-language semantics.

### R5 compatibility corpus and limitations

The R5-A existing-contract execution has 76 Markdown paths, 71 supported scans, 30 BLOCKED issues, 557 local links, 275 external links, 93 local fragments and 912 anchors. Identity/whitespace PASS; scan/targets/anchors BLOCKED; external NOT RUN. It checked 95 added lines with zero whitespace violations. These are retained **executed old-contract** results, not results for implemented R5.

| Family | Actual source instances reviewed against final rules |
| --- | --- |
| Flat metadata | One envelope with two valid fields, skill file lines 1–4; only exact initial delimiter in all 76 files. |
| Inline break | Twenty exact tokens: eighteen in `docs/A01-C1-C-B2-D3-A-ACCEPTANCE.md` lines 162–185, two in `experiments/desktop-probe/ACCEPTANCE.md:16`. Every token follows already established table content/code; none occurs in a heading/label/destination or as standalone HTML. |
| Multiline code | One span, `experiments/gpu-worker/vulkan/README.md:205:21` through closer at `206:23`. Its top-level ordinary paragraph starts at 203; lines 203–211 are member lines and 212 is blank. The closer is on a member line, with no pipe/block/reference boundary conflict. |
| Ordered fences | Three blocks with exact ownership/margins listed in I2.5 under Ordered-fence historical margins; sixty other fences retain top-level rules. |
| Source fragments | Seven links in `docs/DesktopRoomie-A01-C1-B-implementation-plan.md` lines 36, 83–85: six range occurrences and one single-line occurrence, six distinct destinations/four regular text blobs. All satisfy grammar/envelope/bounds. |

| Frozen target | Exact referenced fragments | Physical lines |
| --- | --- | --- |
| `experiments/desktop-probe/src/x11/window.rs` | `L243-L250` | 1503 |
| `experiments/desktop-probe/src/lib.rs` | `L330-L358`, `L3-L8`, `L384` | 6794 |
| `experiments/desktop-probe/src/x11/render.rs` | `L111-L130` | 896 |
| `experiments/desktop-probe/src/geometry.rs` | `L5-L78` twice | 891 |

All four are mode 100644, strict UTF-8, LF-only, no NUL/bare CR, with final LF. Complete occurrence positions and frozen blob identities are in the identified investigation evidence. No source file or historical documentation is rewritten.

The original thirty blockers comprise five first scan restrictions, seven non-Markdown fragments and eighteen dependent incomplete-heading findings. Inventory found twenty breaks and three list fences because old first-error suppression obscures later instances. All eighteen dependent anchors exist under unchanged slug/collision allocation: one D3-A, one M01, sixteen OPENBOX. No existing dependent blocker should remain solely because of its originating syntax restriction after complete recognition.

The OPENBOX suffix contains twenty newly visible links: nine local (six inclusion-only, three fragments) resolve in investigation probes, and eleven external remain NOT RUN. Complete lexical inventory is 566 local/286 external links, 96 local fragments and 931 ATX anchors. These are investigation inventories, not amended-verifier output or acceptance thresholds to force through exemptions.

**Design objectives only:** 76 supported scans and removal of all thirty existing compatibility blockers. A later approved implementation must execute the complete candidate-wide scan and disclose actual results/newly exposed findings. The final-rule review found the R5-A scalar-alphabet omission explicitly corrected in I2.5 under Leading bounded flat metadata; without that correction the actual frontmatter would remain BLOCKED. No sixth material syntax/resolution family or residual incompatible construct was found after that ratified correction. Additional material incompatibility must return to architecture; no unlisted grammar expansion is authorized.

Historical source citations can drift while staying in bounds: `lib.rs#L384`, labelled Owner fatal handling, now contains `Box::new(flush)`, and the Owner startup range refers to changed surrounding helper code. Line-existence PASS does not validate semantic labels or recover historical source revisions. This is a disclosed limitation, not an implementation obligation or authority to rewrite history. No general renderer equivalence, binary detection, language validation, live remote verification, new CI/native/portability result or technical acceptance is claimed.

### Added-line whitespace

Compare regular Markdown blob content against the same path at baseline; new or previously nonregular paths use empty baseline. Deleted paths have no candidate-line whitespace check. Unchanged blob paths are skipped for whitespace, not for link scan. Use deterministic `difflib.SequenceMatcher(None, old_lines, new_lines, autojunk=False)` over raw physical lines (line endings retained); inspect candidate lines in insert/replace opcodes, not equal or delete. Check trailing ASCII space/tab before line ending or EOF and ASCII space immediately before tab anywhere in leading indentation; LF and CRLF accepted, no Markdown-hard-break exemption. New files cover every line. Report added blank lines at EOF (line payload empty or only spaces/tabs), not the normal single final line terminator. This is a specified added-line check, not a claim of identical Git diff alignment; mandatory separate `git diff --check` obligations remain unchanged. Unsupported encodings/line endings BLOCKED, no auto repair.

All R5 exclusions affect grammar interpretation only. I2.7 whitespace operates on original physical bytes/lines, including metadata, multiline code, list-fence delimiters and payload. Do not join/reflow lines for whitespace, alter diff alignment, or excuse newly added trailing whitespace/blank EOF. Coordinates remain original 1-based physical lines and Unicode columns.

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
| I2-DOC-ANCHORS | Complete referenced Markdown heading-anchor and supported non-Markdown text line-fragment checks; FAIL on definitive missing anchor or reversed/out-of-range source lines |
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

### Source-line fragment evidence and exclusion integrity

Preserve every I2.9 schema key/type/version, check ID/order, evidence path rule, exclusive-write behavior and reduction rule. `I2-DOC-ANCHORS` now covers both Markdown heading anchors and I2.5 non-Markdown text line fragments. Keep `kind=link`; destination is the original token, fragment its once-decoded string, and target the exact normalized candidate path. The validated candidate tree plus target path binds its blob/mode. No new fields or source-anchor records are added. `anchors` and `counts.anchors` remain Markdown allocations; `fragment_links` includes every recorded nonnull decoded local fragment under existing counting rules. Source-envelope failure is a fragment-resolution BLOCKED finding, not a new Markdown source-path scan category.

For an included regular non-Markdown target processed by I2.5's non-Markdown text line-fragment rules, use these exact `links.reason` templates; placeholders have no angle delimiters, OID is full lowercase validated blob SHA-1, T is canonical decimal total, and A/B are original canonical endpoint strings (single-line A=B):

```text
Source lines: blob=OID; first=A; last=B; total=T; result=in-range
Source lines: blob=OID; first=A; last=B; total=T; result=reversed
Source lines: blob=OID; first=A; last=B; total=T; result=out-of-range
Source lines: blob=OID; result=unsupported-fragment
Source lines: blob=OID; result=unsupported-text; cause=invalid-utf8
Source lines: blob=OID; result=unsupported-text; cause=nul
Source lines: blob=OID; result=unsupported-text; cause=bare-cr
```

The first template means target/anchor PASS; reversed/out-of-range mean target PASS/anchor FAIL; unsupported templates mean target PASS/anchor BLOCKED. Apply grammar before envelope validation. For the envelope, strict UTF-8 failure precedes NUL, which precedes bare CR; select the first applicable cause. For valid text check reversal before out-of-range. Emit corresponding non-PASS issues under I2-DOC-ANCHORS with the same reason. Inherited earlier failures (identity/read/path/image/directory/Markdown) retain their existing applicable reasons and dependency outcomes, rather than fabricating source totals or success. No private absolute path or raw target source is included in these reasons.

Unsupported/failed recognition cannot grant a partial exemption or fragment PASS. An uncertain Markdown heading inventory remains incomplete for the entire document under I2.5, including already allocated anchors. Keep independent safe checks/files and all definitive FAILs alongside BLOCKED. Do not infer zero applicability from partial scans. I2.9's BLOCKED-over-FAIL reduction, completeness and exit codes are unchanged; external NOT RUN remains deliberate. Newly exposed links and headings require real validation in full collision context.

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

### R5 compatibility fixtures and later verification

Fixtures below supplement all unaffected Part C requirements. Actual historical examples mean exact original source material from the pinned candidate, retaining their surrounding contexts and complete target/collision inventory where relevant; they are not path exemptions. Synthetic fixtures may use copied bytes in isolated stores, without changing repository history. Positive grammar assertions must not suppress independent link/whitespace failures.

| Area | Required positives | Focused negative/boundary coverage |
| --- | --- | --- |
| Metadata | Exact real skill envelope/body, including the literal apostrophe in `project's`; unique generic keys; LF/CRLF and unterminated final closer; body link immediately after closer with original coordinates; duplicate headings; whitespace violations inside otherwise valid metadata still detected. | Exact initial `---` alone; zero fields, missing/indented/alternate closer, duplicate exact keys, two separator spaces, tabs, blank/continuation lines, non-ASCII/quoted/nested/flow/block/tag/alias values; BOM-prefixed apparent envelope is not excluded; later prose plus Setext stays BLOCKED. Preserve displaced ordinary thematic breaks and explicitly reclassify the named initial-thematic positive as BLOCKED. |
| Break | All twenty real tokens; multiple per line; code/escaped forms retain existing behavior; valid and missing links before/after and after the final tag. | First-content/standalone tokens, only container/table separators before token, attributes, case/self-closing/closing variants, comments/anchors/entities, heading/label breaks; angle destination remains destination; malformed `[a]<br>(target)` never joins/falls back; references before/after still block. |
| Multiline code | Exact Vulkan paragraph/span; LF/CRLF; maximal runs of varied lengths with differing interior lengths; fake links/inline HTML/reference-definition-looking continuation lines inside a proven span; real links/definitions before and after with original coordinates; matching closer at an otherwise ordinary line start. | No closer; closer only across blank/fence/heading/Setext/thematic/list/quote/indent/pipe/HTML boundary; block-like continuation containing a closer still stops; a three-plus-backtick closer line that is itself a valid fence boundary is not swallowed; multiline heading/label/destination/table/list/quote cases; opener in apparent malformed label; code failure cannot hide a reference or permit literal fallback; outside-span definitions retain document-wide protection. Every pass agrees on exclusion. |
| Ordered fence | All three exact OPENBOX items, intervening prose and complete suffix; both markers, longer compatible closers, valid info rules, blank payloads, tabs only after required payload margin, sequential sibling W changes, item exit, adjacent real good/broken links/headings and code-fake links/definitions. | All existing F02 negatives unchanged; bullet/quote/nested/repeated/mixed/marker-only/overlong or zero/leading-zero marker forms, `)` marker, extra/tab separator, no blank before fence, margin too small/large, tabs before margin, lazy continuation, ambiguous inherited ownership, dedented payload, wrong-margin adequate closer, missing closer, short/different-marker runs alone never close. Unsupported suffix cannot restore complete inventory. |
| Source lines | All seven real links; single/equal/inclusive ranges, first/last lines, empty interior lines, LF/CRLF mixtures, unterminated final line, Unicode separators, executable text, once-decoded spelling; Markdown L-shaped fragments still use heading inventory; external source URL stays NOT RUN. | `L0`, leading zero, lowercase/sign/column/partial/multiple delimiters, reversal/out-of-range/empty blob; endpoint strings beyond Python integer conversion limits give correct definitive bounds/reversal outcomes; invalid UTF-8/NUL/bare CR cause ordering; supported envelope does not assert binary detection; image/directory/symlink/ancestor escape, excluded/missing target, corrupt/unavailable frozen object; live edits after freeze cannot affect checks; later frozen-source shrink invalidates unchanged inbound links. |
| Evidence/safety | Existing exact six docs IDs/order/schema v1; deterministic reason templates/outcomes; source lines do not inflate anchors; all original physical whitespace/coordinates; repeated execution deterministic; no input/index/worktree mutation. | Identity mismatch, output collision, missing required evidence/ID, invalid decoding, partial scan, mixed FAIL/BLOCKED in one/across categories, target FAIL/dependent anchor BLOCKED, no false N/A or partial-inventory fragment PASS. |

Retain all existing I1 test identities and bodies, all closed F01 precedence/regression coverage, every existing F02 negative expectation, literal/reference/protocol protections and unaffected supported top-level/container-prose examples. The single explicitly superseded initial-thematic positive expectation changes only as I2.5 under Leading bounded flat metadata states. No finding is reopened or reclosed by fixture design.

A later separately authorized implementation must execute applicable complete regression coverage, independent synthetic fixtures not supplied solely by the implementation author, full candidate-wide docs verification, scope/whitespace/nonmutation checks and required source review. Report new counts from real evidence, not this inventory as a substituted expectation. Any residual incompatibility returns to design. The independent portability gate, owner acceptance and exact publication/CI obligations remain separate.

### Exclusions and gates

No external link fetching, automatic fixes, arbitrary test command execution, framework-specific output adapters, general Markdown rendering, CI integration, Git publication automation or D3-C-I2 continuation. Python standard library and Git only. Reuse the I1 foundation and executable source identity. Automatic inventory collection remains deferred. The verifier cannot establish recording truth, completeness of captured emitted names, preservation of test bodies/semantics, semantic adequacy or exact GitHub renderer equivalence.

New coverage is requirement-driven; no arbitrary new test count. Independent implementation/source review must use its own synthetic cases, preserve I1 regression coverage and actually exercise these positive/negative obligations. Run representative and full candidate-wide Markdown verification in the authorized implementation checkpoint, report actual FAIL/BLOCKED outcomes and return material incompatibilities to design. These requirements do not grant authority to change historical documents or relax the grammar. Preserve separate source review, meaningful technical verification, owner-native obligations when applicable, exact pushed-SHA/matching CI obligations when publication is separately authorized, and the final independent portability/cold-start gate in Part A. Mechanical PASS is limited to named inputs and operations; it does not grant semantic review PASS, technical acceptance, finding dismissal or mission advancement.

# I2-A acceptance closeout

**DR-W02-I2-A — TECHNICALLY ACCEPTED — OWNER APPROVED, 2026-11-28.**
Independent implementation and correction review passed. I2-A-F01 and
I2-A-F02 were independently closed. I2-A-R5-F01 was independently closed
following R2. I2-COMP-F01 is closed.

The acceptance applies to raw candidate tree
`0578a8062f5f94da2da5774c676cdcea7536f1f0` over `a01` HEAD
`b1f8312a648c4f3b1fca66d15343460d4f948423`, under the specification revision
with SHA-256 `3e5a8c1b8641a65fa8c021ffdd7c7347572d905268f20bf0a92c0e64e09c45a8`.
The three implementation files are under [the verification toolkit](../../tools/verification/README.md).
The documentation closeout records acceptance of that exact implementation.

- **Local implementation verification.** The regression suite passed 78 of 78
  tests, preserving all 32 original I1 tests and all six I1 operations. The
  frozen candidate scan supported 76 of 76 Markdown paths and cleared all 30
  original blockers, with zero new blockers or definitive failures. It recorded
  566 local links, 96 local fragments, 952 Markdown anchors and 111 added lines
  with zero whitespace violations. External availability was NOT RUN for 286
  links. The supplemental 7,785-case scanner comparison passed locally with
  the explicitly authorized R5 first-line reservation difference. The
  original standalone matrix was unavailable.
- **Independent ChatGPT review.** Source inspection and fixture execution
  passed. The R2 correction integration matched all 90 expected outcomes,
  the extended ordered-fence matrix had zero discrepancies across 192,696 cases,
  and the prior general integration fixtures passed 78 of 78. ChatGPT independently
  reconstructed the accepted verifier blob
  `5b9ab7d448519f0944b99f66cfcd9de7374a153f`. Full repository reconstruction
  and the complete local regression suite were not independently rerun by ChatGPT.

The following gate summary records the I2-A-F checkpoint.

I2-B, recorded test-inventory comparison, is the next eligible checkpoint and
requires a separately authorized pinned assignment. The mandatory
[DR-W02 portability and cold-start exercise](#mandatory-portability-and-cold-start-exercise)
remains pending without a waiver. Publication remains a separate gate.
D3-C-I2 remains paused and technically unaccepted.

# I2-B acceptance closeout

**DR-W02-I2-B-R1 — TECHNICALLY ACCEPTED — OWNER APPROVED, 2026-11-28.**
The owner explicitly approved the corrected implementation after independent
correction review **PASS**. I2-B-F01 is **CLOSED**. The review reported zero
new findings.

| Identity | Exact value |
| --- | --- |
| Branch and base commit | `a01` at `c56cc82d5b3ac6265835512d2c1d9490bc1ef90d` |
| Base tree | `0c9e234560b9b8a8cc17f5e451b4e467307f571b` |
| Initial reviewed implementation tree | `d655bdb5f5f632031935df36bae1b6e95a144249` |
| Accepted R1 implementation tree | `07983cf7139b89f82f192734798678327b0f22ca` |
| Pre-closeout specification SHA-256 | `6413c0a3be04787b55b1df5d43f21394a76d69effeee52d7228331f7c8354ca9` |
| Initial implementation patch SHA-256 | `1bb460e686f59c836e8667cc8894876c14a05870ae95e43f19a52d4b640b4387` |
| Incremental R1 patch SHA-256 | `d7960644917a2264766591f81f3a08201c5c4b3ee62515dc4b1b86b514d113de` |

The accepted changes are confined to [the verifier](../../tools/verification/verify.py)
and [its regression tests](../../tools/verification/tests/test_verify.py). The
initial patch is relative to the base tree. The R1 patch is relative to the
initial reviewed implementation tree.

- **I2-B-F01 correction.** The retained inventory validator now accepts a
  `NOT APPLICABLE` issue only for execution of a listing-only configuration
  with an exactly matching execution record. It rejects contradictory,
  duplicate or unmatched applicability issues. The original counterexample,
  reproduced locally through the real I1 helpers, returned PASS on the
  initial implementation and BLOCKED on R1.
- **Local implementation verification.** All 91 regression tests passed.
  All 88 preceding test identities and bodies were preserved exactly,
  including all 32 original I1 tests. All six I1 operations were preserved.
  The frozen implementation scan supported 76 of 76 Markdown paths with
  zero blockers or definitive failures. Deterministic evidence, reconstruction,
  scope, whitespace and nonmutation checks passed.
- **Independent ChatGPT review.** The initial implementation and focused R1
  correction were reviewed, and the incremental patch identities were
  verified. Reviewer-authored isolated fixtures confirmed valid ordinary,
  listing-only and mixed configurations, rejection of contradictory
  applicability evidence and retained mixed FAIL/BLOCKED reduction. The
  experiments used extracted implementation functions with substitutes for
  unchanged I1 helpers. Full repository reconstruction and complete regression
  execution were verified locally. The independent experiments established the
  outcomes of the isolated fixtures.

The review disposition and approval above were supplied by the owner. The
retained local I2-B and I2-B-R1 evidence supports the implementation verification.
DR-W02-I2-B-F is the documentation closeout for the accepted R1 tree and
proceeds to independent documentation review. Publication remains a separate
gate. I3 requires separate authorization. The mandatory
[DR-W02 portability and cold-start exercise](#mandatory-portability-and-cold-start-exercise)
remains pending. D3-C-I2 remains paused and technically unaccepted.

# Part D — Ratified I3 interface

## I3.1 Authority, provenance and checkpoints

Part D defines the effective I3 interface for DesktopRoomie. The owner
ratified the exact combined P, R1, R2 and R3 design on 2026-11-28, following
the final independent design review. The consolidation requires its own
independent fidelity review before implementation. Every later checkpoint
requires a separate pinned assignment identifying the allowed paths, actions
and verification. The following identities refer to the original retained
design and review artifacts.

| Artifact | SHA-256 |
| --- | --- |
| DR-W02-I3-P.md | `914d36e20ce66f0958bddc48303041e6f6c863e700febee8f91044baa0cd2641` |
| DR-W02-I3-P-R1.md | `88240fd1b6543c97b20d5fca31818a059b358605b840bcff31d9f5868986e264` |
| DR-W02-I3-P-R2.md | `4ad392219ccd1a58e3414a2d7366ef42dc4ec376fb7e6c5ec00bb90bdf6de908` |
| DR-W02-I3-P-R3.md | `09479abed9ecbb61c0592ffb30a2caedb74b0645bb47aabb6ac2bbd37d5bb97d` |
| DR-W02-I3-P-R3-FINAL-INDEPENDENT-DESIGN-REVIEW.md | `50473d97b3721e19eabf20e51e78b0beed7a04eda9df8ef1a736921e20846a8f` |

The design and consolidation baseline was branch `a01`, HEAD
`8af65702f157b24b97322eb4fc4aa641874ab6d8`, tree
`c2b71a41d25805b90833d8b518bd4838c33b15f8`, and sole parent
`c56cc82d5b3ac6265835512d2c1d9490bc1ef90d`. The five-commit local lead is
relative to the previously independently verified published anchor
`84f29691fa2ceffa0c35c2b333c6d22421603d94`. The preceding specification
has SHA-256
`13c4a74e030e937c64e5f48b736f7a01a093819403ab12e139552719361a78cb`.

The final independent design review by Codex returned **PASS**, closed
I3-P-F01 through I3-P-F07 at design level, and reported no new findings.
The closures cover patch-byte and endpoint identity, producer profiles and
partial evidence, listing-only execution nullability, prior assignment and
anchor identity, output isolation and actual route feasibility, operational
policy and review gates, and external issue consistency, respectively.

For F05, the reviewer assessed the diagnostic source and owner-reported
capability output from the ordinary terminal with representative repository
and retained-evidence inputs. Route A was unavailable in that observation.
Route B was feasible using the authorized existing `/dev/shm` parent, a direct
tmpfs with one mount presentation and a different device from the observed
inputs. The reported probe created, opened, checked and removed one disposable
private empty directory relative to the held parent descriptor. This evidence
covers the observed workflow and location. Integrated I3 creation, writes,
confinement, sealing and failure handling still require implementation
verification. The managed session's write restriction at `/dev/shm` remains
applicable. Route B is volatile. Keep durable evidence and reconstruction in
approved durable storage.

The trust and authority provisions in Part A, the accepted I1 contract with
its later dispositions, and the effective I2 contract in Part C continue to
apply. This includes R5, I2-B-F01, and all eight accepted operations
(`status`, `freeze`, `scope`, `validate`, `diff`, `replay`, `docs` and
`test-inventory`). Preserve all 91 accepted regression test identities and
bodies, including all 32 original I1 tests. Apply AGENTS and WORKFLOW, load
applicable context through STATUS and INDEX, and preserve ARCHITECTURE and
INVARIANTS. Evidence identity, review-chain provenance and output isolation
make this a High-risk interface.

- **I3-A** implements the local `handoff` command, its tests and usage
  documentation. Exact paths are `tools/verification/verify.py`,
  `tools/verification/tests/test_verify.py` and `tools/verification/README.md`.
  Keep the existing Python standard-library and Git-only executable on Linux,
  with its source identity covering only `tools/verification/verify.py`.
  Use the existing patch generation and replay operations. Do not add an
  executable module, evidence database, test collector, general-purpose
  workflow language or agent orchestrator. The sole producer schema addition
  is specified in [I3.5](#i35-correction-linkage-and-patch-bytes).
- **I3-B** integrates the approved permanent policy into `AGENTS.md`,
  `docs/WORKFLOW.md` and `docs/INDEX.md`, subject to independent
  documentation review and owner approval. The exact integration boundaries
  are in [I3.9](#i39-permanent-operational-policy-integration).
- **DR-W02-F** remains the mandatory practical validation, independent
  portability and cold-start exercise, measured assessment, final acceptance
  and closeout. D3-C-I2 remains paused and technically unaccepted.

At the 2026-11-28 consolidation checkpoint, the separate I2-B-F
reviewer-record reconciliation was pending. The reported
prior independent documentation PASS is corroborated by the architect's
account of a matching prior summary and by independently verified author
evidence for the current tree `c2b71a41d25805b90833d8b518bd4838c33b15f8`
and incremental patch blob `bb98d26413bb323b04ef451a8d246d4b0a62c9ad`,
SHA-256 `11a2727eba9cee6f4ca675059899a6fc93c91590547d0458703b6f15661a9acf`,
from the accepted R1 tree `07983cf7139b89f82f192734798678327b0f22ca`.
The exact independent review record must be available and linked to its
candidate, scope, verdict and limitations before reconciling STATUS or
advancing past this prerequisite. Request that one record. A focused
re-review, if genuinely needed, requires a separate owner assignment. Keep
historical pending wording as a dated observation and preserve the accepted
I2-B-R1 implementation and finding closure. No historical reconstruction
or rerun is required by this consolidation.

### Preparation closeout dispositions

**2026-11-28 — I2-B-F review prerequisite reconciled (I3-A-P-F03).**
The original independent I2-B-F documentation review record remains
unavailable. The replacement review of exact historical tree
`c2b71a41d25805b90833d8b518bd4838c33b15f8` was initially **BLOCKED**
on historical correction-review provenance in
`DR-W02-I2-B-F-R-INDEPENDENT-REVIEW.md`
(SHA-256 `bee5f735ef9129ae77f392d8b3869a175785a51f20faf04e930dc10750b743f9`).
The focused continuation, `DR-W02-I2-B-F-R-R1-INDEPENDENT-REVIEW.md`
(6,251 bytes, SHA-256
`6aa78166556729a998bd923a75379c73029cd9e93dc516ebc430780275c28b74`),
returned **PASS** for that documentation tree and closed
`DR-W02-I2-B-F-R-F01`, carrying forward the prior exact reconstruction
and scoped documentation checks. The owner-confirmed historical technical
review relay ties correction PASS and isolated-fixture coverage to the
accepted R1 tree `07983cf7139b89f82f192734798678327b0f22ca`.
The relay summarizes reviewer observations and leaves the original
messages and any verbatim review artifact outside the supplied evidence.
It does not separately enumerate historical patch-identity checks or the
mixed FAIL/BLOCKED reducer fixture. The historical acceptance and
I2-B-F01 closure stand. The replacement verdict satisfies the I2-B-F
review prerequisite for that tree. It supplies no new technical review,
CI, native, publication or portability result.

**2026-11-28 — I3-A-P-F02.** The owner ratified the exact ten-selector-key
correction to I3.8 in the DR-W02-I3-A-P-C assignment. The private
result row has 19 keys: the ten existing I3.4 selector keys and the nine
existing I3.8 projection keys. All fields, schema versions, semantics
and disclosure restrictions are preserved. The preparation closeout
candidate requires independent documentation review and grants no I3-A
implementation authority.

Canonical design persistence, executable work, policy integration and
acceptance closeouts have separate authority. No automatic advancement,
branch change, staging, commit or publication follows from Part D.

### Exact limited supersessions

| Prior requirement | Effective limit |
| --- | --- |
| DR-W01 section 6 and the former WORKFLOW paragraph on identifiable candidates | P01 and Part A section 5 replace only the routine patch/content-hash requirement for uncommitted snapshots. Mission-specific integrity, historical evidence and all other obligations survive. |
| WORKFLOW routine delivery of both correction delta and cumulative diff, including the INDEX reviewer profile's routing | Make the delta, affected context and cumulative reconstruction accessible. Use direct authorized access first. Transfer only the minimum needed when direct access is unavailable. Keep the cumulative reconstruction locally accessible unless the recipient needs it. Preserve the review expansion, finding and publication rules. |
| I1.5 and I1.6 and the general preservation of producer results | Add only the successful schema-v1 diff/replay `patch_blob` field. Preserve historic retained records and every other existing field, check, exit, strict replay and first-error guarantee. |
| Initial I3 result projection and correction linkage | Use the exact accepted producer profiles and partial-result forms, explicit invocation identity, prior assignment binding and typed byte-linked delta in I3.4 through I3.7. Earlier contradiction rules keyed to common producer identity, current-assignment binding of the anchor and free-text patch pointers impose no additional condition. |
| Initial I3 output path, rendering and Git-state requirements | Apply the complete preflight and private/transferable rules in I3.3 and I3.8, with separate reported publication authority and result. R3 replaces R2's ancestry-wide device refusal with the two write-mount routes and replaces the corresponding F05 fixtures only. |
| Initial I2 companion projection and later listing-only and external refinements | Apply I3.7. R3 replaces R2's listing-only nullability scope and the corresponding F03 fixtures only. Nullability applies independently of outcome to all readable known listing-only execution rows. R2's external issue and contradictory-PASS guards and fixtures survive. |
| Initial CLI-help exception, mandatory transition recommendations and I2-B-F chronology language | Preserve all existing test bodies and add a separate help test. Use role- and assignment-driven session advice. Keep I2-B-F reconciliation as the separately pending exact reviewer-record prerequisite described above. |

### I3-A acceptance closeout

**2026-11-29 — TECHNICALLY ACCEPTED — OWNER APPROVED.** Acceptance
covers DR-W02-I3-A-R5 at exact tree
`9e2090eac00e2d91575ee61a5768e72eb542fe88`, on branch `a01`
over pinned HEAD `249b6feeb9f099a65e7ce62fadf33c9c7cebeb8c`
and baseline tree `ad09fd57df899d31aaa29b05b8aa81b391f80b28`.
The accepted verifier source tree is
`a8a925821760cb104ff4cda65eabf8e989bc20c1`, with executable blob
`d054c95e777e6da452781a76d94bbe8a1aaca004`. The cumulative implementation
patch has blob `5546296f406c23ee7c31615221462269e09344b9` and SHA-256
`75bcbf597f2395df9619b3125b2a0036edbf18e9668fd3ced0ddef93553bae5a`.
Its retained baseline reconstruction remains the implementation evidence
anchor. The documentation closeout has its own candidate identity.

The cumulative independent PASS is recorded in the retained private
`DR-W02-I3-A-R5-INDEPENDENT-REVIEW.md`, SHA-256
`e51012341325d34d6b37125baef4fb3d74b0535ae5db78ae7e3f7788733214e0`.
It reviewed the specification at SHA-256
`3506c2ff0fa788e18ea267f4d057f86baef5628f990aefd6cff6ff231cc58e46`
with the separately ratified R3 clarification. The private owner decision
`I3-A-OWNER-ACCEPTANCE.md`, SHA-256
`095177828247820bc90f99d39aa1961244173fa4698dc66d141cb87433ce96ec`,
accepts that exact implementation and evidence. The private R3 record
`R3-OWNER-IMPLEMENTATION-AUTHORIZATION.md`, SHA-256
`9c64fc7b2c9f664f4de61c172999a1003a458f4086eff9d767c0246f98d0c41f`,
supplies the clarification consolidated in [I3.8](#i38-output-outcome-and-transfer-contract).

The independent ledger closes DR-W02-I3-A-F01 through F09. It preserves
the corrected baseline pin (F01), I1 prerequisite fix (F02), exact
Route B retention (F03), I2 execution row and issue consistency (F04),
post-publication cleanup fix (F05), accessible R3 ratification (F06),
committed exit with late SIGINT (F07), committed exit with absent stdout
(F08), and prepublication refusal exit with unavailable reporting (F09).
Earlier verdicts and their evidence remain historical records.

The review records 114 passing independent tests and verified owner-terminal
Route B execution and retention within the recorded cases. Coverage from
earlier owner runs applies to their exact candidates and observed conditions.
The review used Git 2.56.1 and Python 3.14.10. Minimum-version compatibility,
matching CI, live remote publication state and native compositor acceptance
remain unestablished. Owner acceptance covers I3-A. The documentation
candidate requires focused independent review. I3-B requires separate
authorization, DR-W02-F and its portability and cold-start exercise remain
pending, and D3-C-I2 remains paused.

### I3-B acceptance closeout

**2026-11-29 — TECHNICALLY ACCEPTED — OWNER APPROVED.** Acceptance
covers the P01–P05 policy and navigation integration in `AGENTS.md`,
`docs/WORKFLOW.md` and `docs/INDEX.md` at exact tree
`05128b8082445efedcc28c00be109ed6ffa98f06`. The implementation used
branch `a01`, baseline HEAD `477a19c1ddf94a837574adf278d86d48a90c52a0`,
baseline tree `4d74d63f9022b0201f211ce6b7df24dd2a085af6`, and the
ratified specification at SHA-256
`76705df52afe3d6adb4f7b50ee42208273c48e3406d660b01266240de9474933`.
The retained cumulative implementation patch has Git blob
`4b71a11406ef25f5b9a93560b731df1537261bda` and SHA-256
`70442a3ec9cbc77e5a68d9b4514a04920d1db8283cb531b36642dfd79277fc06`.
The accepted implementation and this documentation closeout have separate
candidate identities.

The retained private `DR-W02-I3-B-INDEPENDENT-REVIEW.md`, SHA-256
`edc14abfb49c561a253bdd6a22140e98b0c8badfcdb3b2d97ddf10c342b347ad`,
records independent PASS with no new findings. It binds the exact
implementation authorization at SHA-256
`5d30d1e9c26373186bf273f98bbd90fed4ef38200b58b1ae67cd29cb993b1965`.
The separate owner acceptance record has SHA-256
`e22503a1497ed196c89e8f8373a1b607df6a4992780a68a0f9cb4f3cfb6e7d93`.
The bounded closeout authorization has SHA-256
`4addcfe0f44e59c58c9abfcdef043c802680709ffb42c2d2b434e8ba35c46ffa`.

Independent verification reproduced the accepted tree by strict Git
replay, confirmed 198 unchanged mode and blob pairs out of 201 paths,
and passed live parity, whitespace and full candidate-wide documentation
checks, including unchanged inbound links. The review traced P01–P05
and challenged identity, authority, evidence failure and fallback cases.
External link availability was NOT RUN. The I3-A verifier source tree
`a8a925821760cb104ff4cda65eabf8e989bc20c1` and executable blob
`d054c95e777e6da452781a76d94bbe8a1aaca004` are preserved. The 114-test
independent I3-A coverage and owner-terminal Route B observations retain
their recorded scope. Minimum-version compatibility, matching CI, live
remote publication state and native compositor acceptance remain
unestablished by this documentation work.

**I3-B-P-OBS01 — reconciled in the closeout candidate.** The preceding
I3-A closeout describes its historical pending-review checkpoint. The
retained private `DR-W02-I3-A-F-INDEPENDENT-REVIEW.md`, SHA-256
`2b4095cdb42f69c22cb82b2714ca9c667f952ebcd5ec6c3f964abb950bd635f6`,
records independent PASS for exact tree
`4d74d63f9022b0201f211ce6b7df24dd2a085af6` and the specification digest
identified above. The I3-B reviewer verified this prerequisite and
carried the STATUS observation forward for separately authorized
reconciliation. STATUS now reflects that evidence.

At this I3-B closeout checkpoint, focused independent documentation
review and final DR-W02 validation were pending. The later
[DR-W02-F closeout](#dr-w02-f-final-validation-and-acceptance) records
their dispositions. D3-C-I2 remains paused and technically unaccepted.

## I3.2 Purpose and command

The command assembles a compact local transfer text and a structured record.
It checks frozen candidate and assignment compatibility, reports outcomes
from explicitly selected producer records, attributes human statements, and
identifies located references. A producer outcome describes its recorded
operation. A human statement retains its attribution. Located evidence
establishes safe existence and type only unless consumed under an explicit
rule. The assembler never declares a mission ready or accepted.

The trusted environment is owner-controlled. Detect mismatched or stale
candidate identities, inconsistent consumed fields, unavailable required
files and incomplete records in the supported envelope. Reviewer
authentication, truth of reported execution and detection of arbitrary
coherent edits to a result and all its dependencies remain outside that
envelope. There is no universal additional hash, signature or archive
requirement. Preserve mission-specific integrity requirements.

```sh
python3 -B tools/verification/verify.py handoff --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --record FILE --out NEW_DIR
```

All options are required. Repository, assignment, snapshot, full expected
SHA-1 and output follow the I2 shared conventions, with I3 output preflight
below. The explicit record JSON is a derived descriptor. Use existing strict
JSON, no-follow, retained-object, assignment, scope and verifier
preconditions. Bind the independently supplied current tree and pinned
baseline offline once. Reuse validated stores in the invocation. Offline
checking establishes neither live candidate parity nor current remote,
test execution, staged or published identity. Do not rerun producers,
generate patches, copy retained objects, discover historic evidence, use the
network, evaluate shell input or execute recorded arguments.

Manual handoff remains available for sparse or preparation states,
postcommit or published candidates, changed bases, and unsuitable,
inaccessible or disproportionately costly routes. Apply the same identity,
review-chain and transfer discipline, including exact full commit/tree and
tested-source identities where applicable. Routine checks and required gates
still apply. The command is an efficiency aid. It does not require a
mandatory automated invocation, human transcription form or full upload.

## I3.3 Complete preflight and bounded output routes

Strictly decode the descriptor using no-follow access before output
creation. Enumerate every explicit input before writes, including the
repository and Git metadata exclusions, current assignment, descriptor,
current snapshot, selected producer directories and all generic file or
directory references. This includes prior assignment, snapshot and review,
delta patch, legacy binding and invocation references. No unknown
exclusion set may proceed. An invalid descriptor that prevents complete
enumeration yields structured refusal and exit 2 without writes.

Validate raw absolute Linux descriptor path spellings before normalization.
Reject root-only references, empty, dot and dot-dot components, NUL, control
characters and lone surrogates. Do not expand home, environment, URI or glob
spellings. Use directory-relative no-follow path component and type checks.
Reject symlink ancestors and leaves for reads, traversal, special files,
unsupported paths and bare repositories or unsupported worktrees per I1.
Generic references receive metadata-only checks for existence and type.
Never enumerate their contents. Open only explicitly authorized inputs or
fixed recognized result/companion siblings for their specified typed
consumption. Do not follow free text or producer-supplied paths.

Enforce two-way lexical output overlap exclusions for all inputs, including
missing optional input spellings, live repositories, Git metadata and bare
Git destinations. Use no-follow device/inode identity checks where
available for file and directory aliases. Reject duplicate producer objects,
duplicate generic paths or references including hard-link aliases, and
inconsistent roles or transfer instructions. Include recognized result and
companion siblings selected as separate references in the alias checks.
Shared inode identity does not authorize access. A current or anchor
snapshot may also be the corresponding producer directory or required anchor
reference with identical purpose and one local retention action. Legitimate
input containment, such as the explicit delta patch within its diff
directory, is supported. The typed patch uses one file reference and
transfer action. A required identity check that cannot be established blocks
assembly. Unsafe references always BLOCK. Optional missing references are
unavailable. Required missing or wrong-type references BLOCK.

The caller supplies an existing authorized non-symlink output parent. Apply
the following Linux envelope only to `handoff`. A rejected parent yields
refusal and has no automatic replacement.

### Common output isolation checks

Safely open each required existing input, other existing explicit inputs and
the output parent with no-follow component traversal. For a missing optional
reference, establish the nearest safely opened existing ancestor and
validated missing suffix while keeping its lexical exclusion. Use actual
descriptor `fstat` identities for components and output-parent ancestry
through the namespace root. Compare directory identities against explicit
directory input roots. Their common ancestors are not themselves input
roots. Reject overlaps and inconsistent ancestry. Hold the output parent
descriptor through creation.

Use complete current mount-namespace topology from
`/proc/self/mountinfo` and actual descriptor mount IDs from
`/proc/self/fdinfo` field `mnt_id` or equivalent standard-library-accessible
data. Parse mount IDs, parent IDs, major/minor devices, filesystem roots and
decoded mountpoint paths, including mountinfo escapes. Correlate descriptor
mount IDs and devices with the actual mount records. Determine all mounts
strictly below each explicit directory input by decoded, component-boundary
containment in the topology metadata. Do not traverse private directories.
Include hidden or stacked descendant records conservatively. Refuse relevant
malformed, ambiguous, hidden/stacked or inconsistent topology where the
proof cannot be completed, as well as inaccessible topology or unsupported
descriptor and mount representations.

The write mount is the retained output-parent descriptor's actual mount.
Check its device against the applicable route. Continue ancestor identity
and lexical checks when reaching the parent crosses other mounts. Require
exactly one mountinfo record on the write device in the complete namespace,
matching the parent's descriptor mount ID and major/minor device, with
filesystem root `/`. Reject any alternate presentation of that device,
including bind or stacked mounts outside the input paths. Do not attempt
coordinate mapping or a general alias resolver. All common and specific
conditions of one route must hold.

### Route A — ordinary single-mount workflow

Every explicit existing input, applicable nearest existing missing-reference
ancestor and the output parent must share the same supported direct local
mount ID and device. The write filesystem must be ext4, XFS (mountinfo
`xfs`) or tmpfs. Overlay, FUSE, subvolume, multiple-presentation and
ambiguous layouts are outside the envelope. Refuse all mounts strictly below
any explicit input directory or conservatively protected missing-reference
ancestor. Within this envelope a disjoint sibling output is supported by the
single mount presentation and the direct no-follow lexical and directory
identity checks.

### Route B — separate tmpfs scratch workflow

Use a direct tmpfs write mount with root `/`, the single presentation above
and an explicitly authorized existing parent. `/dev/shm` is a potential
location when its actual mount, disjointness and write access qualify. Every
explicit existing input and every nearest existing missing-reference
ancestor must be on a different device from the write mount. No mount at
or below an explicit directory input may present the write device. Each
relevant input mount and all descendant mounts must be directly identified
as ext4, xfs, btrfs or tmpfs. Refuse other, ambiguous and opaque overlay or
FUSE presentations. Btrfs is supported here only as an input filesystem type,
without any cross-subvolume equivalence claim. A nested input mount on
another supported device or alternate presentation of an input device is
permitted if all checks still hold. Shared or aliased input filesystems in
the namespace-root ancestry do not alone disqualify distinct tmpfs.
Scratch mounted under an explicit input is ineligible. Maintain both lexical
and actual ancestry exclusions.

Tmpfs keeps immediate derived assembly and private results and can disappear
on reboot or unmount. Preserve raw evidence and reconstruction at their
authorized durable locations. When durable I3 output is required, use a
verified durable Route A or obtain explicit owner authorization for later
retention with updated provenance and reference locations. Do not
automatically copy, relocate, or introduce routine new transfers. Do not
use a potentially loop-backed disk filesystem as a Route B write mount.

### Creation and sealing

Immediately before output creation, recheck relevant descriptor identities,
ancestry, mount topology and exclusive target absence. Use exclusive mkdir
relative to the held parent descriptor, mode 0700, and open the new
directory without following links. Keep subsequent writes confined to that
descriptor, with exclusive private files (0600 per I1) and the final seal
described in I3.8. No unchecked path fallback, overwrite, resume or
cleanup of earlier evidence. Only tool-owned scratch within its designated
safe root may be removed. Do not mutate input, repository or evidence.

Ambiguity, conflicting observations, unsupported or inaccessible inputs or
routes, and observed topology drift before creation yield BLOCKED/exit 2.
Preflight refusal occurs before writes and emits a structured diagnostic
when delivery is available. No output directory or file is promised on
refusal. Creation failure cannot yield PASS. Require a quiescent owner-controlled filesystem
and mount namespace. No atomic snapshot or adversarial isolation guarantee.
Do not change mounts, elevate, enter another mount namespace, change system
configuration or bypass agent access restrictions. Keep raw mount metadata out of transferable text. Disclose private paths
only under I3.8. This route policy leaves I1/I2 unchanged.

## I3.4 Exact input descriptor v1

Required root keys are `schema_version`, `actor`, `results`,
`references`, `review`, `observations`, `pending`, `next_gate`,
`git_state` and `copy_authorized`. Require integer version 1 excluding
boolean, literal true for `copy_authorized`, and exact keys at each I3-owned
object. Reject duplicate JSON keys, wrong types, invalid UTF-8, lone
surrogates, controls, nonfinite numbers and invalid enums. Human text is
nonblank, single-line, with no leading or trailing whitespace. IDs are
case-sensitive ASCII tokens matching `[A-Za-z0-9][A-Za-z0-9._-]*`. Paths
and native identities have their own rules. Do not normalize IDs or content.
Only explicitly permitted arrays may be empty. Throughout I3, full Git IDs
are lowercase SHA-1 and inventory digests are lowercase SHA-256.

`actor` has exact keys `id`, `role`, `overlap`, `risk`, `context`.
The role is one of `architect`, `implementer`, `verifier`,
`independent-reviewer`, `owner`, `investigator`. Risk is `Low`,
`Moderate` or `High`. Overlap, applicable context and risk rationale are
actor assertions. An independent-reviewer role claim requires external
confirmation of independence. Actor role and next gate confer no authority.

`observations` is an ordered array of exact objects with `kind`,
`statement` and `reference`. Kinds are `local`, `ci`, `independent`,
`injected`, `owner-native`, `owner-decision`, `limitation`, `other`.
A reference is an existing result/reference ID or null. Null identifies a
report without linked located evidence. `pending` is an ordered array of
human text and `next_gate` is human text. Both observations and pending can
be empty. An empty pending array renders "No pending items declared; verify
against assignment". Report required unavailable checks in pending with
reasons and do not represent them as successes. The assignment establishes
necessary checks. Free text cannot alter mechanical outcomes.

`git_state` has exact keys `branch`, `head`, `index`, `worktree`,
`publication_authority`, `publication_result`. These are human statements,
with branch and full HEAD matching the pinned branch/base for the v1
precommit interface. A mismatch BLOCKS. Keep authority and actual result
distinct. Use explicit, attributed observations to record actual commands
and outcomes and evidence consumed versus located or retained, with
references or explicit unavailable limitations where producer data
does not establish them. There is no mandatory standalone invocation file
for every ordinary observation.

### Selected producer results

`results` is ordered and may be empty. Every selected result is required
for assembly. An empty list renders "No producer results selected" and can
accompany an explicit preparation or incomplete state. Independent
assignment checking still determines whether all required evidence is
present. No suppression, incidental omitted work or optional selected PASS.

| Exact key | Value |
| --- | --- |
| `id` | Unique result ID. |
| `command` | `freeze`, `scope`, `validate`, `docs`, `test-inventory`, `diff` or `replay`. Report `status` as an observation with its invocation/result reference. |
| `directory` | Exact authorized output directory selecting its fixed `result.json`. |
| `verifier_tree` | Independently identified executable source tree for the producer, which may be an earlier accepted verifier. |
| `from_tree` | Null for nonendpoint commands. Independently selected verified base tree or validated prior review anchor for diff/replay. Destination is always the expected current candidate. |
| `inventory_inputs` | Exact object with `matrix`, `baseline_inventory`, `candidate_inventory` independently established digests for test-inventory, with the partial-evidence null allowance in I3.7. Null for other commands. |
| `legacy_patch_binding` | Null except for the exact legacy endpoint byte binding in I3.5. |
| `invocation` | Null or exact object with `id`, an opaque independently identified observation/invocation ID, and `reference`, a required file reference to attributable invocation evidence. |
| `transfer` | `upload`, `retain` or `on-request`. Names the result and fixed companion as a unit, with no recursive directory transfer. |
| `disclose_path` | Explicit literal boolean controlling exact path disclosure in transferable text. |

Reject duplicate selected result directories and identical result paths as
well as the aliases in I3.3. Multiple distinct observations of an operation
are allowed. Compare verdicts and check command, identity, endpoint and
input expectations for consistency within the same explicitly identified
invocation ID. Inconsistency BLOCKS. Distinct or unknown IDs do not establish
identical conditions. When an actor or receiver finds an unexplained
contradiction, report it and stop for investigation. Do not select latest by
label, time or path, or suppress a failure. Invocation selection is an actor
assertion, without authentication by the assembler. Report live
`validate --live`, remote, CI, `status` and publication as attributed
observations with explicit invocation/result references. An offline PASS and
later live FAIL can both remain visible as distinct observations. Producer
identity comes from explicitly authorized material. Expected inventory digests
may come from deterministic hashing of the intended recordings and must
be independent of the selected result's editable companion. The assembler
does not reread or execute recordings.

### Generic references and prior review

`references` is ordered and may be empty. Each has exact keys `id`, `path`,
`kind`, `required`, `transfer`, `disclose_path`. The path is an exact
authorized absolute path. Kind is `file` or `directory`. Required and
disclose_path are literal booleans. Transfer uses the result selector
values. Result and reference IDs share one globally unique namespace.
Reject duplicate generic absolute paths and aliases. Directory references
cannot be marked upload. An unavailable upload always BLOCKS. Optional
missing alternatives are labeled unavailable and cannot support a required
claim. Generic references can identify review reports, raw logs, recorded
status, a verified patch or retained reconstruction without reading their
contents. The human supplier attributes their association and scope except
where an explicit mechanical rule checks them.

`review` has exact keys `anchor`, `delta`, `observations`. Initial
handoffs have null anchor and delta and assert no prior coverage. Otherwise,
anchor has exact keys `tree` (full independently supplied prior-reviewed
candidate, distinct from the current candidate), `mission`,
`specification` (exact I1 path/revision object), `assignment_ref`
(required file reference to the independently authorized prior assignment),
`snapshot` (required prior-snapshot directory reference), `record`
(required file reference to the actual independent review), and
`findings` (ordered array of exact objects with `id`, `severity`,
`status`, `statement`). Finding IDs are unique within the anchor.
Severity and statement are human text and status is `open`, `closed`,
`deferred` or `rejected`. An empty findings array is an actor declaration.

Validate the prior descriptor with I1 rules and compare its mission and
specification with the independently supplied anchor values. Validate the
prior snapshot once and verify prior scope against that descriptor and its
own retained assignment, requiring I1 descriptor equality. Match the
anchor tree to the retained snapshot's declared and validated candidate
tree. Being a selectable base endpoint is insufficient. Current and prior
must share the exact configured origin, branch, object format, and pinned
baseline commit/tree. They may differ in mission, specification revision,
allowed or required scope and remote requirements. Do not relabel or
re-scope prior material to the current assignment. Use manual handoff for a
different base. Keep the prior ledger unchanged, including open findings
when outputs fail or block. Anchor acceptance and review record contents
remain human determinations. The receiver checks the actual record,
applicability and ledger. A missing required review record or incompatible
anchor BLOCKS.

Review observations are an ordered, possibly empty array of exact
`finding_id`, `statement`, `reference` objects. Finding ID is a valid
ID. Reference is an existing result/reference ID or null. They can report
correction evidence, newly identified findings or decisions without changing
the carried ledger. Actual dispositions stay attributable to the independent
reviewer or owner and their canonical records. No automatic closure,
deferral, merge or review-chain PASS. An initial handoff may report new
findings. Corrections require explicit prior identities and the typed
selector in I3.5.

## I3.5 Correction linkage and patch bytes

When the anchor is present, `review.delta` is exactly
`{result_id, patch_ref}`. The first ID selects a bound diff or replay
PASS with `I1-REPLAY` PASS. Its independently selected source and recorded
`from_tree` equal the validated prior candidate. Its recorded `to_tree`
and `candidate_tree` equal the validated current candidate. The second ID
selects a required generic file reference. Only this selector can establish
correction linkage. Cumulative reconstruction remains accessible from the
validated current base and candidate. A generated cumulative patch is
optional unless required by assignment.

For the selected successful delta, require diff common evidence exactly `["candidate.patch"]`.
The explicit patch reference must equal the selected output directory plus
that filename. For successful replay require common evidence consisting
of one absolute path matching the authorized explicit patch spelling.
Validate the spelling before normalization. Do not relocate a replay path
or access an arbitrary producer-supplied path.

New successful diff and replay results retain schema v1 and add
`patch_blob`, the full SHA-1 Git blob ID of the exact buffer already
applied by strict scratch replay. Compute it from that same buffer using
Git's `blob <decimal byte length>\0` framing followed by the bytes, or
equivalent Git plumbing without live writes. For diff, the emitted
`candidate.patch` has exactly those bytes. An empty buffer may pass only
for identical endpoint trees under I1.5. Use no second application,
reread of a changed input, extra persistent store or independent archive.
Emit the field only upon completed PASS, before the final seal. Failure or
interruption cannot produce a successful result. Preserve other result
fields, checks, exits, strict replay and first-error behavior. Existing
retained records are preserved. Check actual consumers with exact key-set
requirements and preserve compatibility with existing common-projection readers.

For legacy endpoint evidence, a nonnull `legacy_patch_binding` has the
exact keys `record_ref`, `source_kind`, `actor`, `command`, `from_tree`,
`to_tree`, `patch_blob`. The required file reference selects an authorized
production-time or independent evidence record binding the exact selected
producer operation/invocation, endpoints and applied bytes. Source kind
is `production` or `independent`, actor is nonblank attribution, command
is diff or replay and the endpoint and blob IDs are full Git IDs. The
supplier inspects the record, confirms its association with the exact
selected result and records the consumed scope in an attributed observation.
The assembler checks safe location, typed tuple and equality to the
selected operation and endpoints. Interpreting arbitrary historic reports
and authenticating attribution are outside its scope. A currently located
patch's hash alone cannot supply the independent expected identity.
A producer `patch_blob` requires null legacy binding. Reject conflicting
selection. A legacy PASS may bind its common projection away from byte
linkage with an explicit limitation. Absent independent byte identity,
preserve its attributed outcome and block correction linkage. A separately
authorized replay on that exact patch may establish fresh evidence through
the successful field or independently recorded applied bytes. The assembler
never runs that replay.

Read the selected authorized delta once with no-follow regular-file safety.
Hash its actual bytes and compare with the producer field or the explicit
legacy expected ID. Record expected and observed IDs, their source, selector
and linkage outcome as specified in I3.8. Mismatch or unavailability
BLOCKS linkage and preserves the independent recorded producer outcome.
Byte equality and the bound endpoint record establish only the limited
linkage. There is no reapplication, generation or discovery of a latest patch.

## I3.6 Accepted producer profiles and partial evidence

Strictly decode recognized schema-v1 JSON, rejecting malformed JSON,
duplicate keys, wrong consumed types, invalid IDs and invalid Unicode. Use
the accepted common result rather than the I3 human-text grammar. Require
`schema_version` (integer 1 excluding boolean), `derived` (literal true),
`command` and `mission` (string or null), `verifier` (object or null),
`baseline` (exact commit/tree pair of full Git IDs or null),
`candidate_tree` (full Git ID or null), `checks` (array),
`mechanical_outcome` (PASS, FAIL or BLOCKED), and `evidence` and
`limitations` (string arrays). Known producer additions outside the
consumed projection remain opaque, including freeze changes, inventory
and ignore boundary and scope/validate changes. Consume endpoint keys and
`patch_blob` only as specified. Do not infer other versions or operations.

The verifier object has exact keys `version` (string), `schema_version`
(integer 1 excluding boolean), `source_tree` (full Git ID), `source_paths`
(string array exactly `["tools/verification/verify.py"]`),
`source_head` (full Git ID or null), `git` and `python` (strings). Checks
have exact keys `id`, `outcome`, `reason`, `evidence`, with unique
recognized IDs, the five accepted outcomes in I2.9, nonempty string reasons
and string-array evidence. Safely escape preserved data in private output.
Producer text and paths are recorded data. Do not follow or execute them,
treat them as instructions or reinterpret them as human decisions.

Binding requires the selected command, current assignment mission,
independently verified pinned baseline commit/tree and candidate, and the
independently expected producer source tree. `bound` describes common
identity and the consumed projection. Exact producer assignment revision,
invocation mode, execution truth and present live state require separate
evidence. Exact producer assignment or invocation claims require attributable
invocation evidence or explicit validated snapshot association with
qualified provenance. Compare a scope/validate snapshot path to the
explicit authorized current snapshot when claiming that association.
For a freeze association the selected output must be the explicit authorized
current snapshot. Lexical path and common identity alone do not establish
exact descriptor provenance.

### I1 common result profiles

A PASS requires exactly the listed PASS checks and `I1-REMOTE` with
NOT RUN. The required check set has no new order constraint. I1 check
evidence arrays are empty.

| Command | Required PASS IDs | Common evidence on PASS |
| --- | --- | --- |
| freeze | I1-INPUT, I1-SCOPE, I1-STABILITY, I1-OPERATION | `assignment.json`, `snapshot.json`, `objects.git`, in canonical order |
| scope | I1-INPUT, I1-RETAINED, I1-OPERATION | One explicit snapshot path |
| validate | I1-INPUT, I1-RETAINED, I1-OPERATION | One explicit snapshot path |
| diff | I1-INPUT, I1-REPLAY, I1-OPERATION | `candidate.patch` |
| replay | I1-INPUT, I1-REPLAY, I1-OPERATION | One absolute recorded patch input |

Endpoint PASS requires full recorded `from_tree` and `to_tree`,
matching the independently selected source and current destination.
`candidate_tree` equals the destination and is never null for endpoint
PASS. `I1-OPERATION` must agree with the finalized overall outcome.
A PASS cannot coexist with a FAIL or BLOCKED check.

Accept legitimate non-PASS common forms with nullable identity, absent
endpoint keys before establishment and subsets of recognized check IDs.
Present endpoint keys are full IDs or null. Check present consumed values
and reject unknown or repeated checks, impossible contradictions and
inconsistent final records, including missing or disagreeing
`I1-OPERATION`. Missing or mismatched required identities result in
unbound evidence. The PASS-only check and evidence profile does not apply
to partial results. Preserve actual I1 first-error semantics, including
optional NOT RUN and authorized N/A. Do not re-reduce partial checks or
replay producer-specific semantics.

A missing final `result.json` leaves completion unavailable even when
stdout, `result.pending` or other siblings exist. An invalid record
contributes an error without a trusted projection. Continue independent
safely readable records. Retain safely recognized non-PASS claims and
definitive failures with attribution and explicit unbound limitations
when identity, completion or consistency is unavailable. Unbound or
malformed evidence cannot yield assembly PASS.

## I3.7 Bounded I2 companion projection

Require the exact ordered six docs or seven inventory check IDs of I2.9
and the fixed sibling `documentation.json` or `test-inventory.json`.
Common/check references must agree with that sibling. Each check cites
the companion name. Common evidence includes the authorized snapshot
path when established by the producer. Embedded paths remain data.
This projection verifies consumed fields only. The producer continues to
own the actual grammar, inventory validation, reducers, output schemas
and detailed comparison semantics.

Companions have these exact keys and top-level types:

| Scope | Keys and types |
| --- | --- |
| Shared | `schema_version` (integer 1 excluding boolean), `command`, `mission`, `baseline`, `candidate_tree`, `expected_tree` (I2.9 header/identity types), `complete` (literal boolean), `issues` (array) |
| Docs | `unicode_version` (string), `paths`, `anchors`, `links`, `whitespace` (arrays), `counts` (object) |
| Inventory | `inputs` (object), `configurations`, `commands`, `targets`, `comparisons`, `differences` (arrays), `counts` (object) |

Docs counts have exact keys `markdown_paths`, `scanned_paths`,
`added_lines_checked`, `local_links`, `external_links`,
`fragment_links`, `anchors`, `whitespace_violations`. Inventory counts
have exact keys `baseline_tests`, `candidate_tests`, `lost`, `added`,
`compared_targets`, `expected_targets`. All count values are nonnegative
integers excluding booleans. These checks do not rederive counts or scan
coverage. Inputs has exact keys `matrix`, `baseline_inventory` and
`candidate_inventory`, each an inventory digest or null in a partial
result. Apart from the required issue and execution projections, do not
validate detailed array items or claim full payload integrity.

### Identity, digests and completeness

Bound PASS or FAIL requires complete=true, established matching common
and companion identities, expected_tree equal to the independently
supplied candidate, required outcomes consistent with the accepted reducer,
and, for inventory, all digests populated and equal to the independently
expected selector digests. Bound BLOCKED requires complete=false,
established matching identities and consistent consumed categories.
Null required identities, absence of the companion, inconsistent
complete flag, mismatched populated identity or digest and invalid
consumed shape prevent binding.

For BLOCKED inventory compare each populated digest independently. A null
actual digest can represent an unavailable input when its corresponding
unreadable-input issue is present. That issue is BLOCKED with reason
"Required input unreadable or unsafe", null source/target/configuration
context, and the matching category and endpoint below.

| Input | Check | Endpoint |
| --- | --- | --- |
| matrix | I2-TEST-MATRIX | null |
| baseline_inventory | I2-TEST-BASELINE | baseline |
| candidate_inventory | I2-TEST-CANDIDATE | candidate |

Null is unavailability and leaves the identity projection unbound. An
expected digest may also be null only for an intended unavailable input
in partial evidence. A populated actual digest without an independently
established expected digest is unbound. Keep readable attributed outcomes
in all these cases. No raw inventory input is read by the assembler.

### Checks, issues and reduction

- `I2-IDENTITY` permits PASS, FAIL and BLOCKED. Complete bound PASS/FAIL
  requires it to be PASS.
- `I2-DOC-SCAN`, `I2-DOC-WHITESPACE`, `I2-DOC-TARGETS` and
  `I2-DOC-ANCHORS` permit PASS, FAIL, BLOCKED and N/A only where accepted
  I2.9 semantics permit them. Unsupported scan is BLOCKED and there is no
  definitive grammar FAIL. Do not rederive zero coverage.
- `I2-DOC-EXTERNAL` is always NOT RUN. Each issue in this category must
  be exactly NOT RUN. Zero issues are permitted. Any other outcome in
  this category is inconsistent. Do not rederive external-link coverage.
- Inventory matrix, baseline, candidate, listing and preservation permit
  PASS, FAIL and BLOCKED per I2.9. Execution additionally permits N/A
  under the applicability rules below. Required recorded NOT RUN items
  induce BLOCKED categories.

Each issue has exact keys `check_id`, `outcome`, `reason`, `path`,
`line`, `column`, `configuration`, `target`, `endpoint`. The ID is for
this command. Allowed issue outcomes are FAIL, BLOCKED, NOT RUN and
NOT APPLICABLE, subject to category rules. Reason is a nonempty string.
Path is a supported candidate-relative path or null, line and column are
positive integers excluding booleans or null, configuration and target
are accepted I2 identifiers or null, and endpoint is baseline, candidate
or null. Apply accepted context rules. Docs issues have no inventory
context. Inventory issues have no source path or coordinates. Dependency
or precondition issues can have null context.

Retain counts by outcome and category and the original companion reference.
Malformed issues prevent binding. Preserve independently readable valid
issues' attributed counts and mark partial status when appropriate. Any
structurally readable definitive FAIL anywhere contradicts producer overall
PASS before binding, even with an excluded category, mixed outcomes or
another malformed issue. Keep that FAIL and its counts even if the
category/outcome pairing is invalid. Retain the original reason privately
and render a safe summary. Structurally unreadable rows yield malformed
evidence, with no inferred findings. A contradiction gives unbound
projection and required assembly BLOCKED while preserving the recorded
outcome as an attributed claim. Counts alone do not establish completeness.

Required BLOCKED or NOT RUN items imply a blocked category. BLOCKED
issues imply overall BLOCKED. Dependency failure may block a category
without a direct issue. A definitive FAIL cannot be hidden by PASS or N/A
and remains visible in a blocked category. Deliberate external NOT RUN
alone is nonblocking. Listing-only N/A issues may coexist with execution
PASS, FAIL or BLOCKED for mixed configurations. Complete bound PASS/FAIL
must agree with the accepted required-check reducer. Preserve recorded
BLOCKED and all independently readable definitive failures. A failed
consistency check leaves the projection unbound with attributable counts
and results. Do not reclassify producer verdicts or rerun I2 checks.

### Listing-only execution applicability

Inspect the narrow configuration and execution projection for every
selected inventory companion, including partial/BLOCKED evidence without
any N/A claim. Use a known nonempty set of unique validated configuration
IDs to establish applicability. Validate listing_only_reason as a
nonnull accepted reason for listing-only or null otherwise. The reason
is nonblank without control or surrogate characters. Preserve its bytes
and legitimate surrounding whitespace. If the matrix or configuration
identity is missing or malformed, leave affected binding unestablished,
retain readable failures and blockers and do not infer applicability.

Whenever a readable execution row belongs to a validated known
listing-only configuration, require the keys `argv`, `state` and
`exit_code` with literal JSON null in each. Apply this at both endpoints
regardless of row/overall outcome, completeness or other issues,
including partial BLOCKED rows. Any missing or nonnull field, including
false, zero or empty data, is inconsistent/unbound. A valid partial
BLOCKED row keeps its actual reason, which may differ from the
listing-only reason. Do not manufacture a corresponding N/A issue.

For a claimed execution N/A and for complete ordinary inventory even
without N/A claims, require exactly one execution row for every known
configuration at each endpoint, with valid endpoint, configuration, kind,
outcome and reason. Each N/A row must be listing-only with verbatim
reason equality to the declared reason and exactly one matching
`I2-TEST-EXECUTION` N/A issue for that endpoint, configuration and reason,
with null target and null source path and coordinates. Every execution N/A
issue must correspond to such a row. Duplicates, unknown IDs, unmatched or
contradictory rows and issues prevent binding. Complete bound evidence
requires qualifying N/A execution rows at both endpoints for every
listing-only configuration. Required execution configurations cannot
qualify as N/A. For a complete known matrix, the execution category is
NOT APPLICABLE if and only if every endpoint execution row qualifies.
A recorded execution PASS when all endpoint execution rows qualify is
contradictory and leaves the projection unbound. Partial missing or
incomplete matrix cannot establish N/A. Preserve readable non-PASS and
partial counts.
Inspect only presence and nullability of the three fields in this
projection. Do not interpret other argv/state/exit values, validate
detailed target bodies, execute commands or repeat the full I2 validator.

## I3.8 Output, outcome and transfer contract

Use the existing I1 common result schema and exit conventions. In a fresh
safe output create private `handoff.json` and `handoff.txt` before writing
final `result.json` atomically and exclusively. Seal only after both
outputs are written. Preserve completed failure evidence where possible.
Atomic exclusive publication of the verified final result establishes
completion. Before this boundary, interruption or required write or
publication failure leaves no usable final seal and cannot report success.
An unsafe destination yields exit 2 with no output directory. Unavailable
notification preserves the required mechanical exit status.

Establish that the exact intended result was successfully published within
the held, verified output directory. Final-path existence alone supplies
insufficient evidence. Account for interruption immediately before
publication and immediately after successful publication, including before
ordinary control flow can record success. If publication cannot be safely
established within the supported filesystem and interruption envelope,
escalate the ambiguity.

After established completion, ancillary interruption preserves the
committed outcome and exit status. Minimize fallible work after publication,
including pending-name cleanup, descriptor teardown, exception propagation
and reporting. Preserve the final seal against deletion or overwrite and
keep exception handling narrowly scoped. Required precommit validation,
writes and confinement still apply.
The supported envelope retains its existing limits for arbitrary forced
termination, power loss and adversarial filesystem races.

Use exactly these checks in order:

| ID | Meaning |
| --- | --- |
| I3-IDENTITY | Establish the current frozen candidate, assignment, baseline, scope and verifier source identity. |
| I3-RECORD | Validate the descriptor, cross-references and explicit authority/pending boundaries. |
| I3-REFERENCES | Safely locate required references and disclose optional unavailability. |
| I3-ANCHOR | Check prior snapshot and correction linkage. N/A only for explicit null anchor. |
| I3-PRODUCERS | Check selected recorded outcomes and consumed projection consistency. N/A only for explicit empty selection. |

Any missing or unattempted required check becomes BLOCKED with a
dependency reason. Missing input cannot establish N/A. Under
`I3-PRODUCERS`, any required malformed, mismatched, incomplete,
unbound, missing or BLOCKED record yields BLOCKED. Otherwise a bound
recorded FAIL yields FAIL, and a nonempty selection of valid PASS
records yields PASS. Preserve all independent FAIL observations alongside
BLOCKED. An invalid descriptor prevents completion. Scope FAIL remains
a mechanical FAIL unless a dependent required category is unresolved,
which gives overall BLOCKED. Exit 2 for a required BLOCKED, NOT RUN
or missing check, otherwise exit 1 for any FAIL, otherwise exit 0 for
PASS or justified N/A. Exit 0 establishes successful assembly and no
non-PASS in selected required producer records. Mission completeness,
independent review, owner approval and checks outside selected evidence
have their own gates and remain visible when pending.

### Structured private output

`handoff.json` v1 has exactly these root keys:

| Keys | Values |
| --- | --- |
| `schema_version`, `command`, `derived` | Integer 1, `handoff`, literal true. |
| `mission`, `specification`, `repository`, `baseline` | Validated assignment mission and exact I1 specification/repository objects, and established commit/tree pair. |
| `candidate_tree`, `expected_tree`, `changed_paths` | Verified tree, syntactically valid supplied tree and actual complete I1-style path/mode/blob/classification inventory, respectively. Each is null if unestablished. Never fabricate an empty inventory. |
| `actor`, `review`, `observations`, `pending`, `next_gate`, `git_state` | Exact validated descriptor values, attributed to the actor. Use null for unavailable objects, text or arrays when the descriptor is invalid. Keep the review ledger unchanged and use common checks for mechanical anchor binding. |
| `results`, `references` | Ordered arrays specified below. Use null where unavailable because the whole descriptor is invalid, with failure reasons in the checks. |
| `verifier`, `local_result`, `copy_authorized`, `delta_binding` | Actual common assembler verifier or null, own absolute `result.json` reference or null when unavailable, descriptor transfer authorization when established, and typed linkage projection below. |
| `checks`, `mechanical_outcome`, `complete`, `limitations` | Same checks and outcome as common result. Complete means all required assembly categories are determined, including definitive FAIL, and is false for BLOCKED or incomplete evidence. |

Limitations cover recorded versus executed outcomes, located versus
inspected files, unvalidated detailed payload, applicability and mission
completeness, offline versus live evidence, human authority and publication
identity. Do not use raw candidate tree identity to stand for staged or
published identity.

Every result output row has exactly all ten selector keys defined in I3.4
and the following additional keys:

| Exact key | Value |
| --- | --- |
| `binding` | `bound` or `unbound`. Invalid rows cannot masquerade as bound. |
| `recorded_outcome` | Recognized producer outcome or null, never inferred from a file name. |
| `checks` | Validated producer common checks or null. Preserve safely readable original reasons and check evidence privately. |
| `issue_counts` | Exact aggregate map of the five outcome spellings to nonnegative counts from the consumed issues, or null when non-I2 or unavailable. |
| `issue_counts_by_check` | Map of recognized check IDs to exact five-outcome counts, or null when unavailable. |
| `issue_counts_partial` | Boolean, or null when there is no I2 projection. |
| `companion` | Private exact fixed companion sibling path, or null. |
| `patch_blob` | Recorded producer blob field, or null. |
| `reason` | Nonempty explanation of projection/binding. |

Retain references to original companion reasons privately. Do not copy
raw companion arrays. Every reference output row has the exact descriptor
reference keys plus `availability` (`located`, `unavailable`, `unsafe`)
and a nonempty `reason`. Availability gives safe existence/type only.
An unavailable required reference or upload is BLOCKED.

`delta_binding` is null for initial handoffs or when an invalid
descriptor leaves no selector established. Its exact keys otherwise are
`result_id`, `patch_ref`, `expected_blob`, `observed_blob`, `source`,
`outcome`, `reason`. The first two IDs preserve the selector. Blob IDs
are full Git IDs or null where unestablished, source is `producer`,
`legacy` or null, outcome is PASS or BLOCKED, and reason is nonempty.

Use stable I1 JSON serialization. Sort changed paths and issue keys
deterministically. Retain input order of human records and results and
fixed assembler check order. No implicit timestamps, latest-path lookup
or secret discovery. Keep diagnostics concise and safely escaped without
disclosing unrelated contents.

### Transferable plain text

`copy_authorized` must explicitly authorize the intended recipient to
receive human text, including findings, observations and gates, and
repo-relative assignment and candidate metadata. Authorization does not
include producer diagnostics, private paths or file contents. Use concise
transfer-safe human statements and stable references in place of private
paths, filenames and raw data. Render attributed human statements as
supplied, without silently sanitizing or inventing findings. The tool does
not interpret text as instructions or detect every secret in deliberately
approved content. Recipient-specific authorization applies.

Render only from structured output as UTF-8 plain text with LF in this
fixed order:

1. Mission, specification, actor, risk and applicable context.
2. Baseline, candidate and scope, with path names and change types. Modes
   and blobs stay in JSON.
3. Actual assembler checks.
4. Recorded producer outcomes and safe reasons for non-PASS.
5. Review anchor, ledger and correction observations.
6. Human observations, pending work and limitations.
7. Final reported Git state and next authorized gate.
8. Transfer instructions.

Include full public identities and exact approved repo-relative path names.
Include the verifier identity and a safe local-result label. Absolute
private paths require explicit disclosure authority. Selector
`disclose_path` true permits disclosure of its exact path to that
recipient. False uses only a stable ID and safe role label, with the
private JSON mapping available to the owner. An upload may use that stable
ID without disclosing its path. Authorization to disclose a path is
separate from authorization to upload. Fixed public artifact names can
appear without private parents.

Use fixed safe labels, check IDs, outcomes, category counts and reference
IDs for mechanical explanations. Do not render arbitrary producer or
exception details, raw logs or command arguments, full patches, test
identity lists, all Markdown link rows, private paths, private filenames
or raw data. Keep all recorded FAIL/BLOCKED checks, readable failure
counts even when unbound, unresolved findings and pending gates visible.
Use an explicit unavailable marker for unknown fields. Collapse empty
categories where unambiguous. Attribute human statements and mark the
text as derived and non-executable. It confers neither assignment authority
nor review or acceptance. When the descriptor is invalid or copy
authorization is missing, the output cannot provide usable transferable
text. If private failure output can safely be created, write an explicit
unavailable text and a non-PASS seal.

Use direct authorized access first and these transfer actions:

- **COPY** the generated transferable text.
- **UPLOAD** only explicit authorized file selections. A producer row
  covers its result and named I2 companion, and the typed patch transfers
  only through its generic file reference. A directory reference cannot
  be uploaded. Identify unavailable uploads as blockers. State explicitly
  when no upload is required.
- **RETAIN LOCALLY** current snapshot, prior snapshot if applicable,
  reconstruction material, the input descriptor and selected retain rows.
  Snapshot transfer requires separate specific owner authorization.
- **AVAILABLE ON REQUEST** selected on-request rows. Reviewers can request
  the minimum additional exact evidence needed.

Keep all selected transfer actions visible. Identify every missing required
reference individually as unavailable, including retain and on-request
entries, even when the aggregate check is BLOCKED. Use its safe reference
ID and role label unless exact path disclosure is explicitly authorized.

Distinguish consumption from location and retention. A located reference
alone does not warrant transfer. No automatic transmission, deletion,
relocation or overwrite. Manual handoffs use the same transfer discipline
without duplicate transfer prose.

## I3.9 Permanent operational policy integration

I3-B integrates these semantic amendments under the separately
authorized paths in I3.1. Review final wording and
placement independently. Preserve all other WORKFLOW, AGENTS and
historical obligations, including exact pushed-SHA review, matching CI,
owner-native checks where applicable, owner acceptance and separate
publication authority.

### Identifiable candidates and incremental review in WORKFLOW

Replace the first paragraph under Identifiable candidates and incremental
review with the following policy:

> Use a full commit SHA or a frozen uncommitted snapshot bound to a pinned
> full baseline commit, reproducible exact Git tree identity, complete
> changed-path inventory including untracked additions, and locally retained
> reconstruction material sufficient to reproduce that tree. Use the
> independently supplied expected tree and the supported raw-byte, path and
> mode contract. A mutable branch, descriptive label or editable snapshot
> metadata alone is insufficient. DR-W02 P01 and section 5 supersede only
> the routine patch/content hash requirement in DR-W01 section 6 and the
> former paragraph here. Historical evidence and explicit mission-specific
> integrity requirements remain binding. Separate tested code/build inputs
> from later documentation/evidence and publication revisions.

In the corrections paragraph, require accessible prior-reviewed-to-new
delta, affected context and approved-baseline-to-new cumulative
reconstruction. Prefer direct authorized repository or local access.
Transfer only the minimum the receiver needs when that access is
unavailable. Retain cumulative material locally and make it available
when the receiver needs it. Preserve stable findings, applicable
regressions, traceable coverage and the conditions for review expansion.
A change that invalidates the existing review basis requires expanded
review of affected scope. Mechanical checks cannot establish semantic
coverage. Preserve exact publication-review obligations.

### Assignments, sessions, evidence and handoffs in WORKFLOW

Apply P02 through P05. Load applicable canonical context and identify
missing access explicitly. Prefer, in order, direct repository access,
direct local access, compact summaries, focused patches, individual
files and, exceptionally, complete archives. Let the receiver determine
additional evidence needed. Every assignment identifies authority,
mission, approved specification, baseline, scope, required checks,
exclusions, stopping gate and publication restrictions. The descriptor
and generated report remain derived and confer no authority.

At useful transitions give role- and assignment-driven advice on
continuing or using a fresh session and suitable reasoning effort when
it helps. Prefer fresh sessions for distinct missions or checkpoints and
where independence is needed. Focused corrections may retain context
when prior coverage is traceable. Before resetting, make decisions,
identities, unresolved findings and evidence anchors durably accessible.
Provide one self-contained continuation referencing accessible canonical
material without reliance on prior conversations. Keep independence and
explicit assignment requirements. Do not impose automatic or
message-count resets, provider-specific rules or reduced mandatory
reasoning and verification for token savings.

Every inter-agent assignment and handoff identifies COPY, UPLOAD, RETAIN
LOCALLY and AVAILABLE ON REQUEST. Collapse empty categories when actions
remain unambiguous and state explicitly when no upload is required.
Provide one self-contained transfer unit whenever practical if necessary
specifications are inaccessible. Prefer deterministic toolkit results to
repeated manual inventories, hashes or logs. Record actual actors,
commands, outcomes, capability limitations and evidence consumed
separately from evidence merely located or retained, where producer
records do not establish them. Distinguish actual Git and publication
results from authorization. Preserve the manual handoff alternative.
Derived assembly supplies mechanical records and attributed statements
without semantic review, acceptance, authority, finding dismissal or
publication. Prohibit automatic transfer or deletion of historical
reconstruction material.

Only after exact I3-A acceptance, update WORKFLOW's Automation boundary
to route to the ratified DR-W02 contract and toolkit and clarify that
DR-W01's prerequisite is satisfied for the approved toolkit scope.
Preserve the ban on unauthorized execution, orchestration, publication
and acceptance.

### Bootstrap, navigation and closeout boundaries

Add a short AGENTS bootstrap pointer to DR-W02 and applicable WORKFLOW
context, transfer and identity provisions. Add or update INDEX navigation
for the effective I3 contract, toolkit and operational WORKFLOW. The
independent-review profile must route to the prior review anchor, focused
delta and locally accessible cumulative reconstruction. Avoid implying
universal upload. Keep DR-W01 discoverable as a historical record.
Preserve canonical homes of policies.

Do not rewrite DR-W01 section 6, historical acceptance records,
ARCHITECTURE, INVARIANTS, application/runtime, CI, the Rust verification
skill, private material or paused work. STATUS and specification closeout
updates require separate authorization and exact ratification, review
and accepted executable identities. I2-B-F reconciliation follows
I3.1 and leaves the historical observation intact. I3-B does not
establish final DR-W02 acceptance or portability. Within the I3-A
README scope document actual accepted commands and limitations,
including correction of the stale test-inventory deferral.

## I3.10 Required verification and later gates

I3-A must run the complete accepted and new standard-library regression
suite and all nine CLI help paths. Add a distinct I3 help test. The
existing help tests cover individual commands and require no changes.
Verify the exact 19-key private result-row set, including all ten I3.4
selector keys and all nine I3.8 projection keys.
Use actual producer-to-handoff synthetic integration, independent
negative fixtures and expectations, direct Git reconstruction, scoped
whitespace, complete authorized scope, full candidate-wide docs and
nonmutation checks. Include real, correct and failed/incomplete producer
forms. Report unsupported cases and unavailable or unexercised
capabilities honestly. A modified verifier cannot be the sole proof of
its correctness. Independent source review must inspect actual outputs,
the integrated create/write/seal path and the narrow changed I1 code,
and check producer compatibility including strict old readers. Minimum
Git/Python toolchain compatibility remains unestablished until verified.
Cargo and native desktop checks are outside this tooling and
documentation scope unless a stronger applicable obligation requires them.

### Base fixture obligations

| ID | Coverage |
| --- | --- |
| I3-T01 | Initial assembly with exact frozen identity and changed paths against a direct Git oracle, deterministic bytes for identical inputs and recorded outcomes distinct from human claims. |
| I3-T02 | Prior-reviewed anchor with open finding, compatible selected delta, local cumulative reconstruction, no implicit closure, coverage, acceptance or unnecessary upload. |
| I3-T03 | Wrong mission, base, tree, endpoint, verifier revision, input binding, stale label and incompatible anchor, with visible unbound failures and no false PASS. |
| I3-T04 | Missing/invalid result, duplicate IDs/keys, invalid enums/types/paths, companion absence, bad check inventory, contradictions, incomplete seal and optional missing references. |
| I3-T05 | Actual positive and legitimate non-PASS forms from each machine-ingested command, mixed I2 FAIL/BLOCKED, listing-only, external NOT RUN and invalid required evidence without outcome upgrades. |
| I3-T06 | Empty selection and explicit pending work, required producer failure, unavailable required evidence and human approval assertions unable to alter outcomes. |
| I3-T07 | Unsafe symlink ancestor/leaf paths, evidence/output overlap, bare Git metadata, output collision, interruption and write failure, with no false final completion. |
| I3-T08 | Independent before/after checks of input and live index/worktree/refs/object/config nonmutation, with no traversal, arbitrary execution, network, patch application during assembly or automatic upload. |
| I3-T09 | All transfer actions, explicit no uploads, missing required upload, compact text with full exact identities and findings, no raw logs or huge lists. |
| I3-T10 | Separate fresh process with an actual authorized correction/review record and explicit inputs. Demonstrate local reproduction without prior conversations and disclose limits. DR-W02-F remains separate. |

### Additional finding-driven fixture obligations

- **F01**. Compare new diff and replay applied-buffer IDs to a direct Git
  oracle. Exercise an empty identical-tree patch, swapped bytes at the
  expected path, unrelated adjacent patch, relocated replay input, wrong
  direction/endpoint, invalid selector or legacy association, and missing
  legacy expected identity. Verify no rerun or extra writes during
  assembly.
- **F02**. Exercise all actual accepted I1 PASS profiles and finalized
  partial failures with absent endpoints and null identity, missing,
  duplicate or unknown checks, null destination, missing final result
  and mismatched I1-OPERATION. Keep offline PASS and later live FAIL
  distinct. A contradiction in the same invocation BLOCKS.
- **F03**. Exercise actual unreadable inventory and its populated other
  digests, wrong or missing independent expectations, missing required
  array, wrong counts shape, complete=true with BLOCKED, missing
  companion, partial identity, mixed FAIL/BLOCKED, dependency-only
  blocker and external NOT RUN. Cover ordinary, all-listing-only and mixed
  inventory, duplicate, contradictory or unmatched applicability issues
  and missing or duplicate execution rows. For complete all-listing-only
  evidence, require execution NOT APPLICABLE and reject a substituted
  execution PASS as unbound. For both endpoints cover valid known
  listing-only N/A rows and actual partial BLOCKED forms. For each
  of argv, state and exit_code independently omit it and set it nonnull,
  including a completed argv/state/zero-exit triple. Show that a valid
  blocker reason can differ from listing_only_reason without fabricated
  N/A, N/A reasons match verbatim, and partial unknown/malformed
  configuration identity cannot establish N/A. Preserve attributable
  partial counts and readable outcomes. Contradictory projections cannot
  bind. Use independent actual producer fixtures or probes for expected
  partial behavior and preserve all I2-B-F01 tests.
- **F04**. Validate distinct prior/current mission, specification and
  allowed scope with one pinned base, using the prior's own descriptor.
  Cover wrong retained descriptor, base selected as prior candidate,
  different base/origin and a retained open finding. Use a real
  authorized example or fresh synthetic equivalent with stated scope.
- **F05 preflight**. Preserve lexical, symlink and hard-link alias,
  missing optional and required reference, protected-path, collision
  and nonmutation fixtures. Include unsafe raw spellings, output inside
  each explicit input and reverse overlap, valid typed patch with one
  transfer action and malformed descriptor with unknown exclusions
  yielding no writes. Verify real no-follow descriptor ancestry,
  mountinfo decoding, parent-relative exclusive creation, final
  output confinement and seal interruption. Independently inject
  unavailable, malformed or changed topology before create, unknown
  nested mounts, stacked/hidden ambiguity and mountinfo/fd mount/device
  mismatch. Test direct root ancestry overlap and reverse overlap.
  Preflight refusals produce zero writes. Verify that every missing required
  retain or on-request reference appears individually as unavailable in
  transferable text by safe ID when path disclosure is false.
- **F05 routes**. Test disjoint sibling Route A and refusal for an
  alternate write-device bind presentation even outside inputs, a nested
  input mount, a different input mount and unsupported filesystem type.
  Test positive Route B topology with distinct uniquely presented tmpfs,
  shared or aliased input filesystem in the namespace-root ancestry and
  multiple nested inputs on other supported devices. Refuse a write-device
  alias anywhere, a nested write-device mount, scratch below an input,
  a same-device input, a missing optional ancestor on scratch, an opaque
  input/descendant filesystem and unavailable output capability. Verify
  evidence nonmutation, no second producer execution and no private
  diagnostic, path or retained filename in text without authorization.
  Distinguish injected topology from real observed route and host
  capability. Do not create mounts or seek privileges.
- **F06**. Test first use of direct access, manual alternative, actual
  actor, provenance and command statements, separate publication
  authority/results and policy traceability with preserved final gates.
- **F07**. Valid external NOT RUN, including zero issues, remains
  nonblocking. External FAIL under external NOT RUN and overall PASS
  blocks with the FAIL retained. Reject external BLOCKED and N/A.
  A readable definitive FAIL anywhere beside recorded PASS blocks even
  with malformed or excluded evidence. Keep legitimate mixed FAIL/BLOCKED
  visible. Test private original reasons and safe count rendering.

F05's design-level practical gate required evidence of at least one usable
route with actual representative inputs. It covered complete exclusions,
types, descriptor IDs, write-device presentation uniqueness, ancestry
and nested mounts, plus a focused no-follow capability probe where
authorized. When a managed environment supports neither route or denies the probe,
the design process reports the limitation and permits a minimal deterministic
read-only topology/identity check and optional separately authorized
scratch probe in the owner's terminal, or another already authorized
compatible route. A reviewer must assess resulting evidence and scope the
conclusion to the observed workflow, location and durability. Synthetic
feasibility or an owner assertion alone cannot close the gate. The
observed Route B evidence in I3.1 satisfied it at design level. Later
implementation still requires real descriptor observations and verification
of integrated creation, writes, confinement, sealing and failure paths.
A real bind-mount test is optional only with separately authorized existing
capability. Unsupported namespaces and untested cases must be reported.

### Independent review, acceptance and final validation

Independently verify consolidation fidelity and exact candidate identity
before any pinned I3-A assignment. Review effective design against the
ratified revisions, affected producer contracts and retained findings.
Reuse traceable prior coverage and preserve I2-B-F's separate prerequisite.
Independent I3-A review uses actual source and independent fixture
expectations, verifies producer integration, and preserves existing
accepted semantics and tests. I3-B requires scoped documentation checks,
full candidate-wide docs, independent consistency review, P01–P05
traceability, exact preservation of untouched files and technical and
owner gates. Keep accepted historical Markdown coverage and grammar.
Correct authorized new text or return consequential incompatibility to
design. Approval requires resolution of blocking ambiguity, compatibility
or false binding. No automatic finding closure or author approval.
When separately authorized to publish, retain exact pushed-SHA review,
matching CI, applicable owner-native checks, owner acceptance and normal
publication restrictions.

DR-W02-F must demonstrate the representative
documentation and Rust workflows, meaningful checks, incremental
correction without unnecessary cumulative upload, stale/invalid/incomplete
evidence detection, nonmutation, independent source review, practical
validation and owner acceptance required by Part A. The independent
fresh-session exercise uses only the exact repository candidate, explicit
assignment and identified authorized evidence. It must reconstruct
authority, identify the candidate, selectively discover context, carry an
unresolved finding, detect conflicts, and disclose unavailable tools or
evidence without relying on prior conversations. Use a different
provider/model or materially different access profile. Record actual
inputs, capabilities, consumed material, outcomes, limitations and
corrections. Rerun affected cases. The author cannot award this gate.

Measure reductions in bespoke scripts, repeated mechanical checks,
transfer count and bytes where available, cumulative material consumed
and context reconstruction. No numerical savings threshold or invented
token reduction. Preserve verification depth, owner authority and
publication restrictions. D3-C-I2 stays paused and technically unaccepted.

## DR-W02-F final validation and acceptance

**2026-11-29 — OWNER ACCEPTED.** DR-W02-F practical validation and the
effectiveness assessment are complete. The owner accepted the overall
independent PASS on the exact baseline below and separately authorized
preparation of this documentation candidate. That candidate awaits
separate authorization for focused independent closeout review.

| Acceptance anchor | Exact identity |
| --- | --- |
| Branch and baseline commit | `a01` at `3c247178798fa73381a672b051473ea9dceb64c2` |
| Baseline tree | `80a7f22b50d6010f0023034cdc64b3588a4fd247` |
| Governing specification at validation, SHA-256 | `355f05e1547f1f2bb1bd8bcc0d440f733a0c13c34d353ccce424ab8604849489` |
| Accepted verifier executable-only tree and blob | `a8a925821760cb104ff4cda65eabf8e989bc20c1`, `d054c95e777e6da452781a76d94bbe8a1aaca004` |
| Author practical validation, SHA-256 | `a961600b5f3fc07abd401ed15a6abb7e026b9c6c571264d8976888269b3b40ff` |
| Independent portability assessment, SHA-256 | `6035a1fdc3cbb73aa880533746bb341bcd4ae13b9a9e18877f4d5eeb91d9299c` |
| Overall independent PASS, 27,363 bytes, SHA-256 | `52b4ba44a9c5067c8d14583f1b9ea0cd436344086f9561b110e86fca00a9eaed` |
| Overall assessment authorization, SHA-256 | `b94d118cbf42cfe40ffb5d1bdc8fe535b1f8eaa76f3ea23d10950e314fb1a450` |
| Combined owner acceptance and separate preparation authorization, SHA-256 | `8b89c651280a652df9440f38493cfbe7069e20f37cd6cdbf9ff23e698e4345a2` |

The retained I3-B-F independent PASS, SHA-256
`f6f27b6f123bdae47738dd1f83de9fbb1bde2243421dd861e7f54b595d39adbe`,
applies to the exact F baseline tree. The owner subsequently approved
the local I3-B closeout commit. This resolves the pending-review wording
from that frozen checkpoint. The I3-A, I2 and I1 dispositions and review
limits remain historical. Earlier pending-validation wording describes
the corresponding historical checkpoints.

### Practical validation and independent portability

The author exercised representative documentation verification, including
a broken-anchor control, and selected a dependency-free Rust protocol test
harness. The positive inventory retained all ten baseline test identities
and added one. A separate equal-count case lost an exact identity and
failed preservation. Actual author build, list and run evidence supports
the baseline, add and loss cases, with 10, 11 and 10 tests passed
respectively. Inventory comparison and actual execution have separate
evidence. These are scoped fixture results with no production Rust change.

The exercises covered unauthorized paths, retained byte/path/mode changes,
live drift, label reuse, wrong incremental and cumulative reconstruction,
missing and malformed inputs, interruption and nonmutation. F-V observed
an early interruption without a successful completion seal. Deeper
completion-boundary cases and independent toolkit source coverage come
from the exact accepted I3-A R5 review, including the 114-test independent
PASS and the bounded owner Route B observations. The F assessment checked
verifier, tests and README preservation by mode and blob.

The separate cross-provider cold start reconstructed authority and scope
from the pinned inputs. Its initial semantic **FAIL** on synthetic tree
`03036e2a956af5a106341f17317c9504f72f50fc` opened
`DR-W02-F-I-F01` despite mechanical documentation success. Stage 1
rejected a stale reference and the alternate tree
`cc757782564d234ce43bd9c989df723180c4d6b4` (**FAIL**) and reported
unavailable required evidence (**BLOCKED**). The owner explicitly
authorized a bound replacement for that evidence. The reviewer independently
replayed and reviewed the focused 382-byte patch, Git blob
`ad539f0f54910ade9aac86b69ec6fcbdd38d581d`, closed the finding on
`5bdad09a3ec4344d2b27585912a8f82c1b39abfb`, and returned **PASS**.
The initial and challenge verdicts stand. The defect and challenges were
synthetic fixtures. The overall independent assessment reported no new
material findings or unresolved validation dependencies.

### Effectiveness and limits

- **Demonstrated.** The accepted verifier supported the documentation
  workflow without a bespoke verification script and supplied repeatable
  identity, scope, inventory and replay evidence. Traceable prior coverage
  avoided repeating historical suites. The focused correction used the
  exact initial anchor and affected context. Cumulative reconstruction
  stayed available and the reviewer generated it locally without a
  cumulative upload. Mechanical and semantic review remained distinct.
- **Observed costs.** F-V recorded 35 verifier invocations. Split file and
  shell access required verified scratch copies and additional retention
  checks. Output-route qualification, cold-start context reconstruction,
  handoffs and staged owner exchanges incurred work even with zero
  reported artifact uploads. The conditional Stage 2 grant combined
  prerequisite verification and permission for owner forwarding after
  those checks passed. Aggregate approval or effort savings were unmeasured.
- **Measurement.** The I3-A implementation and fault campaign recorded
  eight independent verdicts and five correction rounds. I3-B policy
  implementation and closeout each recorded one PASS and zero correction
  rounds with inherited source coverage. The checkpoints differ in scope,
  complexity and reused evidence. These counts support no causal savings
  estimate. Total effort per accepted checkpoint, aggregate transfer or
  reconstruction savings, and actual token savings remain unmeasured.
- **Operational lessons.** Joint preflight of authority, identity and
  actual access, prompt retention of exact grants, batching related
  findings and checking only the affected evidence can support future
  assignments within existing policy. Earlier route qualification and
  broader use of conditional authorization are opportunities whose
  aggregate effects remain untested.

External link availability, live remote state, matching CI, minimum tool
versions and new native desktop acceptance were outside this evidence.
Private originals and reconstruction material remain owner-controlled.
Publication, any later closeout commit and subsequent mission execution
require separate authority. D3-C-I2 remains paused and technically
unaccepted.

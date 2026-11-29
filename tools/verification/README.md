# Local verification toolkit — DR-W02 I1, I2 and I3-A

This standard-library Python CLI checks raw Git candidate identity, scope and patch
reconstruction, candidate documentation, and recorded test inventories. It can
also assemble a local evidence handoff. Results are derived evidence,
subordinate to the explicit assignment and [approved specification](../../docs/plans/DR-W02-SPECIFICATION.md).
It cannot grant semantic review, acceptance or publication authority.

Run from the repository root with Python 3.11+ and Git 2.43+ on Linux:

```text
python3 -B tools/verification/verify.py --help
python3 -B tools/verification/verify.py status --repo ROOT --assignment FILE --out NEW_DIR [--remote]
python3 -B tools/verification/verify.py freeze --repo ROOT --assignment FILE --label LABEL --out NEW_DIR
python3 -B tools/verification/verify.py scope --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --out NEW_DIR
python3 -B tools/verification/verify.py validate --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --out NEW_DIR [--live]
python3 -B tools/verification/verify.py diff --from DIR --from-tree FULL_TREE --to DIR --to-tree FULL_TREE --out NEW_DIR
python3 -B tools/verification/verify.py replay --from DIR --from-tree FULL_TREE --to DIR --to-tree FULL_TREE --patch FILE --out NEW_DIR
python3 -B tools/verification/verify.py docs --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --out NEW_DIR
python3 -B tools/verification/verify.py test-inventory --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --matrix FILE --baseline-inventory FILE --candidate-inventory FILE --out NEW_DIR
python3 -B tools/verification/verify.py handoff --repo ROOT --assignment FILE --snapshot DIR --tree FULL_TREE --record FILE --out NEW_DIR
```

Each subcommand has `--help`. Invoke the ordinary source file directly; symlink
entry points are rejected because they cannot identify the executed source as a link. There is no installation or network access except an
explicit `status --remote`. Tests use controlled injected remote outcomes; they do
not contact a live service. Only Python 3.14.10 / Git 2.56.1 on the current Linux
host have been exercised during this implementation. Minimum-version compatibility
is not established by version guards alone.

## Assignment descriptor

Create a JSON descriptor outside the repository from the authorized assignment.
It is an invocation description, not authority. All fields are mandatory; unknown
or duplicate keys and invalid types are rejected. Example with placeholder IDs:

```json
{
  "schema_version": 1,
  "mission": "EXAMPLE-I1",
  "specification": {"path": "docs/plans/example.md", "revision": "approved-revision"},
  "repository": {
    "origin_url": "https://github.com/OWNER/REPO.git",
    "branch": "example",
    "base_commit": "0000000000000000000000000000000000000000"
  },
  "allowed_changes": ["exact/path"],
  "required_changes": [],
  "remote_required": false
}
```

Paths are exact, case-sensitive repository-relative UTF-8 paths. No globs or
recursive directory permissions are supported. Every other path is protected.
Renames require separate authorization for deletion and addition. Required changes
must be allowed and actually differ from the baseline. The specification must be
an accessible ordinary file; the agent checks its approval/revision. The CLI does
not interpret prose authority. Origin URLs must match the configured spelling
exactly, including transport and suffix. Remote checking permits trusted SSH or
HTTPS only, rejects URL rewrites and never fetches or synchronizes.

## Operations and evidence

- `status` checks branch, pinned HEAD, origin, supported layout, live index equality
  to HEAD, raw contents/modes and full path inventory. Allowed worktree changes
  are valid. It retains a report, not a candidate store. A required remote check
  omitted or unavailable prevents PASS. An optional omitted remote is NOT RUN.
- `freeze` internally checks local prerequisites, reconstructs the pinned base,
  captures the full candidate, checks scope and repeats live enumeration before
  completion. Keep the checkout quiescent; capture is not an atomic filesystem
  snapshot. Freeze reports remote NOT RUN; retain separately authorized remote
  observations when the assignment requires them.
- `validate` reconstructs retained objects against an independently supplied full
  expected candidate tree, checks metadata and binds the baseline to the explicit
  source repository/assignment. `--live` also checks current branch/HEAD/index and
  candidate parity. Offline validation does not establish current worktree parity.
- `scope` recomputes the frozen change inventory from validated trees. It does not
  inspect mutable working-tree parity.
- `diff` validates both retained endpoints, emits `candidate.patch` and verifies it
  by strict cached Git application in scratch storage. Select the pinned base
  tree for a cumulative patch, or a prior reviewed tree for an incremental patch.
- `replay` checks an explicit supplied patch by the same strict application and
  full target-tree equality. Both operations require compatible pinned base and
  repository metadata. Empty patches pass only for identical endpoint trees.
  Endpoint checks are offline; review coverage and baseline authority come from
  the assignment/review record. Successful diff and replay records include
  `patch_blob`, the Git blob ID of the exact applied buffer, at schema version 1.
  Readers with fixed endpoint result key sets must allow this additive field.
  Common-field projections and historical endpoint results remain supported.

Every invocation needs a **new directory outside repositories and input evidence**,
including outside Git metadata directories and bare repositories,
whose parent already exists and contains no symlink components. Output directories
are private (0700); report files are 0600. Git objects are protected by their enclosing
private directory. Existing directories are never overwritten or resumed. Retain:

```text
FREEZE_DIR/
  assignment.json
  snapshot.json
  objects.git/       # self-contained loose raw blobs/trees; no commits or alternates
  result.json        # exclusive atomic completion marker; PASS required for reuse
```

A full tree ID, not a label, binds the complete path set, raw contents and Git modes.
Supply expected IDs from a separate handoff/review record. Reusing a label in a
separate directory cannot fool an expected-tree comparison; the CLI cannot discover
arbitrary external label reuse. No separate checksum manifest or source archive is
needed. Keep retained material accessible for authorized independent inspection.

`result.json` includes schema/version, command, mission, derived marker, verifier
source tree and actual Git/Python versions, baseline, established candidate tree,
checks, outcome, evidence references and limitations. Inventory/change records
include paths, modes and native blob IDs; they are not test counts or review claims.
Exit 0 means the invoked mechanical operation passed; 1 is a contradicted
expectation; 2 is blocked/unsupported/invalid/incomplete. Optional NOT RUN is never
PASS. An exception or interruption before completion exits nonzero without a
successful completion record. Unsafe/unavailable initial inputs produce
structured failure on stdout. Correct the cause and choose a new output
directory; never repair evidence in place. Successful runs print a compact
pointer, and diagnostics use stderr.

## Supported representation and isolation

I1 supports conventional non-bare, nonsparse SHA-1 repositories with an ordinary
`.git` directory and an index exactly equal to HEAD. Unmerged/staged indexes,
assume-unchanged/skip-worktree flags, linked worktrees, worktree configuration,
partial/promisor clones, gitlinks/submodules, nested repositories, unsupported paths
and special files block the affected operation. UTF-8 spaces and Unicode are supported;
control characters, backslashes, traversal and `.git` path components are rejected.
Ignored untracked data and empty directories are excluded; tracked ignored files
remain included. Reports identify Git's configured ignore boundary. Required ignored
additions cannot silently disappear. Metadata checks reject special files omitted
by Git's untracked listing, without reading ignored contents.

Regular files use actual raw filesystem bytes and owner-execute mode (`100644` or
`100755`). Symlinks use literal target bytes and mode `120000`, including targets
outside the repository; targets are never dereferenced. Directory-relative no-follow
reads prevent ancestor escapes. Replacement of a tracked directory by a represented
file/link can account for the deleted descendants. UID/GID, timestamps, ACLs,
hard-link relationships and special permission bits are outside tree identity.

Filters, normalization, text conversion, external diffs, hooks and filesystem
monitors are not executed. Raw identity may differ from later owner staging; compare
the actual staged/committed tree before claiming publication equivalence. Source
Git operations are read-only, with optional locks disabled and repository/index
ambient overrides removed. Source ignore configuration is deliberately observed.
Isolated Git uses explicit private storage, no inherited system/global configuration,
no alternates and no checkout. Only tool-owned temporary scratch under the new output
is removed. The owner-controlled repository/configuration is the trust boundary;
this tool is not a sandbox for executing arbitrary hostile Git configurations.

## Verification

```text
python3 -B -m unittest discover -s tools/verification/tests -v
```

Tests use disposable synthetic repositories. Fixture setup may commit/stage only
inside those fixtures. Independent temporary-index Git constructions establish
expected trees; direct patch application checks reconstruction. Filesystem snapshots
compare fixture files, index, refs, config, object database and ignored contents
before and after operations. No test mutates the real checkout or uses private
assets, application, Rust, GPU or X11 components. Test names map to specification
categories I1-T01 through I1-T14, including injected failures and remote outcomes.
These tests do not satisfy independent source review or the final DR-W02 portability
exercise, and make no native desktop acceptance claim.


## Documentation checkpoint (I2-A)

`docs` validates the expected candidate, baseline, assignment compatibility and
scope with the I1 foundation. It reads only retained blobs as documentation inputs;
working files cannot satisfy a link missing from the snapshot. The six existing
operations retain their interfaces, check IDs and first-error behavior.
`test-inventory` compares recorded baseline and candidate test identities against
an independent configuration and target matrix. It retains test-qualified
differences, recorded execution applicability, and input hashes in
`test-inventory.json`. It never executes the recorded arguments. Use the
Part C matrix and recording schemas when supplying the three input files.

The authoritative grammar, exclusions and schemas are in
[Part C of the specification](../../docs/plans/DR-W02-SPECIFICATION.md#part-c--ratified-i2-interface).
The documentation scan covers every candidate path ending in `.md` or `.markdown`
(ASCII case-insensitive), including unchanged inbound links. Markdown symlinks,
invalid UTF-8, NUL and bare CR block scanning. LF and CRLF are supported. Locations
are physical lines and Unicode code-point columns, both starting at one.

Supported constructs include top-level fenced code, matched backtick spans,
ASCII punctuation escapes, inline links/images, HTTP(S) autolinks and
supported top-level ATX headings. Labels/headings allow the specified simple
formatting; headings allocate collision-aware Unicode slugs using `str.lower()`
and the Unicode database identified in evidence. Reference links, unsupported
HTML, Setext/container headings, ambiguous code contexts and unsupported
potential link syntax are BLOCKED. The exact bounded numeric subscripts,
protocol arrays, seconds intervals and indented protocol payloads in Part C are
literal prose with strict link/reference precedence. They do not exclude nearby
links or entire files. This is a conservative contract, not a general Markdown
renderer or a claim of exact GitHub equivalence.

R5 reserves an exact first-line `---` for bounded flat metadata. The complete
envelope must have unique ASCII keys, bounded unquoted values and an exact
closing delimiter. A malformed reserved envelope blocks the scan. Exact
`<br>` is allowed only after inline content on the same prose or table line.
Links on either side are resolved separately. A matched backtick span may
cross lines only within an established top-level ordinary paragraph. Scan and
reference protection share its proved exclusion, and links retain physical
coordinates. A single certified top-level ordered item may contain a
blank-separated fence whose opener, payload and closer satisfy the prescribed
item margin. Each exclusion must be proved in full before parsing resumes.

Relative targets resolve segment by segment in the candidate tree, including
implicit directories. Root escapes and symlink traversal block resolution.
Percent escapes decode once as strict UTF-8; encoded separators, dot segments,
controls and residual percent signs are rejected. Markdown fragments require
a complete heading inventory. An ordinary link to a regular non-Markdown
blob may cite an inclusive `L1` or `L1-L2` fragment in the supported UTF-8 text
envelope. Bounds and line counts come from the frozen blob. A passing check
establishes line existence and order. Definitive missing targets or anchors,
reversed ranges and out-of-bounds lines fail. Source-line evidence keeps the
existing schema and reports the frozen blob identity and resolution reason.
External availability is always NOT RUN; no network request is made.

Whitespace applies only to added candidate lines of changed regular Markdown
blobs, selected by `difflib.SequenceMatcher` with `autojunk=False` over raw physical
lines retaining endings. New files and former nonregular paths use an empty
baseline. Trailing ASCII spaces/tabs, spaces immediately before indentation tabs
and added blank lines at EOF fail. Historical unchanged lines are retained.
There is no hard-break exception. Separate required `git diff --check` checks
remain applicable.

A safe new output contains `documentation.json` and the common `result.json`.
The documentation schema records verified identities, coverage completeness,
per-path scans, anchors, links with separate target/anchor outcomes, whitespace
violations, issues and actual counts. Partial evidence uses null identities where
unverified, preserves findings already determined and explains blocked categories.
It contains no absolute input paths. The common result references the snapshot
and command evidence. Unsafe destinations are refused; collisions never overwrite
retained evidence. Interrupted/incomplete writes are not completed evidence.

Exactly these ordered checks appear once each:

1. `I2-IDENTITY`
2. `I2-DOC-SCAN`
3. `I2-DOC-WHITESPACE`
4. `I2-DOC-TARGETS`
5. `I2-DOC-ANCHORS`
6. `I2-DOC-EXTERNAL`

The dedicated reducer preserves all FAIL and BLOCKED items. Within categories
and overall, required BLOCKED/incomplete/unperformed work takes precedence over
FAIL (exit 2); definitive failure without blockers exits 1. Complete successful
applicable coverage exits 0, allowing explicit zero-item NOT APPLICABLE and the
deliberate external NOT RUN. A blocked grammar scan cannot establish complete link
or fragment coverage. Both failure and blocking counts remain in category reasons.
Mechanical PASS grants no source review, publication or acceptance.

The new synthetic fixtures cover grammar precedence, actual historical literal
forms, target isolation, added-only whitespace, exact evidence/check inventories,
partial and mixed outcomes, frozen-input operation, exclusive output safety and
nonmutation. All original 32 I1 test identities and bodies remain required.
Full candidate-wide scans must also be run and actual FAIL/BLOCKED incompatibilities
reported. Separate gates govern independent source review and DR-W02 closeout.


Inline links are checked before task-list markers, including labels `x`, `X` and
space. A non-link task marker requires a whitespace or end-of-line boundary;
malformed link/reference continuations remain unsupported. Inherited list and
blockquote context is established before heading/fence recognition, so an
indented container heading cannot allocate a supported anchor and a nested fence
cannot silently exclude its contents as supported top-level code.


Container prefixes use a shared lexical walk for repeated or mixed quote/list
markers, including marker-only lines. That context applies to both fence and
heading recognition. The walk preserves thematic breaks, escapes, matched inline
code and top-level excluded fences; it adds no container rendering or grammar
exemptions.


## Local handoff assembly

Use [Part D](../../docs/plans/DR-W02-SPECIFICATION.md#part-d--ratified-i3-interface)
for the exact record schema, producer profiles, transfer rules and both isolation
routes. Supply the actual assignment, frozen snapshot, independently known tree
and a UTF-8 JSON record with explicit recipient copy authorization. Record paths
are literal absolute Linux paths with no symlinks or dot components. Start with
this initial-handoff shape and replace the placeholder branch and HEAD with the
pinned assignment values. Supply the actual statements and pending work.

```json
{
  "schema_version": 1,
  "actor": {
    "id": "local-author",
    "role": "implementer",
    "overlap": "Also performed local technical verification",
    "risk": "High",
    "context": "Applied the explicit assignment and relevant verification contract"
  },
  "results": [],
  "references": [],
  "review": {"anchor": null, "delta": null, "observations": []},
  "observations": [],
  "pending": ["Independent review of the exact candidate is pending"],
  "next_gate": "Independent source review",
  "git_state": {
    "branch": "example",
    "head": "0000000000000000000000000000000000000000",
    "index": "Index identity separately observed by the author",
    "worktree": "Candidate frozen under the assignment",
    "publication_authority": "None assigned",
    "publication_result": "No publication performed"
  },
  "copy_authorized": true
}
```

List every result you intend to select. Identify the expected producer verifier
tree independently. Supply independent recorded-input digests for test inventory
and the pinned base or validated prior tree for endpoint operations. For a
correction, supply the prior assignment, prior snapshot, actual review record,
carried findings and the typed diff/replay and patch references. The applied-byte
ID comes from a successful new producer record or an explicitly attributed
historical byte-binding record. Reading a patch alone establishes its observed
bytes. It cannot establish the bytes used by a historical invocation.

Use a fresh output under an authorized existing parent. Route A uses a supported
direct single mount shared with the inputs. Route B uses a separate, uniquely
presented tmpfs write device disjoint from the inputs, such as a qualifying
`/dev/shm`. Mount topology, descriptor identity and exclusive-write checks
apply to both. Keep the filesystem and namespace quiescent. Tmpfs output is
volatile. Keep raw producer results and reconstruction in authorized durable
storage. Apply the same identity and transfer discipline in a manual handoff
when the automated route is unavailable or unsuitable.

A complete output directory contains `handoff.json`, `handoff.txt` and the
exclusive final `result.json`. Use the private JSON for check reasons, path mappings
and companion references. The plain text uses stable IDs and explicitly permitted
path disclosures. Use direct authorized access first, then follow the explicit
COPY, UPLOAD, RETAIN LOCALLY and AVAILABLE ON REQUEST actions. The CLI does not
transmit or relocate files. A refused preflight produces a structured diagnostic
with no output. Treat a directory without the final seal as incomplete.
For `handoff`, exclusive publication of the verified `result.json` establishes
completion. After publication, an interruption during cleanup preserves the
sealed outcome and its exit code. A redundant `result.pending` may remain.
Use the final seal to recover the outcome if the stdout pointer is unavailable.

Exit 0 reports successful assembly of the selected evidence, including an
explicitly empty initial selection. Exit 1 reports a definitive mechanical
failure without a required blocker. Exit 2 reports a required blocker,
including unavailable, incomplete, inconsistent or unbound evidence. A
recorded failure remains visible alongside blockers. Report live execution,
CI, independent review, owner decisions and publication separately with
attribution. The assembler checks frozen identity and selected recorded
projections offline. It does not rerun producers, apply patches, inspect
generic reference contents or establish mission completeness, live parity or
acceptance.

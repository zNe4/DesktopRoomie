# A01-C1-C-B2-D3-D — Qualified CPU fallback acceptance

**TECHNICALLY ACCEPTED — OWNER APPROVED, 2026-12-04 (America/Santiago).** Acceptance covers experimental, opt-in CPU presentation after a qualifying failure of the acquired live Vulkan supervisor, outside evidence modes. The accepted executable identity is the published candidate below. The later closeout documents this decision.

## Design, implementation and publication

The owner ratified [D3-D-P revision 1.1 and N01](plans/A01-C1-C-B2-D3-D-P-SPECIFICATION.md) on 2026-12-03. The specification records the exact design record, amendment, independent PASS and ratification identities. N01 supplies the source boundary implemented in [INVARIANTS](INVARIANTS.md#source-architecture-preservation).

| Stage | Commit | Tree |
| --- | --- | --- |
| D3-C delivery baseline | `23aab7ec4a0e544c753b502bf21431e657931fdf` | `d3943b322e97a2a718c4ed1a06062b0e63bac696` |
| RF presentation-method extraction | `09bc7d5459015807c3564fb529e93dd0fbd20a48` | `e0c61771bc4b02411008cb39de4f4a494795ce8d` |
| Tested behavioral implementation | `1ff1809179a52a1539e19f9d2c4a09e8b8d151c9` | `79a94f334df04efbc7a01e7a68f8ac5a147ef0bd` |
| Reviewed, published and owner-accepted candidate on `a01` | `f68d2f9b64af6ae6ba6545af9de5077ff45f5346` | `eda62c6a919cac727642fc06b8617c831680800d` |

RF retained the eleven method bodies, call sites and test identities, with the reviewed module, import and visibility adjustments. The behavioral change keeps the event loop and wait composition in the crate root and shares the existing checked publication path. The documentation delta from tested implementation to published candidate preserved source, build and CI inputs.

The retained RF and I verification records report passing probe format, build, Clippy and test checks, including locked managed build, Clippy and tests. The RF managed run passed on a normal-filesystem retry after the recorded private-report ownership failure in the sandbox. The default inventory remained 889. The managed inventory retained all 972 accepted identities and reached 980 with eight additions. Fixture, protocol and supervisor builds passed. The retained locked worker and frozen B1 checks passed with inventories of 228/230 and 16/16.

The independent implementation review issued cumulative PASS for the published commit and tree, covering RF equivalence, behavioral correctness, verification and documentation. It re-executed fixture build and probe default and managed checks on that commit and reused the retained worker and frozen results on unchanged inputs. It reported six non-blocking observations (O-01–O-06), with no required corrections. The ordinary push to `origin/a01` was verified at the exact published SHA. [Desktop probe CI run 47172954748](https://github.com/zNe4/DesktopRoomie/actions/runs/47172954748) completed successfully on that SHA, push attempt 1, job 144491004034.

## Gate dispositions

| Gate | Accepted evidence and scope |
| --- | --- |
| D-G01 | Independent RF equivalence, preserved test identities and reviewed launch grammar, invalid combinations, default containment and evidence-mode exclusions. |
| D-G02 | Fixture and source coverage for acquired-supervisor init rejection/timeout, existing spawn and host rejection, and readiness-gated CPU dispatch. Session 1001 corroborates unavailable-ICD recovery. |
| D-G03 | Fixture coverage of both precommit observation points through live wait choice and next eligible checked CPU commit, plus postcommit history and ordinary refusal/backpressure cases. Sessions 1003 and 1005 corroborate live loss, selection and subsequent CPU commitment. |
| D-G04 | Deterministic late correlated reconciliation and preservation of unresolved work, with retained stale/duplicate and transmission coverage. The native recovery traces corroborate retained outcomes and absence of restart. |
| D-G05 | Shared timing, geometry and frame identity, single opportunity and existing readiness predicates. Native evidence corroborates same-body animation continuity and deferred work while hidden. |
| D-G06 | Deterministic bounded host/worker progression, combined wait, host deadline precedence, and removal of stale interests after reap. |
| D-G07 | Deterministic original-error priority, fencing and intentional shutdown coverage. Supervisor Clock alone retains containment and later supervisor failure cannot rewrite the selected reason. |
| D-G08 | Independent selection and checked-commit diagnostics, truthful retirement and strict Vulkan classification. Native recovery cohorts exit 1 and healthy Vulkan cohorts exit 0. Malformed launch exit 2 was exercised deterministically. |
| D-G09 | Independent implementation PASS, matching successful candidate CI, separately authorized owner-native execution, independent native assessment PASS recommendation with no blockers, and explicit owner acceptance below. |

For [parent D3-P §14](plans/A01-C1-C-B2-D3-P-SPECIFICATION.md#14-acceptance-gate-register), G01–G05, G10, G11 and G13 use the D-G mapping above. G10 and G13 also have native fallback evidence. G05 and G13 retain the distinction between reported settlement and unconfirmed shutdown. G06 retains [D3-C C-G05/C-G06](A01-C1-C-B2-D3-C-ACCEPTANCE.md) native parity credit through reviewed equivalence on the healthy managed path. Fallback CPU payload parity has deterministic coverage. The two phase readbacks per faulted session are corroboration within their sampled scope.

G07–G09 have representative fallback observations for click-through, drag, popup, focus and Hide/Show. Bring Here, Bring Top, Recover, genuine minimization, cross-workspace behavior and layers retain D3-C C-G09 credit through reviewed unchanged control and eligibility paths. G12 remains deferred to D3-E. Section 14.1 race categories retain deterministic coverage. Section 14.2 unavailable ICD and orderly shutdown/reacquisition are newly evidenced within the credited D3-D cohorts. Other §14.2 credit stays within the D3-C qualifications.

## Owner-native execution

| Session | Credited disposition |
| --- | --- |
| 1001 / N1-01 | Unavailable ICD under original authorization, selection followed by checked scheduled CPU commit on the same body. Owner observed animation, click-through, popup and Quit. Worker controlled release, confirmed shutdown and reaping, with exit 1 for Vulkan initialization failure. |
| 1002 / N2-01 | Healthy llvmpipe baseline only, 1817 accepted/confirmed/native completions, empty classifier failures and exit 0. Procedure suspended before any signal. |
| 1003 / N2-02 | Prior same-session llvmpipe Vulkan operation, controlled worker termination, same-owner/body CPU recovery and continued animation. Owner observed drag/release, popup, click-through and focus/typing. V01 Hide/Show, Quit and cleanup recorded. Degraded exit 1. |
| 1004 / N2-R1 | Healthy llvmpipe reacquisition after cleanup, 400 completions, complete telemetry, empty classifier failures, confirmed shutdown, stopped and reaped, exit 0. |
| 1005 / N3-01 | Prior same-session hardware Vulkan operation through the mapped NVIDIA ICD, controlled worker termination, same-owner/body CPU recovery and continued animation. Owner observed drag/release and Quit. Cleanup recorded, degraded exit 1. |
| 1006 / N3-R1 | Healthy NVIDIA reacquisition after cleanup, RTX 3050 6GB Laptop GPU with driver 620.85.02, 296 completions, complete telemetry, empty classifier failures, confirmed shutdown, stopped and reaped, exit 0. |

Sessions 1003 and 1005 both reported supervisor `Disconnected`, fallback selection and first checked scheduled CPU commit. Both recorded process and body/control window cleanup. Their final supervisor reports show `Exited`, last job `PhysicallySettled`, outstanding and unresolved `None`, `reaped=true`, `stopped=false`, `shutdown=Unconfirmed` and `termination_requested=false`. Physical settlement remains a reported state. Graceful shutdown and independent physical GPU settlement remain unestablished. Both worker reports have `complete=0` and the strict native classifier reports failure. Healthy-session counts and device telemetry belong to their own sessions.

### Procedure corrections and authority

The original runbook expected empty worker argv. The owner suspended 1002 while it was healthy and retained the deviation. R1 corrected worker argv verification and the owner separately authorized R1 before sessions 1003–1006. The original R1 Hide invocation was rejected by the managed launcher as an unknown option. V01 authorized the ordinary control caller, bound to its hash and to the live session 1003 owner, body, endpoint and display/screen. The preparation sequencing correction records the isolated locked release build without default features, before caller inspection and authorization, in the ignored review target directory. The Vulkan launcher and worker inputs remained bound to the original preparation ledger.

V01 Hide and Show each returned 0 on the same owner and body without a restart. Captures show Normal/Viewable → Iconic/Unmapped/HIDDEN → Normal/Viewable with HIDDEN cleared, with geometry and workspace preserved and the same captured active window. Post-Show usability rests on the captured sequence and owner testimony.

### Exact evidence identities

Private records, scripts, raw logs, actual argv, executable and ICD inputs, process identities, owner observations and manifests are retained locally. SHA-256 bindings identify the retained records.

| Record | SHA-256 |
| --- | --- |
| Independent implementation review | `72aad90e9292ba9d506c4b6a7fd9b1d6de3b1ba11123a81a5d8ac223edc50ebf` |
| Executable publication receipt | `b35e09b4644d69155c1c75dbaa3c1cff39e2198c535000cb0dde7f4c1b8459c2` |
| Owner-native handoff | `73a0b3f2d1810a80f36cf59a330b050e288d62b25784f3cf72e6462b10c76f2a` |
| Independent native assessment | `c9fd33f394e79962d9f040158d90191dda313b03787fc320a08277ab6eeb8d44` |
| Owner acceptance transcription | `d3837064bc33d661f0a6394996715dbbdb4c554cae2f6ce4ff074ad7ac73bd3f` |
| Original native authorization | `0ba24db2c3b9e7699711d6801f4ae8ef8160042cd8845699fbd0adffc6538833` |
| R1 runbook | `41b96292cd76425a02df78d22c9c9d95f8db8e00c65fa8fc189da919ca8a4fd8` |
| R1 correction | `cd54132565a2e05306e61aeb0bba2ff6d2aa02b413b728aace823f2871eae249` |
| R1 ledger | `1528019b601e5b239b4f79a1dfc74c2cd28d2d4af98e15dbdfae92f5e79bbd30` |
| R1 authorization | `9edcd6c10052dcd8f81fea16d76123edba7d347349ebd2acf223f6b29c9ad794` |
| V01 amendment | `5ee25d532345cf7c108752a770a615c59f02ead6ec1bce9aac2d9366e0844fe1` |
| V01 sequencing correction | `4f5f5c67ed4a0d37f718aef077a1688225759d178ac7e389aec63d03e88e9559` |
| V01 authorization | `6989f3422085a54b0d17cef33edf7e9a787fba81fd4bd3a995a1d0ba0f83ffb7` |
| Ordinary V01 control caller | `86ac88249b3a236c3bc5b2203293375d28e239a856d6b62bfc410c91a31c953a` |
| Native preparation input ledger | `998923181c7475a4e14a15144a0b8ee5809e9d34f60e602f2c4fc136526ebc95` |
| Vulkan launcher | `2ff82f4a9a809d8e0ce2c9d0ad76ec9641ced5374a91bb4b1ef87f67235e50bf` |
| Vulkan worker | `dab40194faecf1589383e3ee6cb27f6a9022baa0a2bde8182205a27179e7ab94` |

| Native manifest | Sessions | SHA-256 |
| --- | --- | --- |
| Root `EVIDENCE.sha256` | 1001, 1002 and preparation | `62b52ab3dfb8f5164e4ca8b828b16724e3e1231de04742050e45188c81f583f8` |
| `N2-02/EVIDENCE.sha256` | 1003 | `a019ce4025a12ab2e1b0041c434ab166621ede7fc06f1195464b1388a62ea703` |
| `N2-R1/EVIDENCE.sha256` | 1004 | `4b507a64ce7f84631cff6b71730e692bc1acbc744be19d7ce37ecc070ad582cc` |
| `N3-01/EVIDENCE.sha256` | 1005 | `e9ec2a74f03acf26e4e2b66963d684c61f6f9063bb7bff264b5235aaf2461b6b` |
| `N3-R1/EVIDENCE.sha256` | 1006 | `74a38c3640382c2db37f394ff2aea715f44a5ef16197be88d397aaf8ec860454` |

### Accepted qualifications

| ID | Disposition |
| --- | --- |
| Q1 | The handoff attributes the NVIDIA signal-time check to the resolved library path in the worker maps. R1's unresolved `.so.0` literal would have refused. The resolved path checks the same inode more strictly. A contemporaneous deviation file was absent. |
| Q2 | Exact executed pidfd script bytes were absent. Pre-signal process identity records, the result string and exit 0 support the attributed use of the R1 mechanism. |
| Q3 | V01 pre-authorization and live identity checks survive as summaries. Endpoint/body evidence and successful caller exchanges support the association. |
| Q4 | The retained observation says “Everything worked as intended” and lacks witness window identity. The explicit owner decision below confirms transparent-region click-through to another application and focus/typing after fallback in session 1003 as an attestation. |
| Q5 | Cleanup records interpreted absence without individual numeric statuses. Direct XID errors, live endpoint evidence and subsequent reacquisition support cleanup. No direct selection-owner query was retained. |
| Q6 | V01 build output survives as a summary. The assessor checked the caller hash, ignore status, dependency file and lock provenance. |
| Q7 | Intentionally faulted sessions have incomplete telemetry. Session 1005 hardware attribution uses its restricted loader, mapped NVIDIA ICD and hardware-class policy. Operation counts remain undetermined for 1003 and 1005. |
| Q8 | Resolved by offline extraction of alpha from the four original depth-32 XWDs using the same-session RENDER layout. The derived phase signatures and whole-image pixel counts match, including alpha 128 at phase 2 (55,58) and 255 at phase 3 (120,40). CPU and Vulkan fixture pixels can be identical. Producer attribution uses source-path exclusion of recurring CPU publication before fallback, bound process/ICD identity and same-session pre-fault phase evidence. These client-window samples carry no new G06 parity credit. |

## Owner decision and limits

The architect transcribed the owner's decision of 2026-12-04 (America/Santiago) following the independent assessment's PASS recommendation. Raw-evidence inspection and offline extraction are attributed to the independent assessor.

> I confirm Q4: my observation covered both transparent-region click-through and focusing and typing in another application after CPU fallback in session 1003. I explicitly accept D3-D at f68d2f9b64af6ae6ba6545af9de5077ff45f5346, including the D3-D-N-A evidence disposition, Q1–Q8, narrow procedural evidence-retention deviations and stated proof limitations. Phase skipping remains D3-E scope.

The accepted retention deviations apply to these specific records. Future evidence-retention requirements continue to apply in full. Native credit is bounded to the exercised X11/Openbox/Picom host with `eDP-2` primary. The 1004 compositor observation remains unresolved. The evidence leaves Expose causation, atomic visible/input behavior, physical scanout, physical device loss, native absence of pidfd, driver/kernel hangs and universal reap bounds unestablished. Existing periodic exit observation can continue while a child without a pidfd remains unreaped. Throughput and strict 60 Hz readiness remain unestablished. Production transport, production empty-SHAPE acceptance and automatic Vulkan restart remain outside this acceptance.

D3-E is the next separately assigned engineering mission. Its phase-skipping and pacing work remains pending. [Current checkpoint](STATUS.md#active-work-and-next-gate), [D3-E gate](plans/A01-C1-C-B2-D3-P-SPECIFICATION.md#d3-e--managed-pacing-and-transport-evaluation)

# A01-C1-C-B2-D3-E-B — Shared periodic pacing acceptance

**Technically accepted by the owner on 2026-12-06** for published product commit `499658d982cad2c1798e7917f3526ab109f44178` on `a01`, tree `1f9a3022abd653b98df25502c29f3a66753e435a`. The owner accepted the independently reviewed native scope and qualifications, conditional on integrity reconciliation. The original pinned filename was restored with identical bytes, and the affected manifests, retained evidence and sealed inventories verified. This documentation successor records the decision and awaits its own review and publication authorization. [Matching product CI 47578960734](https://github.com/zNe4/DesktopRoomie/actions/runs/47578960734)

## Cadence-only supersession

The owner-ratified D3-E-B-P design revision 0.1 with N01 and N01-C1 establishes the following rule for every positive-period producer, including the managed Vulkan fixture, synthetic CPU animation and qualified CPU fallback.

- Keep a valid armed opportunity until consumption or invalidation. When an eligible recurring path needs to arm an opportunity at active elapsed time `A` and positive period `P`, the next deadline is `P - (A mod P)` away, measured on the active-time lattice. An exact boundary rearm advances by one full period.
- Use that rule on eligibility resume, successful checked publication and available-slot rearm after unsuccessful retirement. Derive a dispatched request from the actual observed active time. Preserve the successful-publication clock read and error/fencing boundary. A skipped or unsuccessful publication leaves successful timing bookkeeping intact.
- Managed backpressure suspends opportunity deadlines while eligible active time advances. Late wakes, startup, interruptions and load can omit slots without replay. In the fallback-selection turn, retain a valid armed opportunity or arm the next future active boundary if eligible. The default procedural CPU path has no recurring period.

The supersession concerns recurring cadence. Eligibility, request consumption, freshness, input authority, checked publication, timing error handling, physical-work accounting, fallback and shutdown retain their existing contracts. The following older clauses and records remain historical for their original candidates.

| Prior reference | Cadence superseded by this record |
| --- | --- |
| [D3-P §11.4](plans/A01-C1-C-B2-D3-P-SPECIFICATION.md#114-pacing-investigation) | Preservation of the previous periodic CPU cadence. |
| [D3-D-P D04](plans/A01-C1-C-B2-D3-D-P-SPECIFICATION.md#d04--host-authority-and-timing) | Full-period rearm and preservation of the previous periodic cadence on CPU fallback. |
| [D3-B-P §8.3](plans/A01-C1-C-B2-D3-B-P-SPECIFICATION.md#83-rearming) | Completion-relative successful rearm and the option to arm at current observation plus one period after unsuccessful retirement, ordinary discard or transient refusal. The other §8.3 requirements and active-time rules in §8.4 still apply. |
| [B3b accepted implementation](A01-C1-B-B3b-ACCEPTANCE.md#accepted-implementation), [D3-A presentation architecture](A01-C1-C-B2-D3-A-ACCEPTANCE.md#2-implemented-presentation-architecture), [D3-B N03](A01-C1-C-B2-D3-B-ACCEPTANCE.md#6-n03--asynchronous-request-opportunities) | Historical completion-relative, full-period resume and full-period unsuccessful-rearm descriptions, where applicable. |

## Verification and review

- Independent implementation review passed for the exact product candidate. Offline implementation evidence includes 893 default and 985 managed tests with all accepted test identities retained. Injected-clock and managed fixture coverage exercises sustained cadence, backpressure, expiry, resume, fallback and timing failure boundaries. Matching push CI passed on the product commit, attempt 1, job `145858767107`.
- Independent initial native review retained full M1/M2 credit and qualified C1 credit. The original F1 attempt stopped after misleading phase guidance led to five phase-0 captures at the phase-3 step. The guidance was corrected against the exact producer geometry and verified captures. The stopped session quit normally without a fault. Its receipts remain historical.
- Independent continuation preparation review passed. The final independent native review gave a **qualified PASS** for the cumulative native evidence. Fresh F1 and F2 each passed with qualifications, and R1 passed. The final review and the 2026-12-06 owner acceptance are distinct from the product CI and the pending review of this documentation.

## Native acceptance

The accepted runs used the Xorg/Openbox/Picom desktop. M1 and M2 each used a fixed 15-second positive correctness capture. The existing correctness verifier and the independent pacing decoder passed. The pacing cohort is the first 36 successful checked commitments, with adjacent absolute phase steps of one and an inclusive 0–30 ms remainder bound. Post-startup commitments remained consecutive in both runs.

| Card | Adapter | Checked commitments | First-36 slots | Maximum remainder | Cumulative displacement |
| --- | --- | ---: | --- | ---: | ---: |
| M1 | llvmpipe | 48 | 2–37 | 1.544944 ms | −512255 ns |
| M2 | NVIDIA | 47 | 3–38 | 1.538977 ms | +774426 ns |

C1 retained periodic CPU playback, pause/resume, input, popup, click-through, focus and cleanup evidence. Hide and Show succeeded on the same body. The retained X11 states show the body became Iconic, HIDDEN and unmapped, then returned to Normal and viewable. The owner’s dated supplementary response addressed the combined question about visual disappearance, visible return, animation resumption and continued interaction. The owner recalled observing closely and noticing no anomaly. This general recollection resolves NR-02 within that scope.

Fresh F1 and F2 each established recurring Vulkan activity with two qualifying readbacks on the same live body before the one-shot worker SIGTERM. F1 also exercised Vulkan-active drag/hold/release and pause/resume. In both cards the supervisor observed `Disconnected`, selected CPU fallback, and recorded the first scheduled CPU commitment on the same body. The owner observed continued animation and interaction. F1 demonstrated post-recovery drags, popup opening, confirmed layer selections and Hide/Show. Click-through and typing focus carry owner testimony credit. F2 demonstrated drag/release and animation resumption. R1 subsequently reacquired the ordinary CPU owner with a fresh process identity after F2 cleanup, demonstrated popup Dismiss in that ordinary CPU session, and quit cleanly with exit 0.

### Accepted qualifications

- **F1 popup Dismiss exclusion (CNR-02).** The recorded post-fallback Dismiss observation is outside the accepted F1 evidence scope. The owner approved this exclusion without another fallback test. Previously accepted popup behavior retains credit within independently reviewed equivalence. The newly demonstrated popup opening, layer changes and Quit retain their own evidence. R1's ordinary CPU Dismiss has its own scope. [D3-D fallback and interaction evidence](A01-C1-C-B2-D3-D-ACCEPTANCE.md#gate-dispositions)
- **Degraded termination (CNR-06).** Both managed launchers exited 1 after successful CPU fallback, with the Vulkan cohort classified as failed. Each worker was reaped with shutdown unconfirmed. Telemetry stayed incomplete and the child exit status was unavailable separately. Attribution uses the bound adapter policy, mapped pinned ICD and same-session readbacks. The final supervisor recorded the last job as physically settled and no outstanding or unresolved job. Those reports and process absence leave graceful worker shutdown and independent GPU settlement unestablished.
- **Evidence retention (CN-01 / CNR-03).** The helper’s interactive PID/XID inputs and stdout, testimony-write commands, inventory and sealing commands, and the failed shell construct during F1 Hide lack complete command provenance. Original shared preflight chat output was unavailable, and the retained read-only preflight predates the written execution authorization. The reviewed local records bind the host and pins. F1 Hide remains credited through the product result, observed X11 state and owner testimony. Future supplementary commands still require exact argv, output and exit status.
- **Testimony and measurement (CNR-04, NR-04/05).** The termination-prompt testimony was nonspecific. Dated observations, same-session readbacks and settled-job records support prior recurrence. Cancelled drags remain informational. These fallback observations provide no pacing cohort.
- Checked X11 commitments and client-window readbacks establish only their observed publication and RGB scope. They do not establish compositor presentation, scanout, refresh-rate behavior, production transport readiness or strict 60 Hz readiness.

## Open engineering work

- **E-F03-A.** M2 initialized in 747220941 ns. Slots 1 and 2 were never admitted, and the first admission was slot 3. The active-time and readiness relationship requires engineering disposition.
- **E-F03-B.** M1 initialized in 120010783 ns. Slot 1 was admitted, then expired and became obsolete with no Frame event. First-frame latency and expiry require a separate disposition.
- **F2 additional observation (CNR-05).** The owner tentatively recalled a startup omission of the first green phase. The final job key reported epoch 2 with no logged input before the fault, and serial exceeded frame sequence by four. F1 reported epoch 1 after its single pre-fault drag with no such gap. The mechanism behind F2’s pause count and gap remains undetermined. These observations do not establish the cause of either startup finding or affect the credited M2 or F2 gate results.

D3-E-B pacing and fallback acceptance is complete within the scoped evidence and owner qualifications above. The two startup findings and broader D3-E performance and transport investigation remain open under separate authority. [Parent D3-E gate](plans/A01-C1-C-B2-D3-P-SPECIFICATION.md#d3-e--managed-pacing-and-transport-evaluation)

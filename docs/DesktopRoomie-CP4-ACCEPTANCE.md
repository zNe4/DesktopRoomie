# DesktopRoomie CP4 acceptance

**Owner accepted on 2026-12-08, America/Santiago.** CP4 qualifies the opt-in direct Vulkan route within the evidence envelope below. The public host product commit is local. Publication and matching public CI are separate gates. This documentation revision records the decision against the exact product identities.

| Binding | Identity |
| --- | --- |
| Public host commit on `a01` | `41bdda30acb703bef0bf86552246a5bd39368e4d` |
| Public product tree | `8a56343fc9a7a9971c4102e71d17c7e859a6527d` |
| Original private R3 product tree | `9b75760a3683e6ebece5b3de8b52f5e95d052e15` |
| Accepted private successor product tree | `46b78b2aa92d5e994827774949ceb48b4388401b` |
| Original CP4 and PERF-01 dev presenter SHA-256 | `a236d50da217029fdb65122084eefc6fccddca17aa4305994cfc5d0add14f412` |
| PERF-01 optimized R3 presenter SHA-256 | `51cfffd1c1d62559caa166af6675e183cd12212bc37cb19210ac8d5872f04c4a` |
| Accepted optimized successor presenter SHA-256 | `299090c954f75ec4a6b98a01d10a1e4b2795e36e7fe16550b722effe2c793545` |

## Accepted direct route

The owner-ratified R3 architecture uses in-process Vulkan presentation on the managed X11 body. The presenter keeps color on the GPU and uses a dedicated WSI connection. The host retains sole desktop and input authority. It derives dynamic selective input from bounded asynchronous half-resolution alpha samples, validates capture compatibility and installs checked input SHAPE. Genuine empty coverage is valid. The ordinary CPU path and experimental managed fixture retain their existing roles and dependency separation. [Implemented architecture](ARCHITECTURE.md)

The opt-in presenter supports fixed even-square sizes from 2 through 1024, default 1024. Native size qualification covered 380 and 1024. The presenter retains Balanced by default, optional High Refresh and a default 60 Hz mask cap. Existing age, stall, retry and surface-error limits are retained.

## Cumulative qualification

| Evidence | Qualified scope |
| --- | --- |
| Original CP4 on R3 | Integrated X11 typing and focus, selective input, gesture continuity, clamped drag, layers, placement controls, remap and close/reacquire. Uncover is owner-observed. Base rates on the exercised 144 and 60 Hz outputs, additional pacing settings and refresh transition evidence belong to this executable. The missing-atlas failure occurred before Ready. The final refresh exit lacks a bound automatic receipt. Some opaque input observations on the secondary output and during the refresh transition rest on owner testimony. |
| PERF-01 on frozen R3 | Dev and optimized builds from the same trees were compared on the 144 Hz primary. The optimized build substantially improved application presentation rate and lowered sampled presenter CPU within this comparison. The profile comparison had one run per condition in fixed order. |
| Successor owner-native | Independent implementation review passed and the owner reported PASS in all four cases. N1 tied the genuine empty → opaque → empty fixture phases to checked empty Ready, mapped SHAPE snapshots and owner-observed click-through and focus on the same body. N3 verified the smaller client and padded half-resolution mask, selective input and placement restoration. N2 exercised the controlled post-Ready renderer validation error, checked input fence, cleanup, actual exit 1, loss of the old windows and no-owner caller response. N4 verified clean reacquisition, default size and normal shutdown. |

The successor runs used X11, Openbox 3.6.1, Picom v13 and an NVIDIA RTX 3050 Laptop GPU with driver 620.85.02, on a 144 Hz primary with a 60 Hz secondary present. X11 geometry was measured at 380×380 and 1024×1024. The WSI receipt describes wgpu's texture descriptor and the color receipt reports configured extent. N3 recorded a 190×190 R8 mask, 256-byte stride and 48,640-byte staging payload.

## Optimized performance

| Run | Application presentation returns/s | Checked coverage SETs/s | Sampled presenter CPU, % of one logical CPU |
| --- | ---: | ---: | ---: |
| PERF-01 optimized High Refresh | 142.652228 | 59.973479 | 20.2860 |
| PERF-01 optimized Balanced | 71.951995 | 59.964589 | 12.8367 |
| Successor N4 optimized High Refresh | 142.710044 | 59.957265 | 27.8132 |

N4's application presentation and checked coverage rates were effectively unchanged from PERF-01 optimized High Refresh. Its sampled presenter CPU was 7.5272 percentage points higher, about 37.1% relative. The owner accepted this as an unresolved nonblocking observation. Single observations, unequal quiet windows and different interaction histories leave the cause undetermined.

Application rates use whole eligible runs. CPU samples use separate quiet intervals, approximately 30.07 s for PERF-01 Release High and 25.06 s for N4. Earlier GPU snapshots were device-wide. Physical scanout cadence, readback latency distributions and timing margins are unmeasured. Attribution of system-wide cost remains unresolved. The original PERF-01 calculator rejected duplicate idle receipts. The successful calculation used the recorded in-memory adaptation.

## Failure and timing qualifications

Under R3 B03, host progress, deadlines and checked cleanup depend on synchronous GPU and driver calls returning. An in-process call can delay event and control service or prevent timely input fencing and orderly cleanup. The successor qualifies a returned terminal geometry validation error after Ready with ordinary eligible presentation. Its observer and application receipts have separate timing scopes. Live-gesture failures, device loss, aborts and nonreturning calls remain separately qualified.

Historical approximately two-second configure and present calls remain unexplained. The successor adds timestamped diagnostics for exceptional returned calls. The 100 ms reporting threshold is diagnostic and does not change timing policy. Other WMs, Wayland, scaling variants, physical scanout and broader fault recovery remain unqualified. [Current status](STATUS.md) · [Implemented architecture](ARCHITECTURE.md)

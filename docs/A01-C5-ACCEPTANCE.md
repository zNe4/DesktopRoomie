# A01-C5 qualified owner acceptance

On 2026-12-14 the owner accepted C5-I2 within the exercised scope and authorized its installation and daily selection with C4 retained for rollback.

The reviewed and published public product is `f51cdf7d7804c44f550e9215d68fb27d3deebb29` on `a01`, tree `772d0b0dd400aa5fec7ecbc5200f776887262680`. The paired renderer was built from its unchanged pinned source. Cumulative independent implementation review passed and closed I1-R01/R02/R03. Local verification passed 1,029 standard tests and 1,121 managed tests, with one existing ignored test in each suite. Locked paired integration passed 74 tests with nine ignored, and both locked release builds passed. Matching CI passed on the product SHA. [Desktop probe CI](https://github.com/zNe4/DesktopRoomie/actions/runs/49393188485)

## Owner-native qualification

The owner used the staged pair in an isolated XDG environment with canonical daily settings on X11. The sealed records corroborate launch inputs, successful exits, confirmed Hide/Show, action and movement outcomes, and saved settings. Visual feel, focus, click-through and interaction observations are attributed to the owner.

- N1 used the default 380 px plane launch with autonomy omitted. The owner reported normal transparency, click-through and typing focus, smooth animation, deliberate Pet including during routine walking, quiet roaming and posture transitions. The owner also confirmed popup interruption, manual sitting, pause/resume, workspace return and Hide/Show. A local position saved on clean Quit with the default key omitted.
- N2 used explicit `autonomy=off`. The owner confirmed manual Pet and quiet operation. The logs show completed Pet actions, and Quit preserved explicit off.
- N3 used ground mode at default speed. The owner confirmed landing and horizontal autonomous walking. The logs record confirmed floor walk destinations and the saved position agrees with the floor. All five retained owner and control receipts exited zero.

## Installation and qualifications

The exact qualified pair was installed and selected atomically as `a01-c5-i2`. C4 remains available at `a01-c4-i`. Both release manifests verified, and preferences, launcher, desktop entry and Openbox configuration were preserved. Rollback uses the retained C4 pair and C4-compatible preferences after Quit. [Daily controls and rollback](host/DAILY.md)

I2-R01 remains deferred. At a raised walk multiplier, a displaced character can remain quiet when recovery cannot take a meaningful step toward home. Deliberate placement or a suitable bounds change can restore walking. Default speed was unaffected in the reviewed probes. Seated Pet is unsupported and the gesture covers the interactive silhouette. The owner noted an abrupt transition into Pet despite smooth playback. Semantic head regions, blending and context-sensitive placement remain future work. C5-A is a separate follow-up for interaction-time animation, and cross-workspace carrying remains optional backlog.

C4's historical PARTIAL and the existing W1, CP4 and host qualifications carry forward. This qualification supplies no measured high-polling rate, exact latency or new native refusal coverage. The documentation revision records the accepted product identity and has a separate publication gate. [C4](A01-C4-ACCEPTANCE.md) · [C3/W1](A01-C3-ACCEPTANCE.md) · [CP4](DesktopRoomie-CP4-ACCEPTANCE.md)

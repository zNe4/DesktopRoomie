# A01-C2 physical placement acceptance

The owner accepted the exercised native results on 2026-12-10 for public product commit `4160c731b81def363995c6e3fed831565eaa9183`, tree `f9ab18ca949254b209a1e146fe2d6a4ca0c6b87e`. The exact product passed independent implementation review. This record describes the accepted product and native scope. Matching CI is tracked separately against the published revision.

## Accepted behavior

The direct host defaults to plane mode. Opt-in ground mode adds vertical gravity to the existing placement bounds while using the ordinary WM confirmation path. Default ground settings are 1200 root px/s² and a 60 Hz movement opportunity cap. Mode, acceleration and cap remain launch-configurable. Animation uses its existing independent timing and eligibility. [Direct launch API](../experiments/desktop-probe/src/direct.rs) · [Host architecture](ARCHITECTURE.md)

| Exercised case on X11/Openbox/Picom | Accepted result |
| --- | --- |
| Plane, 380 px | Recorded arbitrary release positions held. The owner confirmed expected drag, click, popup, click-through, typing focus and exercised control behavior. |
| Default ground, 380 px | Recorded landings reached the expected root Y=692. The owner reported natural motion and acceptable padding, responsive regrabs, and recovery after Hide/Show, workspace transitions and an exercised control. |
| Tuned ground, 380 px at 1800 px/s² and 30 Hz | Launch overrides and exact landing passed. The owner preferred the default motion. |
| Ground, 1024 px exact fit | Root Y stayed at 48 across horizontal placement. The owner found the visible floor gap unacceptable for the tested artwork at this size. Adjustment is deferred until a concrete product need arises. |

The observed cases exited cleanly. Focus, smoothness, idle behavior, and the mid-fall timing of Recover are owner observations. Actual move cadence and acceleration were not measured. The tuned case changed two settings together. Native layout/workarea interruption and genuine WM refusal remain unqualified. Deterministic refusal tests establish state handling. CP4/R3 and legacy backend qualifications carry forward. [CP4 acceptance](DesktopRoomie-CP4-ACCEPTANCE.md)

C2 closes physical placement. The remaining sizing, anchor and floor geometry work, authored interaction animation, and live settings remain deferred. C2-RF precedes C3 in the roadmap and requires a separate assignment. [A01 delivery sequence](DesktopRoomie-A00-A01-plan-v0.1.md#5-suggested-delivery-sequence)

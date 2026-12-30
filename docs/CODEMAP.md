# DesktopRoomie code map

The opt-in direct semantic path uses [intentional state](../experiments/desktop-probe/src/intentional.rs),
the [direct presenter interface](../experiments/desktop-probe/src/direct.rs) and
[developer stdin](../experiments/desktop-probe/src/developer_input.rs). Native
steps still use [ordinary movement settlement](../experiments/desktop-probe/src/runtime_movement.rs),
and every rule starts from [her place](../experiments/desktop-probe/src/world.rs), not from the window's.
The [stroke detector](../experiments/desktop-probe/src/pet_gesture.rs) and
[quiet routine](../experiments/desktop-probe/src/autonomy.rs) use the same action
boundary. [`Brain`](../experiments/desktop-probe/src/brain.rs) owns the routine and
the choice of how a pickup carries her. [C5 host tests](../experiments/desktop-probe/src/probe_tests/c5_tests.rs)
exercise popup replacement, stroke admission and step settlement.
A Pet that a hand keeps going adds the [contact](../experiments/desktop-probe/src/contact.rs);
its [lifecycle](../experiments/desktop-probe/src/contact/tests.rs) and
[runtime and log](../experiments/desktop-probe/src/probe_tests/petting_runtime_tests.rs) tests need no renderer.
How she [answers that hand](../experiments/desktop-probe/src/touch.rs), where a performance declares it, has
[tests of its own](../experiments/desktop-probe/src/contact/touch_tests.rs), and a synthetic presenter draws it in the
[conformance tests](../experiments/desktop-probe/src/probe_tests/conformance_tests.rs).
A Poke can depend on [where she is clicked](../experiments/desktop-probe/src/region.rs). The presenter answers one question about
one point, and the [press tests](../experiments/desktop-probe/src/probe_tests/region_runtime_tests.rs) follow that answer until it is
discarded. Petting can depend on it too: the stroke detector keeps the last whole movement, and the
[tests of petting by place](../experiments/desktop-probe/src/probe_tests/region_pet_tests.rs) follow one choice for each petting. Such a character runs quietly: every line goes through [one sink](../experiments/desktop-probe/src/diagnostics.rs), whose
[closed list](../experiments/desktop-probe/src/probe_tests/diagnostics_tests.rs) is checked against the source, and
[runs that differ only in the place](../experiments/desktop-probe/src/probe_tests/quiet_run_tests.rs) must write the same bytes.
The [boneless example](../experiments/desktop-probe/examples/boxes_by_place.rs) runs the same as a program of its own.
A new line on the direct path uses `loud!`, unless the owner extends the closed list.

Use these entry points to find the implementation and its existing checks. The
[architecture](ARCHITECTURE.md), [invariants](INVARIANTS.md) and [mission records](INDEX.md)
define the applicable contracts and evidence boundaries. The [C2-RF acceptance record](A01-C2-RF-ACCEPTANCE.md) links the reviewed host and renderer identities to the exercised scope.

| Task | Start here | Checks and boundaries |
| --- | --- | --- |
| Owner turn and shutdown | [`lib.rs`](../experiments/desktop-probe/src/lib.rs) contains `owner_startup_with`, `run_probe`, `finish_probe_run_with` and wait composition. It calls the native [event helpers](../experiments/desktop-probe/src/x11/events.rs). | Run the probe suites below. Check owner admission, event/deadline priority and original-error handling in the [presentation](../experiments/desktop-probe/src/probe_tests/presentation_runtime_tests.rs) and [Here](../experiments/desktop-probe/src/probe_tests/here_service_tests.rs) tests. Keep startup, scheduling, wait composition and finalization in the root. |
| Where she is, and the desktop | [`world.rs`](../experiments/desktop-probe/src/world.rs) holds her place and [`desktop.rs`](../experiments/desktop-probe/src/desktop.rs) the monitors and the policy on them. The methods in [`runtime_movement.rs`](../experiments/desktop-probe/src/runtime_movement.rs) from `position` to `verifies_notifications` are the only way between her place and the window. | [Place tests](../experiments/desktop-probe/src/probe_tests/place_tests.rs) follow steps through failed, late and foreign moves and hold the list of who may read the window. [Owner corrections](../experiments/desktop-probe/src/probe_tests/owner_correction_tests.rs) run whole operations. [Desktop tests](../experiments/desktop-probe/src/probe_tests/desktop_tests.rs) compare edges with single pixels and the policy with what it replaced. |
| Gesture, movement and confirmation | [`runtime_input.rs`](../experiments/desktop-probe/src/runtime_input.rs) executes admitted presses. [`runtime_movement.rs`](../experiments/desktop-probe/src/runtime_movement.rs) joins ordinary movement and layout effects. [`runtime_flight.rs`](../experiments/desktop-probe/src/runtime_flight.rs) owns a thrown body and [`flight.rs`](../experiments/desktop-probe/src/flight.rs) its pure trajectory. [Interaction](../experiments/desktop-probe/src/interaction.rs) and [movement](../experiments/desktop-probe/src/movement.rs) hold pure policy. [`x11/window.rs`](../experiments/desktop-probe/src/x11/window.rs) reads and reconciles native geometry. | Start with [ground movement tests](../experiments/desktop-probe/src/probe_tests/ground_movement_tests.rs) and the [C2 acceptance record](A01-C2-ACCEPTANCE.md). Preserve fresh origin, checked grabs, bounded placement and WM-confirmed settlement. |
| Visibility, Here, Recover and layers | Read control service dispatch in [`lib.rs`](../experiments/desktop-probe/src/lib.rs). The [control policy](../experiments/desktop-probe/src/control.rs), [X11 control](../experiments/desktop-probe/src/x11/control.rs), [visibility](../experiments/desktop-probe/src/x11/visibility.rs) and [layer](../experiments/desktop-probe/src/layer.rs) modules own their existing contracts. | Check [Show](../experiments/desktop-probe/src/probe_tests/show_tests.rs) and [Here](../experiments/desktop-probe/src/probe_tests/here_service_tests.rs) tests and the [Recover contract](../experiments/desktop-probe/M03.3-E-ACCEPTANCE.md#accepted-public-recover-contract). Preserve one active owner request, frozen destination, current proof and original deadlines. |
| Direct display interruption | [`availability.rs`](../experiments/desktop-probe/src/availability.rs) observes saver, DPMS, VT and sleep, and coordinates fenced restoration in the owner. | Its injected tests cover interruption, shared deadlines and checked enable. See [`direct.rs`](../experiments/desktop-probe/src/direct.rs) for timing replay, refusal debt and alpha retirement. Native display recovery needs separate qualification. |
| Pose, presentation and coverage | [`direct.rs`](../experiments/desktop-probe/src/direct.rs) defines the direct presenter contract and coverage/pacing rules. [`runtime_presentation.rs`](../experiments/desktop-probe/src/runtime_presentation.rs) carries out admitted frame turns. [`presentation/`](../experiments/desktop-probe/src/presentation/) contains pure frame and region contracts. | Check direct and frame tests in the probe suites and the [CP4 acceptance record](DesktopRoomie-CP4-ACCEPTANCE.md). Preserve separate GPU present, installed coverage and native visibility evidence. For the optional renderer and its launcher settings, use its own README and sibling checkout. |
| Build and verification | The [main README](../README.md) is the CPU host entry point. The [probe manifest](../experiments/desktop-probe/Cargo.toml) exposes the experimental managed feature. The [worker workspace](../experiments/gpu-worker/README.md) and [readback experiment](../experiments/gpu-readback/README.md) have separate checks. | Use [the verification skill](../.agents/skills/desktoproomie-verify/SKILL.md) and the applicable acceptance records. Build the public probe independently. The optional renderer's README covers its pinned toolchain and resolved dependency paths. |

From the public root, run the probe test suites with the checked-in lockfile.

```sh
cargo test --locked --manifest-path experiments/desktop-probe/Cargo.toml
cargo build --locked --manifest-path experiments/gpu-worker/Cargo.toml -p roomie-worker-supervisor --bin fake-worker
DESKTOPROOMIE_MANAGED_FIXTURE="$PWD/experiments/gpu-worker/target/debug/fake-worker" \
  cargo test --locked --manifest-path experiments/desktop-probe/Cargo.toml --features managed-supervisor-fixture
```

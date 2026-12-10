use super::*;
use crate::direct::{MovementMode, MovementSettings};
use crate::geometry::MenuHit;
use x11rb::protocol::xproto::{ButtonPressEvent, KeyButMask};

const PERIOD: Duration = Duration::from_millis(100);
const BOUNDS: ValidOriginBounds = ValidOriginBounds::new(0, 200, 0, 200);

fn setup(now: Instant) -> (ProbeRuntime, ManagedProbeWindow) {
    let mut runtime = ProbeRuntime::test_input_enabled();
    let window = crate::tests::test_window();
    direct::install_test_coverage(&mut runtime, window.window, now, false);
    runtime.body = BodyAvailability::Ready;
    runtime.ground = MovementSettings::new(MovementMode::Ground, None, Some(10))
        .unwrap()
        .ground();
    (runtime, window)
}

fn state(runtime: &ProbeRuntime) -> &GroundMovement {
    runtime.ground.as_ref().unwrap()
}

fn snapshot(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    bounds: ValidOriginBounds,
    live: Option<Point>,
    now: Instant,
) -> bool {
    let size = runtime.committed_size().unwrap();
    runtime
        .evaluate_ground_with(
            window,
            &bounds,
            || Ok(live.map(|p| Rect::new(p.x, p.y, size.width, size.height))),
            |runtime, window, actual| {
                runtime.placement_with(window, actual, &bounds, |_, _| {
                    panic!("fixture snapshot should not need a correction")
                })
            },
            || now,
        )
        .unwrap()
}

fn record_request(window: &mut ManagedProbeWindow, target: Point) -> Result<(), HostError> {
    window.requested_origin = target;
    window.in_flight_moves.push_back(target);
    Ok(())
}

fn begin_step(runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow, now: Instant) -> Point {
    runtime.ground_evaluation_needed();
    let live = window.confirmed_origin();
    assert!(snapshot(runtime, window, BOUNDS, Some(live), now));
    assert!(runtime.ground_eligible(window, true, false));
    assert!(runtime
        .service_ground_step_with(window, || now + PERIOD, record_request)
        .unwrap());
    let target = Point::new(live.x, live.y + 6);
    assert_eq!(runtime.final_target, Some(target));
    target
}

fn notify(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    origin: Point,
    now: Instant,
) -> Option<&'static str> {
    let pending = runtime.ordinary_target_pending(window);
    let outcome = window.reconcile_origin(origin, runtime.committed_size().unwrap());
    runtime.settle_ordinary_notification(window, outcome, pending, now)
}

fn check_no_evaluation(runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow) {
    assert!(!runtime
        .evaluate_ground_with(
            window,
            &BOUNDS,
            || panic!("no gravity-only query expected"),
            |_, _, _| unreachable!(),
            Instant::now,
        )
        .unwrap());
    assert!(!state(runtime).needs_evaluation());
}

#[test]
fn ready_control_input_and_confirmation_gate_the_ground_and_frame_turns() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    check_no_evaluation(&mut runtime, &mut window);
    assert!(!runtime.ground_eligible(&window, false, false));
    assert!(!runtime.ground_eligible(&window, true, true));
    runtime.input_fence.blocked = true;
    assert!(!runtime.ground_eligible(&window, true, false));
    runtime.input_fence.blocked = false;
    runtime.body = BodyAvailability::Unavailable;
    assert!(!runtime.ground_eligible(&window, true, false));
    runtime.body = BodyAvailability::Ready;
    runtime
        .layers
        .begin(Layer::Above, ObservedLayer::Normal, now);
    assert!(!runtime.ground_eligible(&window, true, false));
    runtime.layers.abort();

    assert!(runtime.frame_eligible(&window, false));
    let target = begin_step(&mut runtime, &mut window, now);
    let deadline = runtime.confirmation_deadline.unwrap();
    assert!(!runtime.ground_eligible(&window, true, false));
    assert!(!runtime.frame_eligible(&window, false));
    assert_eq!(
        runtime.direct_service_at(&window, false, now + PERIOD),
        None
    );
    assert!(state(&runtime).deadline().is_none());
    assert!(!runtime
        .service_ground_step_with(&mut window, || deadline, |_, _| panic!("second request"))
        .unwrap());
    assert_eq!(window.in_flight_moves.len(), 1);
    runtime.settle_ordinary_notification(
        &window,
        ConfigureReconciliation::InFlightCatchUp {
            confirmed: window.confirmed_origin(),
            remaining_in_flight: 1,
        },
        true,
        now + PERIOD * 2,
    );
    assert_eq!(runtime.confirmation_deadline, Some(deadline));
    let settled = now + PERIOD * 2;
    assert_eq!(notify(&mut runtime, &mut window, target, settled), None);
    assert_eq!(state(&runtime).deadline(), Some(settled + PERIOD));
    assert!(runtime.frame_eligible(&window, false));
    check_no_evaluation(&mut runtime, &mut window);
}

#[test]
fn settled_evaluation_runs_once_and_external_change_uses_a_fresh_snapshot() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let floor = Point::new(100, BOUNDS.max_y);
    runtime.ground_evaluation_needed();
    // A reply that buffered an event must yield without adopting the snapshot.
    assert!(snapshot(&mut runtime, &mut window, BOUNDS, None, now));
    assert!(state(&runtime).needs_evaluation());
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(floor),
        now
    ));
    assert_eq!(window.requested_origin(), floor);
    check_no_evaluation(&mut runtime, &mut window);
    assert_eq!(notify(&mut runtime, &mut window, floor, now), None);
    check_no_evaluation(&mut runtime, &mut window);
    assert_eq!(state(&runtime).deadline(), None);

    let external = Point::new(70, 110);
    assert_eq!(
        notify(&mut runtime, &mut window, external, now),
        Some("WM movement mismatch")
    );
    runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
    // The live reply can differ from the event. Synchronization must consume
    // the request without classifying that difference as another event.
    let live = Point::new(80, 120);
    assert!(snapshot(&mut runtime, &mut window, BOUNDS, Some(live), now));
    assert_eq!(window.requested_origin(), live);
    assert_eq!(window.confirmed_origin(), live);
    check_no_evaluation(&mut runtime, &mut window);
    assert!(runtime
        .service_ground_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap());
    assert_eq!(runtime.final_target, Some(Point::new(80, 126)));
}

#[test]
fn changing_floor_and_temporary_interruption_rearm_at_rest_only_when_settled() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let floor = Point::new(100, BOUNDS.max_y);
    runtime.ground_evaluation_needed();
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(floor),
        now
    ));
    let new_bounds = ValidOriginBounds::new(0, 200, 0, 240);
    runtime.interrupt_ground(&mut window);
    assert!(snapshot(
        &mut runtime,
        &mut window,
        new_bounds,
        Some(floor),
        now
    ));
    assert!(state(&runtime).falling());
    // Owner admission disarms motion even when the operation settles in one turn.
    runtime.ground_evaluation_needed();
    assert_eq!(state(&runtime).deadline(), None);
    assert!(!runtime.ground_eligible(&window, true, true));
    assert!(state(&runtime).needs_evaluation());

    let restored = Point::new(60, 202);
    let later = now + Duration::from_secs(40);
    assert!(snapshot(
        &mut runtime,
        &mut window,
        new_bounds,
        Some(restored),
        later
    ));
    assert_eq!(state(&runtime).deadline(), Some(later + PERIOD));
    assert!(runtime
        .service_ground_step_with(&mut window, || later + PERIOD, record_request)
        .unwrap());
    assert_eq!(runtime.final_target, Some(Point::new(60, 208)));
}

#[test]
fn ordinary_refusal_survives_unrelated_settlements_until_actual_drag_completion() {
    let now = Instant::now();
    for (autonomous, timeout) in [(true, false), (true, true), (false, false), (false, true)] {
        let (mut runtime, mut window) = setup(now);
        let actual = Point::new(122, 108);
        if autonomous {
            begin_step(&mut runtime, &mut window, now);
        } else {
            record_request(&mut window, Point::new(100, 105)).unwrap();
            runtime.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
        }
        if timeout {
            let deadline = runtime.confirmation_deadline.unwrap();
            runtime
                .check_confirmation_timeout_with(
                    &mut window,
                    || deadline,
                    || Ok((actual, Size::new(160, 160))),
                    |_| Ok(()),
                )
                .unwrap();
        } else {
            assert!(notify(&mut runtime, &mut window, actual, now).is_some());
            runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
        }
        assert!(!runtime.ordinary_target_pending(&window));
        for _ in 0..2 {
            runtime.ground_evaluation_needed();
            check_no_evaluation(&mut runtime, &mut window);
            assert!(!state(&runtime).falling());
        }
        let origin = window.confirmed_origin();
        runtime.finish_drag_placement(&window, origin, now);
        assert!(state(&runtime).needs_evaluation()); // a zero-net deliberate drag can reset
    }
}

#[test]
fn deliberate_release_completion_joins_immediate_notification_and_live_timeout() {
    let now = Instant::now();
    for completion in ["already confirmed", "notification", "timeout"] {
        let (mut runtime, mut window) = setup(now);
        runtime.ground.as_mut().unwrap().refuse();
        let origin = window.confirmed_origin();
        let pointer = Point::new(origin.x + 8, origin.y + 9);
        runtime
            .interaction
            .handle_left_press_on_body(pointer, true, 100, origin);
        runtime.interaction.on_grab_acquired();
        runtime
            .interaction
            .handle_motion(Point::new(140, 140), 101, &BOUNDS);
        let release = if completion == "already confirmed" {
            pointer
        } else {
            Point::new(150, 150)
        };
        let HostAction::ReleaseGrabAndMoveWindow { target, .. } = runtime
            .interaction
            .handle_left_release_on_body(release, true, 102, &BOUNDS)
        else {
            panic!("expected a deliberate release");
        };

        if target != origin {
            record_request(&mut window, target).unwrap();
        }
        runtime.finish_drag_placement(&window, target, now);
        if completion != "already confirmed" {
            check_no_evaluation(&mut runtime, &mut window);
            if completion == "notification" {
                assert_eq!(notify(&mut runtime, &mut window, target, now), None);
            } else {
                runtime
                    .check_confirmation_timeout_with(
                        &mut window,
                        || now + CONFIRMATION_TIMEOUT,
                        || Ok((target, Size::new(160, 160))),
                        |_| panic!("a live-confirmed timeout is success"),
                    )
                    .unwrap();
            }
        }
        assert!(!runtime.ordinary_target_pending(&window));
        assert!(state(&runtime).needs_evaluation());
    }
}

fn press(window: u32, button: u8) -> ButtonPressEvent {
    ButtonPressEvent {
        response_type: 4,
        detail: button,
        sequence: 1,
        time: 100,
        root: 1,
        event: window,
        child: 0,
        root_x: 115,
        root_y: 117,
        event_x: 15,
        event_y: 11,
        state: KeyButMask::default(),
        same_screen: true,
    }
}

#[test]
fn admitted_left_press_retires_movement_before_live_grab_and_preserves_stationary_click() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let old_target = begin_step(&mut runtime, &mut window, now);
    let old_deadline = runtime.confirmation_deadline.unwrap();

    let mut event = press(window.window, 1);
    event.state = KeyButMask::BUTTON3;
    runtime.retire_ground_before_press(&mut window, &event, true, false);
    assert_eq!(runtime.final_target, Some(old_target)); // chord cannot retire gravity
    event.state = KeyButMask::default();
    runtime.retire_ground_before_press(&mut window, &event, true, false);
    assert!(!runtime.ordinary_target_pending(&window));
    assert_eq!(state(&runtime).deadline(), None);

    let root = Point::new(115, 117);
    assert_eq!(
        runtime
            .interaction
            .handle_left_press_on_body(root, true, event.time, old_target),
        HostAction::AcquireGrab { time: event.time }
    );
    runtime
        .pointer
        .acquire_with(CaptureOwner::BodyLeft, || Ok((GrabStatus::SUCCESS, 1)))
        .unwrap();
    runtime.interaction.on_grab_acquired();
    runtime.safety.acquired(now);
    assert!(matches!(
        runtime.interaction.state(),
        InteractionState::LeftPressed { press_origin, grab_offset, .. }
            if press_origin == old_target && grab_offset.dx == 15 && grab_offset.dy == 11
    ));

    assert_eq!(
        notify(&mut runtime, &mut window, old_target, old_deadline),
        None
    );
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || old_deadline,
            || panic!("old autonomous deadline must be removed"),
            |_| panic!("old deadline released the new capture"),
        )
        .unwrap();
    assert!(runtime.pointer.is_grabbed());
    assert!(!runtime.ground_eligible(&window, true, false));
    assert_eq!(
        runtime
            .interaction
            .handle_left_release_on_body(root, true, 400, &BOUNDS),
        HostAction::ReleaseGrabAndToggleColor { time: 400 }
    );
    runtime.pointer.release_with(|| Ok(())).unwrap();
    runtime.safety.clear();
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(old_target),
        old_deadline
    ));
    assert_eq!(window.confirmed_origin(), old_target);
    check_no_evaluation(&mut runtime, &mut window);
}

#[test]
fn admitted_right_press_survives_retired_deadline_through_popup_and_full_cancel() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let old_target = begin_step(&mut runtime, &mut window, now);
    let old_deadline = runtime.confirmation_deadline.unwrap();
    let event = press(window.window, 3);
    runtime.retire_ground_before_press(&mut window, &event, true, false);
    assert_eq!(
        runtime
            .interaction
            .handle_right_press_on_body(event.time, true),
        HostAction::TrackOpening
    );
    runtime.pointer.track_automatic_right().unwrap();
    runtime.safety.acquired(now);
    assert_eq!(
        notify(&mut runtime, &mut window, old_target, old_deadline),
        None
    );
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || old_deadline,
            || panic!("old deadline queried during the opening gesture"),
            |_| panic!("old deadline released the opening gesture"),
        )
        .unwrap();
    let anchor = Point::new(115, 117);
    assert_eq!(
        runtime
            .interaction
            .handle_opening_release(3, 260, 0, anchor, true),
        HostAction::OpeningFinished {
            time: 260,
            anchor: Some(anchor)
        }
    );
    runtime.pointer.automatic_right_finished().unwrap();
    runtime
        .pointer
        .acquire_with(
            CaptureOwner::Menu {
                window: 10,
                generation: 1,
            },
            || Ok((GrabStatus::SUCCESS, 2)),
        )
        .unwrap();
    runtime.interaction.menu_acquired(MenuHit::Outside);
    runtime.menu = Some(MenuPopup::test_popup(10, 1));
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || old_deadline,
            || panic!("old deadline queried during the popup"),
            |_| panic!("old deadline released the popup"),
        )
        .unwrap();
    assert!(!runtime.ground_eligible(&window, true, false));
    runtime
        .cancel_menu_with(
            &mut window,
            |pointer| pointer.release_with(|| Ok(())).map(|_| ()),
            |_| Ok(()),
        )
        .unwrap();
    assert!(runtime.menu.is_none());
    assert!(!runtime.pointer.is_grabbed());
    assert!(runtime.safety.deadline.is_none());
    assert!(!runtime.ordinary_target_pending(&window));
    assert!(state(&runtime).needs_evaluation());
}

#[test]
fn plane_with_or_without_overrides_has_no_autonomous_placement_interest() {
    let now = Instant::now();
    for settings in [
        MovementSettings::default(),
        MovementSettings::new(MovementMode::Plane, Some(u32::MAX), Some(1)).unwrap(),
    ] {
        let (mut runtime, mut window) = setup(now);
        runtime.ground = settings.ground();
        runtime.ground_evaluation_needed();
        assert!(!runtime.ground_eligible(&window, true, false));
        assert!(runtime.frame_eligible(&window, false));
        let origin = window.confirmed_origin();
        let event = press(window.window, 1);
        runtime.retire_ground_before_press(&mut window, &event, true, false);
        let pointer = Point::new(115, 117);
        runtime
            .interaction
            .handle_left_press_on_body(pointer, true, 100, origin);
        runtime.interaction.on_grab_acquired();
        let motion = Point::new(145, 150);
        let expected = Point::new(130, 133);
        assert_eq!(
            runtime.interaction.handle_motion(motion, 101, &BOUNDS),
            HostAction::MoveWindow { target: expected },
        );
        assert_eq!(
            runtime
                .interaction
                .handle_left_release_on_body(motion, true, 102, &BOUNDS),
            HostAction::ReleaseGrabAndMoveWindow {
                time: 102,
                target: expected
            },
        );
        record_request(&mut window, expected).unwrap();
        runtime.finish_drag_placement(&window, expected, now);
        assert_eq!(notify(&mut runtime, &mut window, expected, now), None);
        assert_eq!(window.confirmed_origin(), expected);
        assert!(runtime.frame_eligible(&window, false));
        assert!(runtime.ground.is_none());
    }
}

#[test]
fn late_historical_notification_and_unconfirmed_clicks_do_not_rearm_inhibited_ground() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let retired_target = begin_step(&mut runtime, &mut window, now);
    runtime.interrupt_ground(&mut window);
    let floor = Point::new(100, BOUNDS.max_y);
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(floor),
        now
    ));
    assert_eq!(notify(&mut runtime, &mut window, retired_target, now), None);
    check_no_evaluation(&mut runtime, &mut window);

    runtime.ground.as_mut().unwrap().refuse();
    let pointer = Point::new(115, 117);
    for (time, disposition) in [(100, "denied"), (200, "click"), (300, "cancelled")] {
        let mut event = press(window.window, 1);
        event.time = time;
        runtime.retire_ground_before_press(&mut window, &event, true, false);
        runtime
            .interaction
            .handle_left_press_on_body(pointer, true, time, floor);
        if disposition == "denied" {
            runtime.interaction.on_grab_denied();
        } else {
            runtime.interaction.on_grab_acquired();
            if disposition == "cancelled" {
                runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
            }
        }
        assert!(!matches!(
            runtime
                .interaction
                .handle_left_release_on_body(pointer, true, time + 1, &BOUNDS),
            HostAction::ReleaseGrabAndMoveWindow { .. }
        ));
        check_no_evaluation(&mut runtime, &mut window);
    }
}

#[test]
fn live_confirmed_autonomous_timeout_continues_and_visibility_fence_retires_the_next_step() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let target = begin_step(&mut runtime, &mut window, now);
    let settled = runtime.confirmation_deadline.unwrap();
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || settled,
            || Ok((target, Size::new(160, 160))),
            |_| panic!("success must preserve pointer state"),
        )
        .unwrap();
    assert_eq!(state(&runtime).deadline(), Some(settled + PERIOD));
    check_no_evaluation(&mut runtime, &mut window);

    assert!(runtime
        .service_ground_step_with(&mut window, || settled + PERIOD, record_request)
        .unwrap());
    runtime
        .fence_visibility_input_with(&mut window, || Ok(8), |_, _| Ok(()), |_| unreachable!())
        .unwrap();
    assert!(runtime.visibility_dispatch_eligible());
    assert!(!runtime.ordinary_target_pending(&window));
    assert!(!runtime.ground_eligible(&window, true, false));
    assert_eq!(state(&runtime).deadline(), None);
    assert!(state(&runtime).needs_evaluation());
}

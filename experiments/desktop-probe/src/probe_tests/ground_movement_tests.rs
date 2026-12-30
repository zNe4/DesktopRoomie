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
    runtime
        .settle_ordinary_notification(window, outcome, pending, now)
        .unwrap()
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
    runtime
        .settle_ordinary_notification(
            &window,
            ConfigureReconciliation::InFlightCatchUp {
                confirmed: window.confirmed_origin(),
                remaining_in_flight: 1,
            },
            true,
            now + PERIOD * 2,
        )
        .unwrap();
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
    runtime
        .body_press_with(
            &mut window,
            &event,
            1,
            false,
            || now + PERIOD,
            |_, _| panic!("chord must not query origin"),
            |_, _| panic!("chord must not acquire"),
            None,
        )
        .unwrap();
    assert_eq!(runtime.final_target, Some(old_target));
    event.state = KeyButMask::default();
    let root = Point::new(115, 117);
    runtime
        .body_press_with(
            &mut window,
            &event,
            1,
            false,
            || now + PERIOD,
            |runtime, window| {
                assert!(runtime.pending_move.is_none());
                assert!(runtime.final_target.is_none());
                assert!(runtime.confirmation_deadline.is_none());
                assert!(!runtime.movement_owner.periodic());
                assert!(!runtime.ordinary_target_pending(window));
                assert!(window.in_flight_moves.is_empty());
                assert!(state(runtime).deadline().is_none());
                assert!(state(runtime).needs_evaluation());
                Ok(old_target)
            },
            |window, time| {
                assert!(window.in_flight_moves.is_empty());
                assert_eq!(time, event.time);
                Ok((GrabStatus::SUCCESS, 1))
            },
            None,
        )
        .unwrap();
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
    runtime
        .body_press_with(
            &mut window,
            &event,
            1,
            false,
            || now + PERIOD,
            |_, _| panic!("right press must not query origin"),
            |_, _| panic!("right press tracks an automatic capture"),
            None,
        )
        .unwrap();
    assert!(!runtime.ground_owns_motion());
    assert!(!runtime.ordinary_target_pending(&window));
    assert!(state(&runtime).needs_evaluation());
    assert!(matches!(
        runtime.interaction.state(),
        InteractionState::RightPressed { .. }
    ));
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
        runtime
            .body_press_with(
                &mut window,
                &event,
                1,
                false,
                || now + PERIOD,
                |_, _| Ok(origin),
                |_, _| Ok((GrabStatus::SUCCESS, 1)),
                None,
            )
            .unwrap();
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
        runtime.pointer.release_with(|| Ok(())).unwrap();
        runtime.safety.clear();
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
        runtime
            .body_press_with(
                &mut window,
                &event,
                1,
                false,
                || now + PERIOD,
                |_, _| Ok(floor),
                |_, _| {
                    Ok((
                        if disposition == "denied" {
                            GrabStatus::ALREADY_GRABBED
                        } else {
                            GrabStatus::SUCCESS
                        },
                        1,
                    ))
                },
                None,
            )
            .unwrap();
        if disposition != "denied" {
            // The existing release assertion checks pure completion. Settle
            // the native test tracker before admitting the next fixture press.
            if disposition == "cancelled" {
                runtime
                    .cancel_with(&mut window, |pointer| {
                        pointer.release_with(|| Ok(())).map(|_| ())
                    })
                    .unwrap();
            } else {
                runtime.pointer.release_with(|| Ok(())).unwrap();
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

#[test]
fn denied_and_nonadmitted_presses_have_distinct_ground_effects() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let target = begin_step(&mut runtime, &mut window, now);
    let original = press(window.window, 1);
    for (event, right_cancelled) in [
        (
            ButtonPressEvent {
                response_type: 0x84,
                ..original
            },
            false,
        ),
        (
            ButtonPressEvent {
                same_screen: false,
                ..original
            },
            false,
        ),
        (
            ButtonPressEvent {
                root: 2,
                ..original
            },
            false,
        ),
        (
            ButtonPressEvent {
                event_x: -1,
                ..original
            },
            false,
        ),
        (
            ButtonPressEvent {
                detail: 2,
                ..original
            },
            false,
        ),
        (
            ButtonPressEvent {
                detail: 3,
                ..original
            },
            true,
        ),
    ] {
        runtime
            .body_press_with(
                &mut window,
                &event,
                1,
                right_cancelled,
                || now + PERIOD,
                |_, _| panic!("nonadmitted press must not query origin"),
                |_, _| panic!("nonadmitted press must not acquire"),
                None,
            )
            .unwrap();
        assert!(runtime.ground_owns_motion());
        assert_eq!(runtime.final_target, Some(target));
        assert!(!state(&runtime).needs_evaluation());
    }
    runtime
        .body_press_with(
            &mut window,
            &original,
            1,
            false,
            || now + PERIOD,
            |runtime, window| {
                assert!(!runtime.ground_owns_motion());
                assert!(!runtime.ordinary_target_pending(window));
                Ok(target)
            },
            |window, _| {
                assert!(window.in_flight_moves.is_empty());
                Ok((GrabStatus::ALREADY_GRABBED, 1))
            },
            None,
        )
        .unwrap();
    assert!(runtime.interaction.is_idle());
    assert!(!runtime.pointer.is_grabbed());
    assert!(runtime.safety.deadline.is_none());
    assert!(state(&runtime).needs_evaluation());
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(target),
        now
    ));
    check_no_evaluation(&mut runtime, &mut window);
}

#[test]
fn ordinary_layout_keeps_safe_pending_ground_motion_or_retires_it_on_change() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    let target = begin_step(&mut runtime, &mut window, now);
    let mut area = Rect::new(0, 0, 360, 360);
    let mut bounds = BOUNDS;
    let mut current_desktop = 0;
    let mut placement = LayoutPlacement {
        area: &mut area,
        bounds: &mut bounds,
        current_desktop: &mut current_desktop,
        ground_motion: true,
    };
    let size = runtime.committed_size().unwrap();
    runtime.apply_layout_bounds(&mut window, &mut placement, BOUNDS, 0);
    assert_eq!(runtime.final_target, Some(target));
    assert!(layout_geometry_safe(
        Rect::new(target.x, target.y, size.width, size.height),
        size,
        placement.bounds
    ));
    assert!(!layout_geometry_safe(
        Rect::new(target.x, target.y, size.width + 1, size.height),
        size,
        placement.bounds
    ));
    assert!(!layout_geometry_safe(
        Rect::new(-1, target.y, size.width, size.height),
        size,
        placement.bounds
    ));

    runtime.apply_layout_bounds(
        &mut window,
        &mut placement,
        ValidOriginBounds::new(0, 190, 0, 190),
        0,
    );
    assert!(!runtime.ordinary_target_pending(&window));
    assert!(!runtime.ground_owns_motion());
    assert!(state(&runtime).needs_evaluation());
    assert_eq!(*placement.bounds, ValidOriginBounds::new(0, 190, 0, 190));
}

#[test]
fn dispatch_distinguishes_layout_unmap_and_unrelated_messages_from_manual_interruption() {
    use x11rb::protocol::xproto::{
        ClientMessageData, ClientMessageEvent, ConfigureNotifyEvent, UnmapNotifyEvent,
        CLIENT_MESSAGE_EVENT, CONFIGURE_NOTIFY_EVENT,
    };
    let window = crate::tests::test_window().window;
    let unmap = Event::UnmapNotify(UnmapNotifyEvent {
        response_type: 0x80,
        sequence: 0,
        event: window,
        window,
        from_configure: false,
    });
    let unrelated = Event::ClientMessage(ClientMessageEvent {
        response_type: CLIENT_MESSAGE_EVENT,
        format: 32,
        sequence: 0,
        window,
        type_: 99,
        data: ClientMessageData::from([0_u32; 5]),
    });
    let layout = Event::ConfigureNotify(ConfigureNotifyEvent {
        response_type: CONFIGURE_NOTIFY_EVENT,
        ..Default::default()
    });
    for (event, layout) in [(unmap, false), (unrelated, false), (layout, true)] {
        assert!(matches!(
            movement_interruption(&event, window, false, layout, false, true),
            MovementInterruption::CancelGesture
        ));
        assert!(matches!(
            movement_interruption(&event, window, false, layout, true, true),
            MovementInterruption::Flush
        ));
    }
    let right = Event::ButtonPress(press(window, 3));
    assert!(matches!(
        movement_interruption(&right, window, false, false, false, true),
        MovementInterruption::Flush
    ));
    assert!(matches!(
        movement_interruption(&right, window, true, false, false, true),
        MovementInterruption::CancelGesture
    ));
}

#[test]
fn owner_dispatch_keeps_press_retirement_and_layout_order() {
    let source = include_str!("../lib.rs")
        .split("fn run_probe(")
        .nth(1)
        .unwrap();
    let admit = source.find("runtime.body_press_with(").unwrap();
    let stale = source
        .find("!runtime.interaction.accepts_gesture_time(ev.time)")
        .unwrap();
    let layout = source.find("runtime.refresh_ordinary_layout(").unwrap();
    let interruption = source
        .find("runtime_movement::movement_interruption(")
        .unwrap();
    assert!(stale < interruption && interruption < layout && layout < admit);
    let selection = &source[admit..];
    let origin = selection
        .find("window.query_actual_root_origin(conn, root)")
        .unwrap();
    let capture = selection
        .find("grab_pointer(conn, window.window, time)")
        .unwrap();
    let release = selection.find("Event::ButtonRelease").unwrap();
    assert!(origin < capture && capture < release);
    let body = include_str!("../runtime_input.rs");
    let retire = body.find("self.interrupt_ground(window)").unwrap();
    let left_read = body.find("query_origin(self, window)?").unwrap();
    let right_acquire = body.find("self.pointer.track_automatic_right()?").unwrap();
    assert!(retire < left_read && retire < right_acquire);
    let unavailable = source
        .find(
            "runtime.native_unavailable(conn, window)?;
                continue;
            }
            let right_cancelled",
        )
        .unwrap();
    assert!(unavailable < stale);
}

fn enable_intent(runtime: &mut ProbeRuntime) {
    runtime.intent = Some(intentional::Intentional::new(
        Some(100.0),
        PERIOD,
        direct::Capabilities {
            held: Vec::new(),
            walk_edges_per_second: Some(0.5),
            posture: None,
            pet: None,
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            transitions: false,
            overlay_channels: 0,
            pose_transitions: crate::direct::PoseTransitions::NONE,
            pose_channels: direct::PoseChannels::NONE,
            physical: crate::direct::Physical::NONE,
            attention: None,
            regions: 0,
            poke_regions: false,
            pet_regions: false,
        },
        0,
    ));
}

fn return_selection(runtime: &mut ProbeRuntime, pose_time: Duration, now: Instant) -> direct::Pose {
    let state = runtime.intent.as_mut().unwrap();
    let sample = state.sample(pose_time, PERIOD).unwrap();
    state.returned(sample, pose_time, now).unwrap();
    sample.pose
}

#[test]
fn plane_directed_step_defers_stop_through_successful_live_confirmation() {
    use std::io::Write;
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    runtime.ground = None;
    enable_intent(&mut runtime);
    let (input, mut writer) = developer_input::tests::pipe_controller();
    runtime.developer_input = Some(input);
    let origin = window.confirmed_origin();
    let target = Point::new(origin.x + 10, origin.y);
    writeln!(writer, "walk {} {}\nstop\nturn left", target.x, target.y).unwrap();
    assert!(runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap());
    assert!(runtime.settled_movement_ready(&window, true, false));
    assert!(!runtime.ground_eligible(&window, true, false));
    assert!(!runtime
        .service_directed_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap());
    assert_eq!(
        return_selection(&mut runtime, PERIOD, now),
        direct::Pose::Walk
    );
    assert_eq!(
        runtime.intent.as_mut().unwrap().deadline(),
        Some(now + PERIOD)
    );
    assert!(runtime
        .service_directed_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap());
    assert_eq!(runtime.final_target, Some(target));
    assert!(!runtime.frame_eligible(&window, false));
    let deadline = runtime.confirmation_deadline.unwrap();
    assert!(runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap());
    assert_eq!(runtime.developer_interest(true), (None, false));
    assert!(!runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap());
    let size = runtime.committed_size().unwrap();
    runtime
        .settle_ordinary_notification(
            &window,
            ConfigureReconciliation::InFlightCatchUp {
                confirmed: origin,
                remaining_in_flight: 1,
            },
            true,
            now + PERIOD * 2,
        )
        .unwrap();
    assert_eq!(runtime.confirmation_deadline, Some(deadline));
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || deadline,
            || Ok((target, size)),
            |_| panic!("matching live geometry preserves input obligations"),
        )
        .unwrap();
    assert!(runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap());
    assert!(!runtime.intent.as_ref().unwrap().walking());
    assert!(runtime.developer_interest(true).1);
    assert!(!runtime
        .service_directed_step_with(&mut window, || deadline + PERIOD, record_request)
        .unwrap());
    assert_eq!(
        return_selection(&mut runtime, PERIOD * 2, deadline),
        direct::Pose::Idle
    );
    assert!(runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap());
}

#[test]
fn failed_directed_step_rejects_deferred_line_and_requires_matching_idle_restore() {
    use std::io::Write;
    for live_expiry in [false, true] {
        let now = Instant::now();
        let (mut runtime, mut window) = setup(now);
        runtime.ground = None;
        enable_intent(&mut runtime);
        let (input, mut writer) = developer_input::tests::pipe_controller();
        runtime.developer_input = Some(input);
        let origin = window.confirmed_origin();
        let target = Point::new(origin.x + 40, origin.y);
        writeln!(writer, "walk {} {}\nstop", target.x, target.y).unwrap();
        runtime
            .service_developer_input(&window, BOUNDS, false)
            .unwrap();
        return_selection(&mut runtime, PERIOD, now);
        assert!(runtime
            .service_directed_step_with(&mut window, || now + PERIOD, record_request)
            .unwrap());
        let requested = window.requested_origin();
        runtime
            .service_developer_input(&window, BOUNDS, false)
            .unwrap();
        assert!(runtime.intent.as_ref().unwrap().has_deferred());
        let size = runtime.committed_size().unwrap();
        let deadline = runtime.confirmation_deadline.unwrap();
        let foreign = Point::new(origin.x + 1, origin.y + 1);
        if live_expiry {
            runtime
                .check_confirmation_timeout_with(
                    &mut window,
                    || deadline,
                    || Ok((foreign, size)),
                    |_| Ok(()),
                )
                .unwrap();
        } else {
            assert_eq!(
                notify(&mut runtime, &mut window, foreign, deadline),
                Some("WM movement mismatch")
            );
            runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
        }
        assert!(!runtime.intent.as_ref().unwrap().has_deferred());
        assert!(!runtime.intent.as_ref().unwrap().walking());
        let host = runtime.semantic_admission(&window, BOUNDS, false);
        let intent = runtime.intent.as_ref().unwrap();
        assert_eq!(
            intent.validate(
                intentional::Command::Stop,
                intentional::ActionOrigin::Developer,
                host
            ),
            Err(intentional::Rejection::Busy)
        );
        assert_eq!(
            intent.sample(PERIOD, Duration::ZERO).unwrap().pose,
            direct::Pose::Walk
        );
        let _ = notify(&mut runtime, &mut window, requested, deadline);
        assert!(!runtime
            .service_directed_step_with(&mut window, || deadline + PERIOD, record_request)
            .unwrap());
        assert_eq!(
            return_selection(&mut runtime, PERIOD * 2, deadline),
            direct::Pose::Idle
        );
        let host = runtime.semantic_admission(&window, BOUNDS, false);
        assert!(runtime
            .intent
            .as_ref()
            .unwrap()
            .validate(
                intentional::Command::Stop,
                intentional::ActionOrigin::Developer,
                host
            )
            .is_ok());
    }
}

#[test]
fn only_deliberate_drag_can_rearm_refused_ground_after_directed_confirmation() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    enable_intent(&mut runtime);
    let floor = Point::new(40, BOUNDS.max_y);
    window.confirmed_origin = floor;
    window.requested_origin = floor;
    runtime.observed(&window);
    runtime.ground.as_mut().unwrap().refuse();
    let target = Point::new(50, floor.y);
    let host = runtime.semantic_admission(&window, BOUNDS, false);
    runtime
        .intent
        .as_mut()
        .unwrap()
        .admit(
            intentional::Command::Walk(target),
            intentional::ActionOrigin::Developer,
            host,
            &mut crate::intentional::no_reactions,
        )
        .unwrap();
    return_selection(&mut runtime, PERIOD, now);
    runtime
        .service_directed_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap();
    let deadline = runtime.confirmation_deadline.unwrap();
    let size = runtime.committed_size().unwrap();
    runtime
        .check_confirmation_timeout_with(
            &mut window,
            || deadline,
            || Ok((target, size)),
            |_| panic!("confirmed without cleanup"),
        )
        .unwrap();
    runtime.ground_evaluation_needed();
    assert!(!state(&runtime).needs_evaluation());
    runtime.intent.as_mut().unwrap().settle_arrival().unwrap();
    return_selection(&mut runtime, PERIOD * 2, deadline);
    runtime.finish_drag_placement(&window, target, deadline);
    assert!(state(&runtime).needs_evaluation());
}

#[test]
fn physical_retirement_rejects_deferred_line_and_late_notification_cannot_revive_walk() {
    use std::io::Write;
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    runtime.ground = None;
    enable_intent(&mut runtime);
    let (input, mut writer) = developer_input::tests::pipe_controller();
    runtime.developer_input = Some(input);
    let origin = window.confirmed_origin();
    let target = Point::new(origin.x + 40, origin.y);
    writeln!(writer, "walk {} {}\nstop", target.x, target.y).unwrap();
    runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap();
    return_selection(&mut runtime, PERIOD, now);
    runtime
        .service_directed_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap();
    let requested = window.requested_origin();
    runtime
        .service_developer_input(&window, BOUNDS, false)
        .unwrap();
    assert!(runtime.intent.as_ref().unwrap().has_deferred());
    runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
    assert!(!runtime.intent.as_ref().unwrap().has_deferred());
    assert!(!runtime.intent.as_ref().unwrap().walking());
    let _ = notify(&mut runtime, &mut window, requested, now + PERIOD * 2);
    assert!(!runtime
        .service_directed_step_with(&mut window, || now + PERIOD * 3, record_request)
        .unwrap());
    assert_eq!(
        return_selection(&mut runtime, PERIOD * 2, now + PERIOD * 3),
        direct::Pose::Idle
    );
}

#[test]
fn unexpected_live_origin_between_directed_requests_retires_the_old_path() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    runtime.ground = None;
    enable_intent(&mut runtime);
    let origin = window.confirmed_origin();
    let target = Point::new(origin.x + 40, origin.y);
    let host = runtime.semantic_admission(&window, BOUNDS, false);
    runtime
        .intent
        .as_mut()
        .unwrap()
        .admit(
            intentional::Command::Walk(target),
            intentional::ActionOrigin::Developer,
            host,
            &mut crate::intentional::no_reactions,
        )
        .unwrap();
    return_selection(&mut runtime, PERIOD, now);
    assert!(runtime
        .service_directed_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap());
    let requested = window.requested_origin();
    assert_eq!(
        notify(&mut runtime, &mut window, requested, now + PERIOD),
        None
    );
    assert!(!runtime.ordinary_target_pending(&window));
    let foreign = Point::new(requested.x, requested.y + 1);
    let size = runtime.committed_size().unwrap();
    let reconciliation = window.reconcile_live_observation(foreign, size);
    assert_eq!(
        runtime
            .settle_ordinary_notification(&window, reconciliation, false, now + PERIOD)
            .unwrap(),
        Some("WM movement mismatch")
    );
    runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
    assert!(!runtime.intent.as_ref().unwrap().walking());
    assert_eq!(window.confirmed_origin(), foreign);
    assert!(!runtime
        .service_directed_step_with(&mut window, || now + PERIOD * 2, record_request)
        .unwrap());
    assert_eq!(
        return_selection(&mut runtime, PERIOD * 2, now + PERIOD * 2),
        direct::Pose::Idle
    );
}

#[test]
fn semantic_redundant_layout_retention_requires_a_walk_and_settled_obligations() {
    use x11rb::protocol::xproto::ConfigureNotifyEvent;

    let now = Instant::now();
    let (mut runtime, window) = setup(now);
    runtime.ground = None;
    let event = Event::ConfigureNotify(ConfigureNotifyEvent {
        window: window.window,
        ..Default::default()
    });
    let classify = |runtime: &ProbeRuntime| {
        movement_interruption(
            &event,
            window.window,
            false,
            true,
            runtime.ground_owns_motion(),
            true,
        )
    };
    let ordinary = |runtime: &ProbeRuntime| {
        assert!(!runtime.ground_owns_motion());
        assert!(matches!(
            classify(runtime),
            MovementInterruption::CancelGesture
        ));
    };
    ordinary(&runtime);

    let enable = |runtime: &mut ProbeRuntime| {
        runtime.intent = Some(intentional::Intentional::new(
            Some(100.0),
            PERIOD,
            direct::Capabilities {
                held: Vec::new(),
                walk_edges_per_second: Some(0.5),
                posture: None,
                pet: Some(PERIOD),
                reactions: false,
                idle_cue_standing: false,
                idle_cue_sitting: false,
                seated_pet: false,
                standing_pet: false,
                stroke_pet: false,
                sustained_pet: false,
                slow_stroke_standing: false,
                slow_stroke_sitting: false,
                transitions: false,
                overlay_channels: 0,
                pose_transitions: crate::direct::PoseTransitions::NONE,
                pose_channels: direct::PoseChannels::NONE,
                physical: crate::direct::Physical::NONE,
                attention: None,
                regions: 0,
                poke_regions: false,
                pet_regions: false,
            },
            0,
        ));
    };
    enable(&mut runtime);
    ordinary(&runtime);
    let host = runtime.semantic_admission(&window, BOUNDS, false);
    runtime
        .intent
        .as_mut()
        .unwrap()
        .admit(
            intentional::Command::Pet,
            intentional::ActionOrigin::Developer,
            host,
            &mut crate::intentional::no_reactions,
        )
        .unwrap();
    assert_eq!(
        return_selection(&mut runtime, PERIOD, now),
        direct::Pose::Pet
    );
    ordinary(&runtime);

    enable(&mut runtime);
    let host = runtime.semantic_admission(&window, BOUNDS, false);
    let origin = window.confirmed_origin();
    let walk = intentional::Command::Walk(Point::new(origin.x + 10, origin.y));
    runtime
        .intent
        .as_mut()
        .unwrap()
        .admit(
            walk,
            intentional::ActionOrigin::Developer,
            host,
            &mut crate::intentional::no_reactions,
        )
        .unwrap();
    assert_eq!(
        return_selection(&mut runtime, PERIOD, now),
        direct::Pose::Walk
    );
    assert!(runtime.input_obligations_settled());
    assert!(runtime.ground_owns_motion());
    assert!(matches!(classify(&runtime), MovementInterruption::Flush));

    runtime.pending_move = Some(origin);
    assert!(!runtime.input_obligations_settled());
    ordinary(&runtime);
}

#[test]
fn daily_pause_retires_late_step_preserves_drag_allows_pet_and_resumes_fresh() {
    let t = Instant::now();
    let (mut r, mut w) = setup(t);
    r.preferences = Some(settings::Preferences::load(
        std::env::temp_dir().join("missing-roomie-drag/settings.conf"),
        false,
    ));
    let late = begin_step(&mut r, &mut w, t);
    r.pause_movement(&mut w, true).unwrap();
    let later = t + Duration::from_secs(20);
    notify(&mut r, &mut w, late, later);
    assert!(!r.ground_eligible(&w, true, false));
    assert!(!r.settled_movement_ready(&w, true, false));
    assert!(!snapshot(&mut r, &mut w, BOUNDS, Some(late), later));
    assert_eq!(state(&r).deadline(), None);
    assert!(!r
        .service_ground_step_with(&mut w, || later, record_request)
        .unwrap());
    assert!(!r
        .service_directed_step_with(&mut w, || later, record_request)
        .unwrap());
    let manual = Point::new(110, 130);
    let event = press(w.window, 1);
    r.body_press_with(
        &mut w,
        &event,
        1,
        false,
        || later,
        |_, window| Ok(window.confirmed_origin()),
        |_, _| Ok((GrabStatus::SUCCESS, 1)),
        None,
    )
    .unwrap();
    let origin = w.confirmed_origin();
    let pointer = Point::new(
        i32::from(event.root_x) + manual.x - origin.x,
        i32::from(event.root_y) + manual.y - origin.y,
    );
    assert_eq!(
        r.interaction.handle_motion(pointer, 101, &BOUNDS),
        HostAction::MoveWindow { target: manual }
    );
    record_request(&mut w, manual).unwrap();
    r.confirmation_deadline = Some(later + CONFIRMATION_TIMEOUT);
    r.direct.as_mut().unwrap().request_redraw(later);
    assert!(r.frame_eligible(&w, false));
    assert_eq!(r.direct_service_at(&w, false, later), Some(later));
    assert!(!r.ground_eligible(&w, true, false));
    assert!(!r.settled_movement_ready(&w, true, false));
    assert_eq!(r.drag_save, None);
    assert_eq!(
        r.interaction
            .handle_left_release_on_body(pointer, false, 102, &BOUNDS),
        HostAction::ReleaseGrabAndMoveWindow {
            time: 102,
            target: manual
        }
    );
    r.pointer.release_with(|| Ok(())).unwrap();
    r.safety.clear();
    r.finish_drag_placement(&w, manual, later);
    assert!(!r.frame_eligible(&w, false));
    assert_eq!(r.direct_service_at(&w, false, later), None);
    r.pause_movement(&mut w, true).unwrap();
    assert!(r.confirmation_deadline.is_some());
    assert_eq!(r.drag_save, None);
    assert_eq!(notify(&mut r, &mut w, manual, later), None);
    assert_eq!(r.drag_save.take(), Some(manual));
    assert!(r.frame_eligible(&w, false));
    assert_eq!(r.direct_service_at(&w, false, later), Some(later));
    notify(&mut r, &mut w, manual, later);
    assert_eq!(r.drag_save, None);
    let admission = r.semantic_admission(&w, BOUNDS, false);
    let intent = intentional::Intentional::new(
        Some(100.),
        PERIOD,
        direct::Capabilities {
            held: Vec::new(),
            walk_edges_per_second: Some(0.5),
            posture: None,
            pet: Some(PERIOD),
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            transitions: false,
            overlay_channels: 0,
            pose_transitions: crate::direct::PoseTransitions::NONE,
            pose_channels: direct::PoseChannels::NONE,
            physical: crate::direct::Physical::NONE,
            attention: None,
            regions: 0,
            poke_regions: false,
            pet_regions: false,
        },
        0,
    );
    assert!(intent
        .validate(
            intentional::Command::Pet,
            intentional::ActionOrigin::Developer,
            admission
        )
        .is_ok());
    assert!(intent
        .validate(
            intentional::Command::Walk(manual),
            intentional::ActionOrigin::Developer,
            admission
        )
        .is_err());
    r.pause_movement(&mut w, false).unwrap();
    assert!(snapshot(&mut r, &mut w, BOUNDS, Some(manual), later));
    assert_eq!(state(&r).deadline(), Some(later + PERIOD));
    r.ground.as_mut().unwrap().refuse();
    r.pause_movement(&mut w, true).unwrap();
    r.pause_movement(&mut w, false).unwrap();
    assert!(!state(&r).needs_evaluation());
}

#[test]
fn daily_reservation_blocks_new_gestures_actions_and_ground_even_between_steps() {
    let t = Instant::now();
    let (mut runtime, mut window) = setup(t);
    assert!(runtime.accepts_input());
    runtime.startup = Some(Startup {
        deadline: t + Duration::from_millis(4500),
        layer: None,
        workspace: Some(2),
    });
    assert!(!runtime.accepts_input());
    assert!(!runtime.semantic_admission(&window, BOUNDS, false).ready);
    assert!(!runtime.ground_eligible(&window, true, false));
    assert!(!runtime.settled_movement_ready(&window, true, false));
    assert!(!snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(Point::new(0, 0)),
        t
    ));
    assert_eq!(state(&runtime).deadline(), None);
    runtime.startup = None;
    assert!(runtime.accepts_input());
}

#[test]
fn daily_developer_forced_busy_character_and_paused_walk() {
    use std::io::Write;
    let t = Instant::now();
    let (mut r, mut w) = setup(t);
    r.ground = None;
    enable_intent(&mut r);
    let mut owner = ControlWindow::daily_test_owner();
    let (input, mut writer) = developer_input::tests::pipe_controller();
    r.developer_input = Some(input);
    r.preferences = Some(settings::Preferences::load(
        std::env::temp_dir().join("missing-roomie-character/settings.conf"),
        false,
    ));
    r.preferences.as_mut().unwrap().forced = Some(control::Command::LayerAbove);
    writeln!(
        writer,
        "layer normal\nlayer normal\nlayer normal\nlayer normal"
    )
    .unwrap();
    assert!(r
        .developer_turn(&w, BOUNDS, false, Some(&mut owner), None)
        .unwrap());
    assert!(owner.active().is_none());
    r.preferences.as_mut().unwrap().character();
    r.startup = Some(Startup {
        deadline: t + Duration::from_secs(1),
        layer: None,
        workspace: Some(2),
    });
    assert!(r
        .developer_turn(&w, BOUNDS, false, Some(&mut owner), None)
        .unwrap());
    assert!(owner.active().is_none());
    r.startup = None;
    assert!(r
        .developer_turn(&w, BOUNDS, false, Some(&mut owner), None)
        .unwrap());
    let original = *owner.active().unwrap();
    assert_eq!(original.origin, control::Origin::Character);
    assert_eq!(original.command, control::Command::LayerNormal);
    assert!(r
        .developer_turn(&w, BOUNDS, true, Some(&mut owner), None)
        .unwrap());
    assert!(r
        .daily_menu(&mut owner, &mut w, MenuOutcome::SetLayer(Layer::Below))
        .unwrap());
    assert_eq!(owner.active(), Some(&original));
    assert_eq!(r.preferences.as_ref().unwrap().forced, None);
    let mut owner = ControlWindow::daily_test_owner();
    let origin = w.confirmed_origin();
    writeln!(writer, "walk {} {}", origin.x + 10, origin.y).unwrap();
    assert!(r
        .developer_turn(&w, BOUNDS, false, Some(&mut owner), None)
        .unwrap());
    assert_eq!(return_selection(&mut r, PERIOD, t), direct::Pose::Walk);
    assert!(r
        .service_directed_step_with(&mut w, || t + PERIOD, record_request)
        .unwrap());
    let late = r.final_target.unwrap();
    r.pause_movement(&mut w, true).unwrap();
    notify(&mut r, &mut w, late, t + PERIOD);
    r.pause_movement(&mut w, false).unwrap();
    let intent = r.intent.as_mut().unwrap();
    assert!(!intent.walking() && !intent.has_deferred());
    assert_eq!(intent.deadline(), None);
    assert!(!r
        .service_directed_step_with(&mut w, || t + Duration::from_secs(1), record_request)
        .unwrap());
}

#[path = "c5_tests.rs"]
mod c5_tests;

#[test]
fn physical_fall_cuts_authored_transitions_except_an_active_held_release() {
    use crate::direct::{PerformanceTransitions, PoseTransitions};
    use crate::intentional::{ActionOrigin, Command, Intentional};
    let now = Instant::now();
    // An unseen turn ends the release, so the fall then cuts as usual.
    let [a, b] = crate::conformance_tests::two_carries();
    for (releasing, turned, held) in [
        (false, false, a),
        (true, false, a),
        (true, false, b),
        (true, true, b),
    ] {
        let (mut runtime, mut window) = setup(now);
        let live = window.confirmed_origin();
        let settings = PerformanceTransitions {
            entry_ms: Some(500),
            exit_ms: Some(500),
        };
        let duration = Duration::from_millis(500);
        let caps = direct::Capabilities {
            held: vec![a, b],
            walk_edges_per_second: Some(0.5),
            posture: None,
            pet: Some(duration),
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            transitions: true,
            overlay_channels: 0,
            pose_channels: direct::PoseChannels::NONE,
            pose_transitions: PoseTransitions {
                idle: settings,
                pet: settings,
                ..PoseTransitions::NONE
            },
            physical: crate::direct::Physical::NONE,
            attention: None,
            regions: 0,
            poke_regions: false,
            pet_regions: false,
        };
        runtime.intent =
            Some(Intentional::new(Some(100.), PERIOD, caps.clone(), 0).with_transitions(duration));
        let host = runtime.semantic_admission(&window, BOUNDS, false);
        let commit = |intent: &mut Intentional, t| {
            let sample = intent.sample(t, PERIOD).unwrap();
            intent.returned(sample, t, now).unwrap();
            sample
        };
        let intent = runtime.intent.as_mut().unwrap();
        commit(intent, PERIOD);
        if releasing {
            intent.acquire(held.handle).unwrap();
            assert_eq!(commit(intent, PERIOD * 2).transition, None);
            intent.release_grip().unwrap();
            let first = commit(intent, PERIOD * 3);
            assert_eq!(first.pin_weight(), Some(1_000_000));
            if turned {
                let host = intentional::Admission {
                    ground: false,
                    ..host
                };
                intent
                    .admit(
                        Command::Turn(direct::Facing::Right),
                        ActionOrigin::Developer,
                        host,
                        &mut intentional::no_reactions,
                    )
                    .unwrap();
                assert!(!intent.exiting());
            }
        } else {
            // Seed a visible popup pose before the ground evaluation.
            let host = intentional::Admission {
                ground: false,
                ..host
            };
            intent
                .admit(
                    Command::Pet,
                    ActionOrigin::Popup,
                    host,
                    &mut intentional::no_reactions,
                )
                .unwrap();
            assert!(commit(intent, PERIOD * 2).transition.is_some());
            assert!(commit(intent, PERIOD * 3).transition.is_some());
        }
        runtime.ground_evaluation_needed();
        assert!(snapshot(&mut runtime, &mut window, BOUNDS, Some(live), now));
        assert!(state(&runtime).falling());
        let frame = commit(runtime.intent.as_mut().unwrap(), PERIOD * 4);
        assert_eq!(frame.pose, direct::Pose::Idle);
        assert_eq!(frame.facing, direct::Facing::Left);
        assert_eq!(frame.transition.is_some(), releasing && !turned);
        assert_eq!(frame.pin_weight().is_some(), releasing && !turned);
        let shown = crate::conformance_tests::check_held(&caps, &frame);
        assert_eq!(shown, (releasing && !turned).then_some(held.handle));
    }
}

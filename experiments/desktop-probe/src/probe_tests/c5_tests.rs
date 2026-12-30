use super::*;
use crate::intentional::{ActionOrigin, AdmitOutcome, Command, Rejection, Terminal};
use crate::interaction::MenuItem;
use x11rb::protocol::xproto::{EnterNotifyEvent, MotionNotifyEvent, NotifyMode};

fn semantic(now: Instant) -> (ProbeRuntime, ManagedProbeWindow) {
    let (mut runtime, window) = setup(now);
    runtime.ground = None;
    runtime.pet_stroke = Some(pet_gesture::PetStroke::new(380));
    runtime.intent = Some(intentional::Intentional::new(
        Some(100.0),
        PERIOD,
        direct::Capabilities {
            held: Vec::new(),
            walk_edges_per_second: Some(0.5),
            posture: Some(direct::PostureDurations {
                sit_down: Some(PERIOD),
                stand_up: Some(PERIOD),
            }),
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
    (runtime, window)
}

fn admit(
    runtime: &mut ProbeRuntime,
    window: &ManagedProbeWindow,
    command: Command,
    source: ActionOrigin,
) -> u64 {
    let host = runtime.settled_semantic_admission(window, BOUNDS, false);
    let AdmitOutcome::Accepted(id) = runtime
        .intent
        .as_mut()
        .unwrap()
        .admit(command, source, host, &mut crate::intentional::no_reactions)
        .unwrap()
    else {
        panic!("expected action admission")
    };
    if let Some(routine) = &mut runtime.brain.routine {
        if source == ActionOrigin::Routine {
            routine.accepted(id, command);
        }
    }
    id
}

fn open_popup(runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow, now: Instant) {
    runtime
        .body_press_with(
            window,
            &press(window.window, 3),
            1,
            false,
            || now,
            |_, _| panic!("right press must not query origin"),
            |_, _| panic!("right opening uses automatic capture"),
            None,
        )
        .unwrap();
    let root = Point::new(115, 117);
    assert_eq!(
        runtime
            .interaction
            .handle_opening_release(3, 200, 0, root, true),
        HostAction::OpeningFinished {
            time: 200,
            anchor: Some(root)
        }
    );
    runtime.pointer.automatic_right_finished().unwrap();
    runtime.menu_generation += 1;
    let popup = MenuPopup::test_popup(10, runtime.menu_generation);
    assert_eq!(
        runtime
            .acquire_menu_with(popup, root, || Ok((GrabStatus::SUCCESS, 2)))
            .unwrap(),
        GrabStatus::SUCCESS
    );
}

fn select(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    item: MenuItem,
    now: Instant,
) -> MenuOutcome {
    open_popup(runtime, window, now);
    select_open_popup(runtime, window, item)
}

fn select_open_popup(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    item: MenuItem,
) -> MenuOutcome {
    let hit = item.hit();
    runtime.interaction.menu_press(1, hit, 201, 0);
    let HostAction::CloseMenu { outcome, .. } = runtime.interaction.menu_release(1, hit, 202, 0)
    else {
        panic!("menu selection must close")
    };
    assert!(!runtime
        .complete_menu_with(
            window,
            outcome,
            |pointer| pointer.release_with(|| Ok(())).map(|_| ()),
            |_| Ok(()),
            |_, _| panic!("no layer action"),
        )
        .unwrap());
    assert!(runtime.input_obligations_settled());
    outcome
}

#[test]
fn admitted_manual_finite_actions_return_during_capture_and_stale_popup_row_is_revalidated() {
    use direct::Pose;

    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    let mut pose_time = Duration::ZERO;
    for (command, finite, terminal, popup) in [
        (Command::Pet, Pose::Pet, Pose::Idle, false),
        (Command::Sit, Pose::SitDown, Pose::Sitting, true),
        (Command::Stand, Pose::StandUp, Pose::Idle, false),
    ] {
        admit(&mut runtime, &window, command, ActionOrigin::Popup);
        if popup {
            assert!(runtime
                .intent
                .as_ref()
                .unwrap()
                .menu_items()
                .contains(&Some(MenuItem::Sit)));
            open_popup(&mut runtime, &mut window, now);
        } else {
            let event = press(window.window, 1);
            runtime
                .body_press_with(
                    &mut window,
                    &event,
                    1,
                    false,
                    || now,
                    |_, window| Ok(window.confirmed_origin()),
                    |_, _| Ok((GrabStatus::SUCCESS, 1)),
                    None,
                )
                .unwrap();
        }
        assert!(runtime.frame_eligible(&window, false));
        assert!(!runtime.settled_movement_ready(&window, true, false));
        assert!(!runtime.intent.as_ref().unwrap().routine_ready());
        for expected in [finite, finite] {
            pose_time += PERIOD;
            assert_eq!(return_selection(&mut runtime, pose_time, now), expected);
        }
        pose_time += PERIOD;
        let intent = runtime.intent.as_mut().unwrap();
        let selection = intent.sample(pose_time, PERIOD).unwrap();
        assert_eq!(selection.pose, terminal);
        assert!(!intent.routine_ready());
        intent.returned(selection, pose_time, now).unwrap();
        assert!(intent.routine_ready());
        assert!(runtime.frame_eligible(&window, false));
        if popup {
            assert_eq!(
                select_open_popup(&mut runtime, &mut window, MenuItem::Sit),
                MenuOutcome::Semantic(MenuItem::Sit)
            );
            assert!(matches!(
                runtime
                    .admit_popup_action(&window, BOUNDS, false, MenuItem::Sit, None)
                    .unwrap(),
                Some(AdmitOutcome::NoOp(_))
            ));
            assert!(runtime
                .intent
                .as_ref()
                .unwrap()
                .menu_items()
                .contains(&Some(MenuItem::Stand)));
        } else {
            assert!(matches!(
                runtime.interaction.handle_left_release_on_body(
                    Point::new(115, 117),
                    true,
                    101,
                    &BOUNDS
                ),
                HostAction::ReleaseGrabAndToggleColor { .. }
            ));
            runtime.pointer.release_with(|| Ok(())).unwrap();
            runtime.safety.clear();
        }
    }
}

#[test]
fn popup_selection_interrupts_routine_walk_sit_and_stand_and_developer_walk_without_a_frame() {
    for (source, command, row) in [
        (
            ActionOrigin::Routine,
            Command::Walk(Point::new(160, 100)),
            MenuItem::Pet,
        ),
        (ActionOrigin::Routine, Command::Sit, MenuItem::Sit),
        (ActionOrigin::Routine, Command::Stand, MenuItem::Stand),
        (
            ActionOrigin::Developer,
            Command::Walk(Point::new(160, 100)),
            MenuItem::Pet,
        ),
    ] {
        let now = Instant::now();
        let (mut runtime, mut window) = semantic(now);
        let mut pose_time = PERIOD;
        if command == Command::Stand {
            let sitting_id = admit(&mut runtime, &window, Command::Sit, ActionOrigin::Routine);
            for pose in [
                direct::Pose::SitDown,
                direct::Pose::SitDown,
                direct::Pose::Sitting,
            ] {
                assert_eq!(return_selection(&mut runtime, pose_time, now), pose);
                pose_time += PERIOD;
            }
            let outcome = runtime
                .intent
                .as_mut()
                .unwrap()
                .take_routine_terminal()
                .unwrap();
            assert_eq!(
                (outcome.id, outcome.terminal),
                (sitting_id, Terminal::Completed)
            );
        }
        let id = admit(&mut runtime, &window, command, source);
        return_selection(&mut runtime, pose_time, now);
        if matches!(command, Command::Walk(_)) {
            assert!(runtime
                .service_directed_step_with(&mut window, || now + PERIOD, record_request)
                .unwrap());
        }
        assert!(runtime
            .intent
            .as_ref()
            .unwrap()
            .menu_items()
            .contains(&Some(row)));
        assert_eq!(
            select(&mut runtime, &mut window, row, now + PERIOD * 2),
            MenuOutcome::Semantic(row)
        );
        assert!(!runtime.ordinary_target_pending(&window));
        assert_eq!(
            runtime
                .admit_popup_action(&window, BOUNDS, true, row, None)
                .unwrap(),
            Some(AdmitOutcome::Rejected(Rejection::Busy))
        );
        assert!(
            matches!(runtime.admit_popup_action(&window, BOUNDS, false, row, None).unwrap(),
            Some(AdmitOutcome::Accepted(next)) if next > id)
        );
        let terminal = runtime.intent.as_mut().unwrap().take_routine_terminal();
        if source == ActionOrigin::Routine {
            let outcome = terminal.unwrap();
            assert_eq!(
                (outcome.id, outcome.command, outcome.terminal),
                (id, command, Terminal::Cancelled("body press"))
            );
        } else {
            assert!(terminal.is_none());
        }
        assert!(runtime
            .intent
            .as_mut()
            .unwrap()
            .take_routine_terminal()
            .is_none());
        assert!(!runtime.intent.as_ref().unwrap().walking());
    }
}

#[test]
fn dismissal_returns_committed_pose_and_arms_new_grace() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(3));
    admit(&mut runtime, &window, Command::Sit, ActionOrigin::Routine);
    return_selection(&mut runtime, PERIOD, now);
    assert_eq!(
        select(&mut runtime, &mut window, MenuItem::Dismiss, now),
        MenuOutcome::Dismiss
    );
    assert_eq!(
        runtime
            .routine_turn(&window, BOUNDS, 0, false, now, None)
            .unwrap(),
        (false, None)
    );
    assert_eq!(
        return_selection(&mut runtime, PERIOD * 2, now),
        direct::Pose::Idle
    );
    let (_, rearm) = runtime
        .routine_turn(&window, BOUNDS, 0, false, now, None)
        .unwrap();
    assert!(rearm.unwrap() > now);
}

#[test]
fn popup_admits_return_of_the_committed_pose_without_admitting_the_routine() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(3));
    let id = admit(&mut runtime, &window, Command::Sit, ActionOrigin::Routine);
    assert_eq!(
        return_selection(&mut runtime, PERIOD, now),
        direct::Pose::SitDown
    );
    open_popup(&mut runtime, &mut window, now);
    assert!(runtime.frame_eligible(&window, false));
    assert_eq!(
        return_selection(&mut runtime, PERIOD * 2, now),
        direct::Pose::Idle
    );
    let terminal = runtime
        .intent
        .as_mut()
        .unwrap()
        .take_routine_terminal()
        .unwrap();
    assert_eq!(
        (terminal.id, terminal.terminal),
        (id, Terminal::Cancelled("body press"))
    );
    assert_eq!(
        runtime
            .routine_turn(&window, BOUNDS, 0, false, now, None)
            .unwrap(),
        (false, None)
    );
}

fn stroke(runtime: &mut ProbeRuntime, window: &ManagedProbeWindow, start: u32, now: Instant) {
    stroke_with(runtime, window, start, now, None);
}

fn stroke_with(
    runtime: &mut ProbeRuntime,
    window: &ManagedProbeWindow,
    start: u32,
    now: Instant,
    presenter: Option<&dyn direct::Presenter>,
) {
    let origin = window.confirmed_origin();
    for (index, x) in [35, 78, 35, 78].into_iter().enumerate() {
        runtime
            .stroke_motion(
                window,
                BOUNDS,
                false,
                &MotionNotifyEvent {
                    response_type: 6,
                    event: window.window,
                    root: 1,
                    same_screen: true,
                    time: start + index as u32 * 30,
                    event_x: x,
                    event_y: 60,
                    root_x: origin.x as i16 + x,
                    root_y: origin.y as i16 + 60,
                    ..Default::default()
                },
                1,
                now,
                presenter,
            )
            .unwrap();
    }
}

#[test]
fn pending_pet_services_the_first_confirmed_step_including_arrival() {
    for distance in [10, 60] {
        let now = Instant::now();
        let (mut runtime, mut window) = semantic(now);
        let target = Point::new(100 + distance, 100);
        let id = admit(
            &mut runtime,
            &window,
            Command::Walk(target),
            ActionOrigin::Routine,
        );
        assert_eq!(
            return_selection(&mut runtime, PERIOD, now),
            direct::Pose::Walk
        );
        assert!(runtime
            .service_directed_step_with(&mut window, || now + PERIOD, record_request)
            .unwrap());
        stroke(&mut runtime, &window, 100, now + PERIOD);
        let waiting = runtime.pending_pet;
        assert_eq!(waiting, Some(((id, 1), direct::TouchRegion::Unavailable)));
        assert!(!runtime
            .service_pending_pet(&window, BOUNDS, false, now + PERIOD, None)
            .unwrap());
        let requested = window.requested_origin();
        assert_eq!(
            notify(&mut runtime, &mut window, requested, now + PERIOD),
            None
        );
        assert!(runtime
            .service_pending_pet(&window, BOUNDS, false, now + PERIOD, None)
            .unwrap());
        assert!(runtime.pending_pet.is_none());
        assert!(!runtime
            .service_directed_step_with(
                &mut window,
                || now + PERIOD * 2,
                |_, _| panic!("no next step after Pet")
            )
            .unwrap());
        assert!(runtime.intent.as_ref().unwrap().manual_reaction_active());
        assert_eq!(
            runtime
                .intent
                .as_mut()
                .unwrap()
                .take_routine_terminal()
                .unwrap()
                .terminal,
            Terminal::Cancelled("superseded")
        );
    }
}

#[test]
fn pending_pet_drops_on_invalidated_provenance_step_failure_or_new_step_identity() {
    for invalidation in [
        "leave",
        "grab-crossing",
        "late-entry",
        "failure",
        "pause",
        "press",
        "wrong-step",
        "busy",
    ] {
        let now = Instant::now();
        let (mut runtime, mut window) = semantic(now);
        admit(
            &mut runtime,
            &window,
            Command::Walk(Point::new(160, 100)),
            ActionOrigin::Routine,
        );
        return_selection(&mut runtime, PERIOD, now);
        runtime
            .service_directed_step_with(&mut window, || now + PERIOD, record_request)
            .unwrap();
        stroke(&mut runtime, &window, 100, now);
        assert!(runtime.pending_pet.is_some(), "{invalidation}");
        let mut crossing = EnterNotifyEvent {
            root: 1,
            event: window.window,
            time: 200,
            same_screen_focus: 2,
            event_x: 78,
            event_y: 60,
            root_x: 178,
            root_y: 160,
            ..Default::default()
        };
        let requested = window.requested_origin();
        match invalidation {
            "leave" => runtime.stroke_crossing(&crossing, 1, false, now),
            "grab-crossing" => {
                crossing.mode = NotifyMode::GRAB;
                runtime.stroke_crossing(&crossing, 1, false, now);
            }
            "late-entry" => {
                runtime.stroke_crossing(&crossing, 1, false, now);
                crossing.time = 600;
                runtime.stroke_crossing(&crossing, 1, true, now);
            }
            "failure" => {
                assert_eq!(
                    notify(&mut runtime, &mut window, Point::new(112, 100), now),
                    Some("WM movement mismatch")
                );
                runtime.cancel_with(&mut window, |_| Ok(())).unwrap();
            }
            "pause" => runtime.pause_movement(&mut window, true).unwrap(),
            "press" => {
                select(
                    &mut runtime,
                    &mut window,
                    MenuItem::Dismiss,
                    now + PERIOD * 2,
                );
            }
            "wrong-step" => runtime.pending_pet.as_mut().unwrap().0 .1 += 1,
            "busy" => {}
            _ => unreachable!(),
        }
        if runtime.ordinary_target_pending(&window) {
            assert_eq!(notify(&mut runtime, &mut window, requested, now), None);
        }
        assert!(
            !runtime
                .service_pending_pet(&window, BOUNDS, invalidation == "busy", now, None)
                .unwrap(),
            "{invalidation}"
        );
        assert!(!runtime
            .service_pending_pet(&window, BOUNDS, false, now + PERIOD * 20, None)
            .unwrap());
        assert!(!runtime.intent.as_ref().unwrap().manual_reaction_active());
    }
}

#[test]
fn paused_stroke_uses_committed_coverage_and_real_events_and_respects_manual_busy() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.pause_movement(&mut window, true).unwrap();
    for (n, x) in [35, 78, 35, 78].into_iter().enumerate() {
        // Keep the same root point while the event-local body position changes.
        runtime
            .stroke_motion(
                &window,
                BOUNDS,
                false,
                &MotionNotifyEvent {
                    response_type: 6,
                    event: window.window,
                    root: 1,
                    same_screen: true,
                    time: 100 + n as u32 * 30,
                    event_x: x,
                    event_y: 60,
                    root_x: 150,
                    root_y: 160,
                    ..Default::default()
                },
                1,
                now,
                None,
            )
            .unwrap();
    }
    assert!(!runtime.intent.as_ref().unwrap().manual_reaction_active());
    runtime.reset_pet_stroke();
    stroke(&mut runtime, &window, 300, now);
    assert!(runtime.intent.as_ref().unwrap().manual_reaction_active());
    assert_eq!(
        select(&mut runtime, &mut window, MenuItem::Sit, now),
        MenuOutcome::Semantic(MenuItem::Sit)
    );
    assert_eq!(
        runtime
            .admit_popup_action(&window, BOUNDS, false, MenuItem::Sit, None)
            .unwrap(),
        Some(AdmitOutcome::Rejected(Rejection::Busy))
    );
    for (n, pose) in [direct::Pose::Pet, direct::Pose::Pet, direct::Pose::Idle]
        .into_iter()
        .enumerate()
    {
        assert_eq!(
            return_selection(&mut runtime, PERIOD * (n as u32 + 1), now),
            pose
        );
    }
    stroke(&mut runtime, &window, 500, now);
    assert!(
        !runtime.intent.as_ref().unwrap().manual_reaction_active(),
        "actual return starts cooldown within the batch"
    );
    stroke(&mut runtime, &window, 800, now + Duration::from_secs(2));
    assert!(runtime.intent.as_ref().unwrap().manual_reaction_active());
}

#[test]
fn strokes_never_supersede_a_developer_walk() {
    let now = Instant::now();
    let (mut runtime, window) = semantic(now);
    admit(
        &mut runtime,
        &window,
        Command::Walk(Point::new(160, 100)),
        ActionOrigin::Developer,
    );
    stroke(&mut runtime, &window, 100, now);
    assert!(runtime.pending_pet.is_none());
    assert!(runtime.intent.as_ref().unwrap().walking());
}

#[test]
fn routine_has_no_deadline_for_gravity_manual_sitting_or_control_debt_and_rearms_when_ready() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(2));
    runtime.ground = MovementSettings::new(MovementMode::Ground, None, Some(10))
        .unwrap()
        .ground();
    runtime.ground_evaluation_needed();
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(Point::new(100, 100)),
        now
    ));
    assert!(state(&runtime).falling());
    assert_eq!(
        runtime
            .routine_turn(&window, BOUNDS, 0, false, now, None)
            .unwrap(),
        (false, None)
    );
    runtime.ground = None;
    assert_eq!(
        return_selection(&mut runtime, PERIOD, now),
        direct::Pose::Idle
    );
    let due = runtime
        .routine_turn(&window, BOUNDS, 0, false, now, None)
        .unwrap()
        .1
        .unwrap();
    assert_eq!(
        runtime
            .routine_turn(&window, BOUNDS, 0, true, due, None)
            .unwrap(),
        (false, None)
    );
    let later = due + Duration::from_secs(5);
    let fresh = runtime
        .routine_turn(&window, BOUNDS, 0, false, later, None)
        .unwrap()
        .1
        .unwrap();
    assert!(fresh > later);
    admit(&mut runtime, &window, Command::Sit, ActionOrigin::Popup);
    for n in 2..=4 {
        return_selection(&mut runtime, PERIOD * n, later);
    }
    assert_eq!(
        runtime
            .routine_turn(&window, BOUNDS, 0, false, fresh, None)
            .unwrap(),
        (false, None)
    );
}

#[test]
fn pending_pet_accepts_brief_reentry_and_rejects_lost_committed_coverage() {
    for still_covered in [true, false] {
        let now = Instant::now();
        let (mut runtime, mut window) = semantic(now);
        admit(
            &mut runtime,
            &window,
            Command::Walk(Point::new(160, 100)),
            ActionOrigin::Routine,
        );
        return_selection(&mut runtime, PERIOD, now);
        runtime
            .service_directed_step_with(&mut window, || now + PERIOD, record_request)
            .unwrap();
        stroke(&mut runtime, &window, 100, now);
        let mut crossing = EnterNotifyEvent {
            root: 1,
            event: window.window,
            time: 200,
            same_screen_focus: 2,
            event_x: 78,
            event_y: 60,
            root_x: 178,
            root_y: 160,
            ..Default::default()
        };
        runtime.stroke_crossing(&crossing, 1, false, now);
        crossing.time += 30;
        runtime.stroke_crossing(&crossing, 1, true, now);
        let requested = window.requested_origin();
        assert_eq!(notify(&mut runtime, &mut window, requested, now), None);
        if !still_covered {
            direct::install_test_coverage(&mut runtime, window.window, now, true);
        }
        assert_eq!(
            runtime
                .service_pending_pet(&window, BOUNDS, false, now, None)
                .unwrap(),
            still_covered
        );
    }
}

#[test]
fn stroke_motion_checks_native_provenance_and_committed_hit_region() {
    for invalid in [
        "synthetic",
        "wrong-root",
        "other-screen",
        "held-button",
        "outside",
    ] {
        let now = Instant::now();
        let (mut runtime, window) = semantic(now);
        for (n, x) in [35, 78, 35, 78].into_iter().enumerate() {
            let mut ev = MotionNotifyEvent {
                response_type: 6,
                event: window.window,
                root: 1,
                same_screen: true,
                time: 100 + n as u32 * 30,
                event_x: x,
                event_y: 60,
                root_x: 100 + x,
                root_y: 160,
                ..Default::default()
            };
            if n == 3 {
                match invalid {
                    "synthetic" => ev.response_type |= 0x80,
                    "wrong-root" => ev.root = 2,
                    "other-screen" => ev.same_screen = false,
                    "held-button" => ev.state = KeyButMask::BUTTON1,
                    "outside" => ev.event_x = -1,
                    _ => unreachable!(),
                }
            }
            runtime
                .stroke_motion(&window, BOUNDS, false, &ev, 1, now, None)
                .unwrap();
        }
        assert!(
            !runtime.intent.as_ref().unwrap().manual_reaction_active(),
            "{invalid}"
        );
        assert!(runtime.pending_pet.is_none());
    }
}

#[test]
fn confirmed_owner_placement_and_drag_reanchor_once_without_workspace_drift() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(2));
    let home = window.confirmed_origin();
    let at = |runtime: &mut ProbeRuntime, window: &ManagedProbeWindow, desktop| {
        runtime
            .routine_turn(window, BOUNDS, desktop, false, now, None)
            .unwrap();
        runtime.brain.routine.as_ref().unwrap().anchor()
    };
    assert_eq!(at(&mut runtime, &window, 0), Some(home));
    let target = Point::new(140, 100);
    window.confirmed_origin = target;
    window.requested_origin = target;
    runtime.observed(&window);
    assert_eq!(at(&mut runtime, &window, 1), Some(home));
    runtime.body = BodyAvailability::Unavailable;
    assert_eq!(at(&mut runtime, &window, 2), Some(home));
    runtime.body = BodyAvailability::Ready;
    assert_eq!(at(&mut runtime, &window, 0), Some(home));

    let send = |target: u32| {
        control::ActiveOperation::begin(
            control::Origin::Ipc(control::Request {
                command: control::Command::Send,
                request_id: u64::from(target),
                reply_xid: 3,
                epoch: 4,
            }),
            control::Command::Send,
            target,
            now,
        )
    };
    runtime
        .record_completion(&send(2), control::Status::Success)
        .unwrap();
    assert_eq!(at(&mut runtime, &window, 0), Some(home));
    runtime
        .record_completion(&send(3), control::Status::Failed)
        .unwrap();
    assert_eq!(at(&mut runtime, &window, 2), Some(home));
    runtime
        .record_completion(&send(2), control::Status::Success)
        .unwrap();
    assert_eq!(at(&mut runtime, &window, 2), Some(target));
    let later = Point::new(150, 100);
    window.confirmed_origin = later;
    window.requested_origin = later;
    runtime.observed(&window);
    assert_eq!(at(&mut runtime, &window, 2), Some(target));
    runtime.finish_drag_placement(&window, later, now);
    assert_eq!(at(&mut runtime, &window, 2), Some(later));
}

#[test]
fn walk_refusal_inhibition_uses_genuine_bounds_changes_or_confirmed_placement() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(2));
    let inhibited =
        |runtime: &ProbeRuntime| runtime.brain.routine.as_ref().unwrap().walk_inhibited();
    let home = window.confirmed_origin();
    runtime
        .routine_turn(&window, BOUNDS, 0, false, now, None)
        .unwrap();
    let fail_walk = |runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow, at: Instant| {
        admit(
            runtime,
            window,
            Command::Walk(Point::new(160, 100)),
            ActionOrigin::Routine,
        );
        return_selection(runtime, PERIOD, at);
        runtime
            .service_directed_step_with(window, || at + PERIOD, record_request)
            .unwrap();
        assert_eq!(
            notify(runtime, window, Point::new(112, 100), at + PERIOD),
            Some("WM movement mismatch")
        );
        runtime.cancel_with(window, |_| Ok(())).unwrap();
        return_selection(runtime, PERIOD * 2, at + PERIOD);
        runtime
            .routine_turn(window, BOUNDS, 0, false, at + PERIOD, None)
            .unwrap();
        assert!(inhibited(runtime));
    };
    fail_walk(&mut runtime, &mut window, now);
    let mut area = Rect::new(0, 0, 360, 360);
    let mut bounds = BOUNDS;
    let mut desktop = 0;
    let mut placement = LayoutPlacement {
        area: &mut area,
        bounds: &mut bounds,
        current_desktop: &mut desktop,
        ground_motion: false,
    };
    runtime.apply_layout_bounds(&mut window, &mut placement, BOUNDS, 1);
    assert!(inhibited(&runtime));
    runtime.apply_layout_bounds(
        &mut window,
        &mut placement,
        ValidOriginBounds::new(0, 190, 0, 190),
        1,
    );
    assert!(!inhibited(&runtime));
    assert_eq!(runtime.brain.routine.as_ref().unwrap().anchor(), Some(home));
    fail_walk(&mut runtime, &mut window, now + PERIOD * 3);
    let settled = window.confirmed_origin();
    runtime.finish_drag_placement(&window, settled, now + PERIOD * 4);
    assert!(!inhibited(&runtime));
    assert_eq!(
        runtime.brain.routine.as_ref().unwrap().anchor(),
        Some(settled)
    );
}

// Reduced from the independent I1 review's due-decision probe.
#[test]
fn due_routine_actions_complete_and_rearm_through_owner_service() {
    let start = Instant::now();
    for (seed, first_pose) in [(3, direct::Pose::Walk), (0, direct::Pose::SitDown)] {
        let (mut runtime, mut window) = semantic(start);
        runtime.brain.routine = Some(autonomy::QuietRoutine::new(seed));
        let mut now = runtime
            .routine_turn(&window, BOUNDS, 0, false, start, None)
            .unwrap()
            .1
            .unwrap();
        let mut pose_time = PERIOD;
        let origin = window.confirmed_origin();
        let transitions = if first_pose == direct::Pose::Walk {
            1
        } else {
            2
        };
        for index in 0..transitions {
            assert_eq!(
                runtime
                    .routine_turn(&window, BOUNDS, 0, false, now, None)
                    .unwrap(),
                (true, None)
            );
            let pose = if index == 0 {
                first_pose
            } else {
                direct::Pose::StandUp
            };
            assert_eq!(return_selection(&mut runtime, pose_time, now), pose);
            let walk_id = runtime
                .intent
                .as_ref()
                .unwrap()
                .routine_walk_step()
                .map(|(id, _)| id);
            if pose == direct::Pose::Walk {
                assert_eq!(walk_id, Some(1));
            }
            let settled_pose = if pose == direct::Pose::SitDown {
                direct::Pose::Sitting
            } else {
                direct::Pose::Idle
            };
            let mut returned = false;
            for _ in 0..40 {
                now += PERIOD;
                runtime.intent.as_mut().unwrap().settle_arrival().unwrap();
                if runtime
                    .service_directed_step_with(&mut window, || now, record_request)
                    .unwrap()
                {
                    let target = window.requested_origin();
                    assert_eq!(
                        runtime
                            .intent
                            .as_ref()
                            .unwrap()
                            .routine_walk_step()
                            .map(|(id, _)| id),
                        walk_id
                    );
                    assert_eq!(notify(&mut runtime, &mut window, target, now), None);
                } else {
                    pose_time += PERIOD;
                    if return_selection(&mut runtime, pose_time, now) == settled_pose {
                        returned = true;
                        break;
                    }
                }
                assert_eq!(
                    runtime
                        .routine_turn(&window, BOUNDS, 0, false, now, None)
                        .unwrap(),
                    (false, None)
                );
            }
            assert!(returned);
            assert!(
                !runtime.intent.as_ref().unwrap().routine_ready(),
                "terminal awaits consumption"
            );
            let (accepted, next) = runtime
                .routine_turn(&window, BOUNDS, 0, false, now, None)
                .unwrap();
            assert!(!accepted);
            assert!(runtime.intent.as_ref().unwrap().routine_ready());
            assert_eq!(
                runtime.intent.as_ref().unwrap().routine_choices(),
                (settled_pose == direct::Pose::Idle, true)
            );
            let delay = if settled_pose == direct::Pose::Sitting {
                45
            } else {
                25
            };
            assert!(next.unwrap() >= now + Duration::from_secs(delay));
            assert_eq!(
                runtime
                    .routine_turn(&window, BOUNDS, 0, false, now, None)
                    .unwrap(),
                (false, next)
            );
            now = next.unwrap();
            pose_time += PERIOD;
        }
        if first_pose == direct::Pose::Walk {
            assert_ne!(window.confirmed_origin(), origin);
            assert_eq!(
                runtime.brain.routine.as_ref().unwrap().anchor(),
                Some(origin)
            );
        }
    }
}

/// Waits, actions and places, in the order in which one seed draws them.
#[test]
fn one_seed_repeats_its_written_decisions() {
    let (mut now, mut pose_time) = (Instant::now(), Duration::ZERO);
    let (mut runtime, mut window) = semantic(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(13));
    let mut seen = Vec::new();
    while seen.len() < 24 {
        let (accepted, due) = runtime
            .routine_turn(&window, BOUNDS, 0, false, now, None)
            .unwrap();
        if !accepted {
            seen.push(format!("wait {}", (due.unwrap() - now).as_secs()));
            now = due.unwrap();
            continue;
        }
        while runtime.intent.as_ref().unwrap().press_interrupts() {
            now += PERIOD;
            runtime.intent.as_mut().unwrap().settle_arrival().unwrap();
            if runtime
                .service_directed_step_with(&mut window, || now, record_request)
                .unwrap()
            {
                let target = window.requested_origin();
                assert_eq!(notify(&mut runtime, &mut window, target, now), None);
            } else {
                pose_time += PERIOD;
                return_selection(&mut runtime, pose_time, now);
            }
        }
        let pose = runtime.intent.as_ref().unwrap().planned_pose();
        seen.push(format!("{pose:?} {}", window.confirmed_origin()));
    }
    assert_eq!(
        seen.join("; "),
        "wait 47; Idle (198, 51); wait 73; wait 49; wait 59; Idle (52, 155); \
         wait 35; Idle (196, 146); wait 25; wait 50; wait 27; Sitting (196, 146); \
         wait 66; Idle (196, 146); wait 58; Sitting (196, 146); wait 68; Idle (196, 146); \
         wait 73; Idle (87, 92); wait 34; Sitting (87, 92); wait 85; Idle (87, 92)"
    );
}

#[test]
fn a_press_that_interrupts_nothing_and_an_accepted_stroke_reset_the_routine() {
    for stroked in [false, true] {
        let now = Instant::now();
        let (mut runtime, mut window) = reactive(now);
        runtime.brain.routine = Some(autonomy::QuietRoutine::new(1));
        let presenter = Reactor::new(&[resolved(1)]);
        admit(&mut runtime, &window, Command::Sit, ActionOrigin::Routine);
        for frame in 1..=3 {
            return_selection(&mut runtime, PERIOD * frame, now);
        }
        let (_, due) = runtime
            .routine_turn(&window, BOUNDS, 0, false, now, Some(&presenter))
            .unwrap();
        assert!(due.is_some() && !runtime.brain.routine.as_ref().unwrap().reset_already());
        assert!(!runtime.intent.as_ref().unwrap().press_interrupts());
        if stroked {
            stroke_with(&mut runtime, &window, 100, now, Some(&presenter));
            assert_eq!(presenter.calls.borrow().len(), 1);
        } else {
            left_press(&mut runtime, &mut window, 100, now);
        }
        assert!(runtime.brain.routine.as_ref().unwrap().reset_already());
    }
}

/// Neither ability needs the other, and neither shifts the other's numbers.
#[test]
fn the_routine_and_the_carry_work_in_every_combination() {
    let start = Instant::now();
    let mut waits = Vec::new();
    for (alone, carries) in [false, true].map(|r| [0, 1, 2].map(|c| (r, c))).concat() {
        let (mut runtime, mut window) = semantic(start);
        let mut held = crate::held::one([[40, 30], [60, 30]]);
        held.push(direct::HeldPerformance {
            handle: crate::held::HeldHandle(10),
            ..held[0]
        });
        held.truncate(carries);
        let caps = direct::Capabilities {
            transitions: !held.is_empty(),
            held: held.clone(),
            walk_edges_per_second: Some(0.5),
            ..direct::Capabilities::IDLE
        };
        caps.validate().unwrap();
        runtime.intent = Some(intentional::Intentional::new(Some(100.0), PERIOD, caps, 0));
        runtime.brain.routine = alone.then(|| autonomy::QuietRoutine::new(3));
        let seeds = |runtime: &ProbeRuntime| {
            let reactions = runtime.intent.as_ref().unwrap().reaction_state();
            [reactions, runtime.brain.held_state()]
        };
        let (mut now, mut pose_time) = (start, Duration::ZERO);
        let mut time = 1000;
        for _ in 0..6 {
            let (accepted, due) = runtime
                .routine_turn(&window, BOUNDS, 0, false, now, None)
                .unwrap();
            assert_eq!((accepted, due.is_some()), (false, alone));
            waits.extend(due.map(|due| (carries, due - now)));
            let drawn = runtime
                .brain
                .routine
                .as_ref()
                .map(autonomy::QuietRoutine::state);
            let [reactions, mut state] = seeds(&runtime);

            let at = window.confirmed_origin() + (15, 17);
            let mut event = press(window.window, 1);
            (event.time, event.root_x, event.root_y) = (time, at.x as i16, at.y as i16);
            (event.event_x, event.event_y) = (15, 17);
            runtime
                .body_press_with(
                    &mut window,
                    &event,
                    1,
                    false,
                    || now,
                    |_, window| Ok(window.confirmed_origin()),
                    |_, _| Ok((GrabStatus::SUCCESS, 1)),
                    None,
                )
                .unwrap();
            assert_eq!(seeds(&runtime), [reactions, state]);
            let to = at + (30, 20);
            assert!(matches!(
                runtime.interaction.handle_motion(to, time + 20, &BOUNDS),
                HostAction::MoveWindow { .. }
            ));
            // The pickup is decided inside this call, or there is none.
            assert_eq!(runtime.grip_motion(to, BOUNDS, true).unwrap(), carries > 0);
            let expected = match carries {
                0 => {
                    runtime.reset_intent_standing("drag started").unwrap();
                    direct::Pose::Idle
                }
                1 => direct::Pose::Held(held[0].handle),
                _ => {
                    let index = crate::draw::next(&mut state) % 2;
                    direct::Pose::Held(held[index as usize].handle)
                }
            };
            assert_eq!(
                runtime.intent.as_ref().unwrap().planned_pose(),
                expected,
                "{alone} {carries}"
            );
            assert_eq!(seeds(&runtime), [reactions, state]);
            if let Some(routine) = &runtime.brain.routine {
                assert!(routine.reset_already() && Some(routine.state()) == drawn);
            }
            for _ in 0..2 {
                pose_time += PERIOD;
                assert_eq!(return_selection(&mut runtime, pose_time, now), expected);
            }

            let HostAction::ReleaseGrabAndMoveWindow { target, .. } = runtime
                .interaction
                .handle_left_release_on_body(to, false, time + 60, &BOUNDS)
            else {
                panic!("expected the end of a drag")
            };
            let gentle = Err(crate::runtime_flight::Refusal::Gentle);
            let target = runtime.release_or_launch(to, target, gentle).unwrap();
            runtime.pointer.release_with(|| Ok(())).unwrap();
            runtime.safety.clear();
            if target != window.requested_origin() {
                record_request(&mut window, target).unwrap();
            }
            runtime.finish_drag_placement(&window, target, now);
            if target != window.confirmed_origin() {
                assert_eq!(notify(&mut runtime, &mut window, target, now), None);
            }
            for _ in 0..8 {
                now += PERIOD;
                pose_time += PERIOD;
                return_selection(&mut runtime, pose_time, now);
            }
            time += 5000;
        }
    }
    let of = |carries| {
        let own = waits.iter().filter(move |(c, _)| *c == carries);
        own.map(|(_, wait)| *wait).collect::<Vec<_>>()
    };
    assert_eq!(of(0).len(), 6);
    assert!(of(0) == of(1) && of(1) == of(2));
}

// --- S5-A Q1: runtime reaction wiring ----------------------------------------

use crate::runtime_input::{stationary_poke, LeftClick, MAX_POKE_HOLD_MS};
use std::cell::RefCell;

/// Scripted v3 presenter: records every resolution request and answers in
/// order; every other presenter operation is out of scope.
struct Reactor {
    answers: RefCell<Vec<direct::ReactionResolution>>,
    calls: RefCell<Vec<(direct::ReactionTrigger, direct::ReactionContext)>>,
    panic: bool,
}

impl Reactor {
    fn new(answers: &[direct::ReactionResolution]) -> Self {
        Self {
            answers: RefCell::new(answers.iter().rev().copied().collect()),
            calls: RefCell::new(Vec::new()),
            panic: false,
        }
    }
}

impl direct::Presenter for Reactor {
    fn prepare(
        &mut self,
        _: direct::NativeTarget<'_>,
        _: direct::Capture,
    ) -> Result<(), HostError> {
        unreachable!()
    }
    fn poll_alpha(&mut self) -> Result<Option<direct::AlphaSample>, HostError> {
        unreachable!()
    }
    fn present(&mut self, _: Option<direct::RenderStep>) -> Result<direct::Present, HostError> {
        unreachable!()
    }
    fn shutdown(&mut self) -> Result<(), HostError> {
        Ok(())
    }
    fn resolve_reaction(
        &self,
        trigger: direct::ReactionTrigger,
        ctx: direct::ReactionContext,
        _: u64,
        _: &dyn Fn(direct::ReactionRuleId) -> bool,
    ) -> Result<direct::ReactionResolution, HostError> {
        assert!(!self.panic, "presenter fault");
        self.calls.borrow_mut().push((trigger, ctx));
        Ok(self
            .answers
            .borrow_mut()
            .pop()
            .expect("unexpected resolution"))
    }
}

fn resolved(handle: u32) -> direct::ReactionResolution {
    direct::ReactionResolution::Resolved(direct::ResolvedReaction {
        handle: direct::ReactionHandle(handle),
        rule_id: Some(direct::ReactionRuleId(handle)),
        duration: PERIOD * 2,
        cooldown: Duration::from_secs(1),
        transitions: Default::default(),
        channels: direct::ChannelMask::NONE,
        sustain: None,
    })
}

fn reactive(now: Instant) -> (ProbeRuntime, ManagedProbeWindow) {
    let (mut runtime, window) = semantic(now);
    let caps = direct::Capabilities {
        held: Vec::new(),
        walk_edges_per_second: Some(0.5),
        posture: Some(direct::PostureDurations {
            sit_down: Some(PERIOD),
            stand_up: Some(PERIOD),
        }),
        pet: Some(PERIOD),
        reactions: true,
        idle_cue_standing: true,
        idle_cue_sitting: true,
        seated_pet: true,
        standing_pet: true,
        stroke_pet: true,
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
    };
    runtime.intent = Some(intentional::Intentional::new(Some(100.0), PERIOD, caps, 0));
    (runtime, window)
}

fn left_press(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    time: u32,
    now: Instant,
) {
    let mut event = press(window.window, 1);
    event.time = time;
    runtime
        .body_press_with(
            window,
            &event,
            1,
            false,
            || now,
            |_, window| Ok(window.confirmed_origin()),
            |_, _| Ok((GrabStatus::SUCCESS, 1)),
            None,
        )
        .unwrap();
}

/// The owner's stationary-release sequence before `release_click`.
fn left_release(runtime: &mut ProbeRuntime, time: u32) {
    assert_eq!(
        runtime
            .interaction
            .handle_left_release_on_body(Point::new(115, 117), true, time, &BOUNDS),
        HostAction::ReleaseGrabAndToggleColor { time }
    );
    runtime.pointer.release_with(|| Ok(())).unwrap();
    runtime.safety.clear();
}

#[test]
fn q1_a5_stationary_poke_classification_boundaries() {
    let click = |press_time, interrupted_action| LeftClick {
        press_time,
        interrupted_action,
        region: Default::default(),
    };
    assert_eq!(MAX_POKE_HOLD_MS, 300);
    assert!(stationary_poke(click(1000, false), 1000));
    assert!(stationary_poke(click(1000, false), 1300));
    assert!(!stationary_poke(click(1000, false), 1301));
    // Wraparound of the X server's 32-bit millisecond clock.
    assert!(stationary_poke(click(u32::MAX - 99, false), 200));
    assert!(!stationary_poke(click(u32::MAX - 99, false), 201));
    // Backwards timestamps are never a tap (delta >= 2^31).
    assert!(!stationary_poke(click(1000, false), 999));
    assert!(!stationary_poke(click(0, false), 1 << 31));
    // A press that interrupted an action never pokes.
    assert!(!stationary_poke(click(1000, true), 1000));
}

#[test]
fn q1_n03_click_pokes_only_when_the_press_interrupted_nothing() {
    let now = Instant::now();
    // Interrupting press: the routine walk is cancelled, the release is consumed.
    let (mut runtime, mut window) = reactive(now);
    let presenter = Reactor::new(&[]);
    admit(
        &mut runtime,
        &window,
        Command::Walk(Point::new(140, 100)),
        ActionOrigin::Routine,
    );
    assert!(runtime.intent.as_ref().unwrap().press_interrupts());
    left_press(&mut runtime, &mut window, 100, now);
    assert_eq!(
        runtime.left_click,
        Some(LeftClick {
            press_time: 100,
            interrupted_action: true,
            region: Default::default(),
        })
    );
    assert_eq!(
        runtime
            .release_click(&window, BOUNDS, false, 150, Some(&presenter))
            .unwrap(),
        None
    );
    assert!(presenter.calls.borrow().is_empty());
    assert!(runtime.left_click.is_none());

    // Settled press: a quick release pokes through the presenter.
    let (mut runtime, mut window) = reactive(now);
    let presenter = Reactor::new(&[resolved(3)]);
    left_press(&mut runtime, &mut window, 100, now);
    assert!(!runtime.left_click.unwrap().interrupted_action);
    left_release(&mut runtime, 400);
    assert!(matches!(
        runtime
            .release_click(&window, BOUNDS, false, 400, Some(&presenter))
            .unwrap(),
        Some(AdmitOutcome::Accepted(_))
    ));
    let (trigger, ctx) = presenter.calls.borrow()[0];
    assert_eq!(
        (trigger, ctx.origin, ctx.posture),
        (
            direct::ReactionTrigger::Poke,
            direct::ReactionOrigin::Click,
            direct::ReactionPosture::Standing
        )
    );
    assert_eq!(
        runtime.intent.as_ref().unwrap().planned_pose(),
        direct::Pose::Reaction(direct::ReactionHandle(3))
    );
    // The state is single-use: a second release without a press does nothing.
    assert_eq!(
        runtime
            .release_click(&window, BOUNDS, false, 400, Some(&presenter))
            .unwrap(),
        None
    );

    // A hold is not a tap; a legacy presenter rejects Poke as unsupported.
    let (mut runtime, mut window) = reactive(now);
    let presenter = Reactor::new(&[]);
    left_press(&mut runtime, &mut window, 100, now);
    left_release(&mut runtime, 401);
    assert_eq!(
        runtime
            .release_click(&window, BOUNDS, false, 401, Some(&presenter))
            .unwrap(),
        None
    );
    let (mut runtime, mut window) = semantic(now);
    left_press(&mut runtime, &mut window, 100, now);
    left_release(&mut runtime, 101);
    assert_eq!(
        runtime
            .release_click(&window, BOUNDS, false, 101, Some(&presenter))
            .unwrap(),
        Some(AdmitOutcome::Rejected(Rejection::Unsupported))
    );
    assert!(presenter.calls.borrow().is_empty());
}

#[test]
fn q1_presenter_faults_are_host_errors_and_popup_resolves_seated_pet() {
    let now = Instant::now();
    let (mut runtime, mut window) = reactive(now);
    let mut faulty = Reactor::new(&[]);
    faulty.panic = true;
    assert!(runtime
        .admit_popup_action(&window, BOUNDS, false, MenuItem::Pet, Some(&faulty))
        .is_err());
    assert!(runtime.intent.as_ref().unwrap().routine_ready());

    let presenter = Reactor::new(&[resolved(5)]);
    let mut time = Duration::ZERO;
    admit(&mut runtime, &window, Command::Sit, ActionOrigin::Popup);
    for _ in 0..3 {
        time += PERIOD;
        return_selection(&mut runtime, time, now);
    }
    assert_eq!(
        runtime.intent.as_ref().unwrap().menu_items(),
        [Some(MenuItem::Pet), Some(MenuItem::Stand)]
    );
    assert_eq!(
        select(&mut runtime, &mut window, MenuItem::Pet, now),
        MenuOutcome::Semantic(MenuItem::Pet)
    );
    assert!(matches!(
        runtime
            .admit_popup_action(&window, BOUNDS, false, MenuItem::Pet, Some(&presenter))
            .unwrap(),
        Some(AdmitOutcome::Accepted(_))
    ));
    let (trigger, ctx) = presenter.calls.borrow()[0];
    assert_eq!(
        (trigger, ctx.posture, ctx.origin),
        (
            direct::ReactionTrigger::Pet,
            direct::ReactionPosture::Sitting,
            direct::ReactionOrigin::Popup
        )
    );
}

#[test]
fn q1_standing_routine_emits_idle_cue_through_the_presenter_and_rearms() {
    let start = Instant::now();
    let mut cued = 0;
    for seed in 0..24 {
        let (mut runtime, window) = reactive(start);
        runtime.brain.routine = Some(autonomy::QuietRoutine::new(seed));
        let presenter = Reactor::new(&[resolved(1)]);
        let due = runtime
            .routine_turn(&window, BOUNDS, 0, false, start, Some(&presenter))
            .unwrap()
            .1
            .unwrap();
        let (accepted, _) = runtime
            .routine_turn(&window, BOUNDS, 0, false, due, Some(&presenter))
            .unwrap();
        let calls = presenter.calls.borrow();
        if calls.is_empty() {
            continue;
        }
        cued += 1;
        assert!(accepted);
        assert_eq!(
            (calls[0].0, calls[0].1.origin),
            (
                direct::ReactionTrigger::IdleCue,
                direct::ReactionOrigin::Routine
            )
        );
        let intent = runtime.intent.as_ref().unwrap();
        assert!(!intent.manual_reaction_active());
        assert_eq!(
            intent.planned_pose(),
            direct::Pose::Reaction(direct::ReactionHandle(1))
        );
    }
    assert!(cued > 0, "some seed must roll a standing IdleCue");
}

// --- S6-L: expressive overlays ------------------------------------------------

fn overlay() -> direct::ReactionResolution {
    let mut overlays = [None; direct::MAX_OVERLAY_CHANNELS];
    overlays[0] = Some(direct::ResolvedOverlay {
        handle: direct::OverlayHandle(0),
        channel: 0,
        timing: direct::OverlayTiming::Faded {
            duration: Duration::from_secs(5),
            fade_in: Duration::from_millis(100),
            fade_out: Duration::from_millis(100),
        },
    });
    direct::ReactionResolution::Overlays(direct::ResolvedOverlays {
        rule_id: direct::ReactionRuleId(0),
        cooldown: Duration::ZERO,
        overlays,
    })
}

/// A runtime whose poses all allow one overlay channel.
fn expressive(now: Instant) -> (ProbeRuntime, ManagedProbeWindow) {
    let (mut runtime, window) = semantic(now);
    let all = direct::ChannelMask(1);
    let caps = direct::Capabilities {
        held: Vec::new(),
        walk_edges_per_second: Some(0.5),
        posture: Some(direct::PostureDurations {
            sit_down: Some(PERIOD),
            stand_up: Some(PERIOD),
        }),
        pet: Some(PERIOD),
        reactions: true,
        idle_cue_standing: true,
        idle_cue_sitting: true,
        seated_pet: true,
        standing_pet: true,
        stroke_pet: true,
        sustained_pet: false,
        slow_stroke_standing: false,
        slow_stroke_sitting: false,
        transitions: false,
        overlay_channels: 1,
        pose_transitions: crate::direct::PoseTransitions::NONE,
        pose_channels: direct::PoseChannels {
            idle: all,
            walk: all,
            sit_down: all,
            sitting: all,
            stand_up: all,
            pet: all,
        },
        physical: crate::direct::Physical::NONE,
        attention: None,
        regions: 0,
        poke_regions: false,
        pet_regions: false,
    };
    runtime.intent = Some(intentional::Intentional::new(Some(100.0), PERIOD, caps, 0));
    (runtime, window)
}

fn express(runtime: &mut ProbeRuntime, window: &ManagedProbeWindow) {
    let presenter = Reactor::new(&[overlay()]);
    assert!(matches!(
        runtime
            .admit_popup_action(window, BOUNDS, false, MenuItem::Pet, Some(&presenter))
            .unwrap(),
        Some(AdmitOutcome::Expressed(_))
    ));
}

/// Whether the next positive frame draws the overlay.
fn overlaid(runtime: &ProbeRuntime, time: Duration) -> bool {
    let intent = runtime.intent.as_ref().unwrap();
    intent.sample(time, PERIOD).unwrap().overlays[0].is_some()
}

#[test]
fn leaving_view_clears_overlays_and_other_interruptions_keep_them() {
    type Step = fn(&mut ProbeRuntime, &mut ManagedProbeWindow, Instant);
    let cases: [(&str, bool, Step); 9] = [
        ("input fence, as for Hide", false, |runtime, window, _| {
            runtime
                .fence_visibility_input_with(window, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                .unwrap()
        }),
        ("display unavailable", false, |runtime, window, now| {
            direct::install_test_coverage(runtime, window.window, now, false);
            runtime
                .interrupt_display(window, |runtime, window| {
                    runtime.fence_visibility_input_with(window, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                })
                .unwrap()
        }),
        (
            "display unavailable, fenced",
            false,
            |runtime, window, now| {
                direct::install_test_coverage(runtime, window.window, now, false);
                runtime.input_fence.blocked = true;
                runtime.input_fence.empty_confirmed = true;
                runtime
                    .interrupt_display(window, |_, _| panic!("already fenced"))
                    .unwrap()
            },
        ),
        ("drag or fall", false, |runtime, _, _| {
            runtime.reset_intent_standing("drag started").unwrap()
        }),
        ("body press", true, |runtime, window, now| {
            left_press(runtime, window, 100, now)
        }),
        ("menu", true, |runtime, window, now| {
            open_popup(runtime, window, now)
        }),
        ("movement pause", true, |runtime, window, _| {
            runtime.pause_movement(window, true).unwrap()
        }),
        (
            "stacking, layout or owner command",
            true,
            |runtime, _, _| runtime.interrupt_intent("layer changed").unwrap(),
        ),
        ("superseding walk", true, |runtime, window, _| {
            admit(
                runtime,
                window,
                Command::Walk(Point::new(140, 100)),
                ActionOrigin::Developer,
            );
        }),
    ];
    for (name, kept, step) in cases {
        let now = Instant::now();
        let (mut runtime, mut window) = expressive(now);
        return_selection(&mut runtime, PERIOD, now);
        express(&mut runtime, &window);
        return_selection(&mut runtime, PERIOD * 2, now);
        // A routine walk gives every interruption something to interrupt.
        admit(
            &mut runtime,
            &window,
            Command::Walk(Point::new(160, 100)),
            ActionOrigin::Routine,
        );
        return_selection(&mut runtime, PERIOD * 3, now);
        let intent = runtime.intent.as_ref().unwrap();
        let submitted = intent.sample(PERIOD * 3, Duration::ZERO).unwrap();
        assert!(submitted.overlays[0].is_some(), "{name}");
        step(&mut runtime, &mut window, now);
        assert_eq!(overlaid(&runtime, PERIOD * 4), kept, "{name}");
        // The retained image is never renamed by a clear.
        let intent = runtime.intent.as_ref().unwrap();
        assert_eq!(
            intent.sample(PERIOD * 3, Duration::ZERO).unwrap(),
            submitted,
            "{name}"
        );
    }
}

#[test]
fn body_unavailability_clears_even_without_an_action() {
    // This join needs a live connection, so pin its source order instead.
    let source = include_str!("../lib.rs");
    let (_, body) = source.split_once("fn fence_unavailable_input(").unwrap();
    let (body, _) = body.split_once("BodyAvailability::Unavailable;").unwrap();
    assert!(body.contains("self.leave_view();"));
    let source = include_str!("../runtime_movement.rs");
    let (_, leave) = source.split_once("fn leave_view(").unwrap();
    let (leave, _) = leave.split_once("fn ").unwrap();
    assert!(leave.contains("self.clear_overlays();"));
}

#[test]
fn an_expressed_stroke_rests_the_detector_and_keeps_the_routine_walk() {
    let now = Instant::now();
    let (mut runtime, window) = expressive(now);
    runtime.brain.routine = Some(autonomy::QuietRoutine::new(3));
    let walk = admit(
        &mut runtime,
        &window,
        Command::Walk(Point::new(160, 100)),
        ActionOrigin::Routine,
    );
    return_selection(&mut runtime, PERIOD, now);
    let presenter = Reactor::new(&[overlay()]);
    stroke_with(&mut runtime, &window, 100, now, Some(&presenter));
    assert_eq!(presenter.calls.borrow().len(), 1);
    assert_eq!(
        presenter.calls.borrow()[0].1.channels,
        direct::ChannelMask(1)
    );
    let intent = runtime.intent.as_ref().unwrap();
    assert!(intent.pet_terminal().is_some());
    assert_eq!(intent.routine_walk_step(), Some((walk, 0)));
    assert!(overlaid(&runtime, PERIOD * 2));
    // The ordinary rest applies: a second stroke asks for nothing.
    stroke_with(&mut runtime, &window, 400, now, Some(&presenter));
    assert_eq!(presenter.calls.borrow().len(), 1);
}

#[test]
fn an_expressed_idle_cue_uses_one_routine_opportunity() {
    let start = Instant::now();
    let mut expressed = 0;
    for seed in 0..24 {
        let (mut runtime, window) = expressive(start);
        runtime.brain.routine = Some(autonomy::QuietRoutine::new(seed));
        let presenter = Reactor::new(&[overlay()]);
        let turn = |runtime: &mut ProbeRuntime, at| {
            runtime
                .routine_turn(&window, BOUNDS, 0, false, at, Some(&presenter))
                .unwrap()
        };
        let due = turn(&mut runtime, start).1.unwrap();
        let (accepted, next) = turn(&mut runtime, due);
        if presenter.calls.borrow().is_empty() {
            continue;
        }
        expressed += 1;
        assert!(!accepted && next.unwrap() > due);
        assert!(runtime.intent.as_ref().unwrap().routine_ready());
        assert!(overlaid(&runtime, PERIOD));
    }
    assert!(expressed > 0);
}

#[test]
fn without_a_stroke_answer_no_part_of_the_gesture_runs() {
    let now = Instant::now();
    let (mut runtime, window) = reactive(now);
    runtime.pet_stroke = None;
    let AdmitOutcome::Accepted(id) = ({
        let host = runtime.settled_semantic_admission(&window, BOUNDS, false);
        let command = Command::Walk(Point::new(200, 100));
        (runtime.intent.as_mut().unwrap())
            .admit(
                command,
                ActionOrigin::Routine,
                host,
                &mut crate::intentional::no_reactions,
            )
            .unwrap()
    }) else {
        panic!("walk")
    };
    // It would panic if the presenter were ever asked.
    let presenter = Reactor::new(&[]);
    stroke_with(&mut runtime, &window, 10, now, Some(&presenter));
    assert_eq!(runtime.pending_pet, None);
    assert!(!runtime
        .service_pending_pet(&window, BOUNDS, false, now, Some(&presenter))
        .unwrap());
    let intent = runtime.intent.as_ref().unwrap();
    assert_eq!(intent.routine_walk_step().unwrap().0, id);
    assert_eq!(intent.pet_terminal(), None);
}

#[path = "attention_runtime_tests.rs"]
mod attention_runtime_tests;

#[path = "petting_runtime_tests.rs"]
mod petting_runtime_tests;

#[path = "place_tests.rs"]
mod place_tests;

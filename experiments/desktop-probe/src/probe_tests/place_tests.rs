//! Where she is, as the rules see it: the steps they send, what they admit and
//! what they refuse. The window follows late, elsewhere or not at all.
use super::*;
use runtime_movement::MovementOwner;

const HERE: Point = crate::tests::TEST_ORIGIN;

fn at(x: i32, y: i32) -> Point {
    Point::new(x, y)
}

/// What a live query of the window records.
fn seen(runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow, place: Point) {
    window.confirmed_origin = place;
    runtime.observed(window);
}

fn cancel(runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow) {
    runtime.cancel_with(window, |_| Ok(())).unwrap();
}

/// Where the next action would start, and whether it may.
fn admission(runtime: &ProbeRuntime, window: &ManagedProbeWindow) -> (Point, bool) {
    let host = runtime.semantic_admission(window, BOUNDS, false);
    (host.origin, host.ready)
}

fn walk_to(runtime: &mut ProbeRuntime, window: &ManagedProbeWindow, target: Point, now: Instant) {
    let command = Command::Walk(target);
    admit(runtime, window, command, ActionOrigin::Developer);
    let pose = return_selection(runtime, Duration::ZERO, now);
    assert_eq!(pose, direct::Pose::Walk);
}

/// The next step of a walk, 10 px here.
fn step(
    runtime: &mut ProbeRuntime,
    window: &mut ManagedProbeWindow,
    now: Instant,
) -> Option<Point> {
    let mut sent = None;
    let request = |w: &mut ManagedProbeWindow, p| {
        sent = Some(p);
        record_request(w, p)
    };
    runtime
        .service_directed_step_with(window, || now + PERIOD, request)
        .unwrap();
    sent
}

/// Something else moves the window. A live query may see it first, or its
/// notification may. Either way she goes on from there.
#[test]
fn after_a_move_from_outside_she_goes_on_from_where_the_window_is() {
    let now = Instant::now();
    for by_query in [true, false] {
        let moved = |runtime: &mut ProbeRuntime, window: &mut ManagedProbeWindow, to| {
            if by_query {
                seen(runtime, window, to);
                assert_eq!(admission(runtime, window).0, to);
            }
            // Seen before or not, its notification still says it was not us.
            assert_eq!(
                notify(runtime, window, to, now),
                Some("WM movement mismatch")
            );
            cancel(runtime, window);
        };
        let (mut runtime, mut window) = semantic(now);
        moved(&mut runtime, &mut window, at(120, 100));
        assert_eq!(admission(&runtime, &window), (at(120, 100), true));
        walk_to(&mut runtime, &window, at(60, 100), now);
        assert_eq!(step(&mut runtime, &mut window, now), Some(at(110, 100)));

        let (mut runtime, mut window) = setup(now);
        moved(&mut runtime, &mut window, at(100, 150));
        assert_eq!(
            begin_step(&mut runtime, &mut window, now),
            at(100, 156),
            "by query: {by_query}"
        );
        assert_eq!(window.requested_origin(), at(100, 156));
    }
    // Between the query and the notification a walk already starts there.
    let (mut runtime, mut window) = semantic(now);
    seen(&mut runtime, &mut window, at(120, 100));
    let host = runtime.settled_semantic_admission(&window, BOUNDS, false);
    assert!(host.ready && host.origin == at(120, 100));
    walk_to(&mut runtime, &window, at(60, 100), now);
    assert_eq!(step(&mut runtime, &mut window, now), Some(at(110, 100)));
    // And a fall, where the ground was only looked for.
    let (mut runtime, mut window) = setup(now);
    runtime.ground_evaluation_needed();
    seen(&mut runtime, &mut window, at(100, 150));
    assert!(snapshot(
        &mut runtime,
        &mut window,
        BOUNDS,
        Some(at(100, 150)),
        now
    ));
    assert!(runtime
        .service_ground_step_with(&mut window, || now + PERIOD, record_request)
        .unwrap());
    assert_eq!(window.requested_origin(), at(100, 156));
}

/// A step on its way is where she is: the next walk is planned from its end.
#[test]
fn a_walk_admitted_during_a_step_starts_at_the_end_of_that_step() {
    let now = Instant::now();
    let step_end = at(110, 100);
    // A walk to where that step ends is a stop. One to where the window still
    // is, is a way back.
    for (target, pose) in [(step_end, direct::Pose::Idle), (HERE, direct::Pose::Walk)] {
        let (mut runtime, mut window) = semantic(now);
        walk_to(&mut runtime, &window, at(160, 100), now);
        assert_eq!(step(&mut runtime, &mut window, now), Some(step_end));
        // A look at the window finds it where it was.
        seen(&mut runtime, &mut window, HERE);
        assert_eq!(admission(&runtime, &window), (step_end, true));
        let settled = runtime.settled_semantic_admission(&window, BOUNDS, false);
        assert!(!settled.ready);
        let host = runtime.semantic_admission(&window, BOUNDS, false);
        let intent = runtime.intent.as_mut().unwrap();
        let command = Command::Walk(target);
        let mut none = crate::intentional::no_reactions;
        let outcome = intent.admit(command, ActionOrigin::Developer, host, &mut none);
        assert!(matches!(outcome, Ok(AdmitOutcome::Accepted(_))));
        assert_eq!(intent.planned_pose(), pose, "{target}");
        // No second request while that one is out.
        assert_eq!(step(&mut runtime, &mut window, now), None);
        notify(&mut runtime, &mut window, step_end, now);
        return_selection(&mut runtime, PERIOD, now);
        let next = step(&mut runtime, &mut window, now + PERIOD);
        assert_eq!(next, (target == HERE).then_some(HERE));
    }
}

#[test]
fn nothing_is_admitted_while_any_other_move_is_on_its_way() {
    let now = Instant::now();
    use MovementOwner as O;
    for owner in [O::Drag, O::HeldReturn, O::Gravity, O::Flight, O::None] {
        let (mut runtime, mut window) = semantic(now);
        assert!(admission(&runtime, &window).1);
        runtime
            .move_window(&mut window, at(120, 100), record_request)
            .unwrap();
        runtime.movement_owner = owner;
        assert!(!admission(&runtime, &window).1, "{owner:?}");
        let settled = runtime.settled_semantic_admission(&window, BOUNDS, false);
        assert!(!settled.ready, "{owner:?}");
    }
}

/// Each request of the ordinary kinds fails to be sent. She has not moved.
#[test]
fn a_request_that_could_not_be_sent_moves_nothing() {
    type Pair = (ProbeRuntime, ManagedProbeWindow);
    type Kind<'a> = (&'a str, &'a dyn Fn(&mut Pair) -> Result<(), HostError>);
    fn refuse(_: &mut ManagedProbeWindow, _: Point) -> Result<(), HostError> {
        Err("not sent".into())
    }
    let now = Instant::now();
    let drag = |(runtime, window): &mut Pair| {
        runtime.pending_move = Some(at(150, 120));
        runtime.flush_move_with(window, refuse)
    };
    let fall = |(runtime, window): &mut Pair| {
        runtime.ground = MovementSettings::new(MovementMode::Ground, None, Some(10))
            .unwrap()
            .ground();
        runtime.ground_evaluation_needed();
        assert!(snapshot(runtime, window, BOUNDS, Some(HERE), now));
        let sent = runtime.service_ground_step_with(window, || now + PERIOD, refuse);
        runtime.ground = None;
        sent.map(|_| ())
    };
    let walk = |(runtime, window): &mut Pair| {
        walk_to(runtime, window, at(160, 100), now);
        let sent = runtime.service_directed_step_with(window, || now + PERIOD, refuse);
        runtime.reset_intent_standing("test").unwrap();
        sent.map(|_| ())
    };
    let layout = |(runtime, window): &mut Pair| {
        let smaller = ValidOriginBounds::new(150, 200, 0, 200);
        let actual = Rect::new(HERE.x, HERE.y, 160, 160);
        let sent = runtime.placement_with(window, actual, &smaller, refuse);
        assert!(runtime.correction.is_none());
        runtime.body = BodyAvailability::Ready;
        sent
    };
    let kinds: [Kind; 4] = [
        ("drag", &drag),
        ("fall", &fall),
        ("walk", &walk),
        ("layout", &layout),
    ];
    for (name, send) in kinds {
        let mut pair = semantic(now);
        assert!(send(&mut pair).is_err(), "{name}");
        let (mut runtime, mut window) = pair;
        assert_eq!(
            runtime.semantic_admission(&window, BOUNDS, false).origin,
            HERE,
            "{name}"
        );
        // The next thing she does starts where she stayed.
        cancel(&mut runtime, &mut window);
        return_selection(&mut runtime, Duration::ZERO, now);
        assert_eq!(admission(&runtime, &window), (HERE, true), "{name}");
        walk_to(&mut runtime, &window, at(60, 100), now);
        let first = step(&mut runtime, &mut window, now);
        assert_eq!(first, Some(at(90, 100)), "{name}");
    }
}

/// The notifications of a drag, late, twice and out of order.
#[test]
fn notifications_of_older_places_do_not_move_her() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    let path = [at(110, 100), at(120, 100), at(130, 100)];
    for target in path {
        runtime.pending_move = Some(target);
        runtime
            .flush_move_with(&mut window, record_request)
            .unwrap();
        assert_eq!(admission(&runtime, &window), (target, false));
    }
    // The second is answered first, then the first, the third and that again.
    for (notified, outstanding) in [(1, 1), (0, 1), (0, 1), (2, 0), (2, 0), (0, 0)] {
        let reason = notify(&mut runtime, &mut window, path[notified], now);
        assert_eq!(reason, None, "{notified}");
        assert_eq!(window.in_flight_moves.len(), outstanding);
        assert_eq!(admission(&runtime, &window).0, path[2]);
    }
    assert!(admission(&runtime, &window).1);
    walk_to(&mut runtime, &window, at(60, 100), now);
    assert_eq!(step(&mut runtime, &mut window, now), Some(at(120, 100)));

    // The same answer twice, in the middle: only a window that went back would
    // say that, so the drag ends there. This is as it was.
    let (mut runtime, mut window) = semantic(now);
    for target in path {
        runtime.pending_move = Some(target);
        runtime
            .flush_move_with(&mut window, record_request)
            .unwrap();
    }
    assert_eq!(notify(&mut runtime, &mut window, path[0], now), None);
    let again = notify(&mut runtime, &mut window, path[0], now);
    assert_eq!(again, Some("WM movement mismatch"));
    assert_eq!(admission(&runtime, &window).0, path[2]);
    cancel(&mut runtime, &mut window);
    assert_eq!(admission(&runtime, &window).0, path[0]);
}

/// The window turns up at a place nobody asked for, with several requests out.
/// The caller cancels, and then nothing is outstanding.
#[test]
fn a_mismatch_with_several_requests_out_ends_them_all() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    for target in [at(110, 100), at(120, 100), at(130, 100)] {
        runtime.pending_move = Some(target);
        runtime
            .flush_move_with(&mut window, record_request)
            .unwrap();
    }
    let foreign = at(70, 80);
    let reason = notify(&mut runtime, &mut window, foreign, now);
    assert_eq!(reason, Some("WM movement mismatch"));
    cancel(&mut runtime, &mut window);
    assert!(window.in_flight_moves.is_empty());
    assert_eq!(admission(&runtime, &window), (foreign, true));
    // The rest of their notifications are old.
    assert_eq!(notify(&mut runtime, &mut window, at(120, 100), now), None);
    walk_to(&mut runtime, &window, at(70 + 50, 80), now);
    assert_eq!(step(&mut runtime, &mut window, now), Some(at(80, 80)));
}

/// No notification at all: the deadline looks at the window.
#[test]
fn after_a_timeout_she_is_where_the_window_is() {
    let now = Instant::now();
    for live in [at(110, 100), HERE, at(104, 90)] {
        let (mut runtime, mut window) = semantic(now);
        walk_to(&mut runtime, &window, at(160, 100), now);
        step(&mut runtime, &mut window, now).unwrap();
        let deadline = runtime.confirmation_deadline.unwrap();
        let size = runtime.committed_size().unwrap();
        runtime
            .check_confirmation_timeout_with(
                &mut window,
                || deadline,
                || Ok((live, size)),
                |_| Ok(()),
            )
            .unwrap();
        assert!(window.in_flight_moves.is_empty());
        assert_eq!(admission(&runtime, &window), (live, true));
        runtime.reset_intent_standing("test").unwrap();
        return_selection(&mut runtime, Duration::ZERO, now);
        walk_to(&mut runtime, &window, at(live.x + 50, live.y), now);
        let next = step(&mut runtime, &mut window, now);
        assert_eq!(next, Some(at(live.x + 10, live.y)));
    }
}

/// After a carry past the edge she comes back in steps. Each one starts from
/// where she is, so a step that is already done is not sent again.
#[test]
fn the_return_after_a_carry_starts_each_step_where_she_is() {
    let now = Instant::now();
    let (mut runtime, mut window) = setup(now);
    runtime.ground = None;
    let (from, to) = (at(-100, 40), at(0, 40));
    seen(&mut runtime, &mut window, from);
    window.requested_origin = from;
    runtime.carry.release_past_the_edge(from, to);
    runtime.finish_drag_placement(&window, from, now);
    let mut places = Vec::new();
    let mut time = now;
    while let Some(due) = runtime.return_due() {
        time = due.max(time);
        let sent = runtime
            .return_step(&mut window, time, |w, p| {
                places.push(p);
                record_request(w, p)
            })
            .unwrap();
        if sent && !window.in_flight_moves.is_empty() {
            let target = window.requested_origin();
            assert_eq!(admission(&runtime, &window), (target, false));
            assert_eq!(notify(&mut runtime, &mut window, target, time), None);
        }
        assert!(places.len() < 200);
    }
    assert_eq!(places.last(), Some(&to));
    assert!(places.windows(2).all(|pair| pair[0].x < pair[1].x));
    assert_eq!(admission(&runtime, &window).0, to);

    // The window is found at the end of the way already: nothing to send.
    let (mut runtime, mut window) = setup(now);
    runtime.ground = None;
    seen(&mut runtime, &mut window, from);
    window.requested_origin = from;
    runtime.carry.release_past_the_edge(from, to);
    runtime.finish_drag_placement(&window, from, now);
    seen(&mut runtime, &mut window, to);
    window.requested_origin = to;
    while let Some(due) = runtime.return_due() {
        time = due.max(time) + Duration::from_secs(1);
        runtime
            .return_step(&mut window, time, |_, p| panic!("sent to {p} again"))
            .unwrap();
    }
    assert_eq!(admission(&runtime, &window).0, to);
}

/// A stroke waits for the step under it. Then it is petting where she stands,
/// and the walk goes nowhere else.
#[test]
fn a_waiting_pet_starts_where_the_step_ended() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    let walk = Command::Walk(at(160, 100));
    admit(&mut runtime, &window, walk, ActionOrigin::Routine);
    return_selection(&mut runtime, PERIOD, now);
    let target = step(&mut runtime, &mut window, now).unwrap();
    stroke(&mut runtime, &window, 100, now + PERIOD);
    assert!(runtime.pending_pet.is_some());
    let serve = |runtime: &mut ProbeRuntime, window: &ManagedProbeWindow| {
        runtime
            .service_pending_pet(window, BOUNDS, false, now + PERIOD, None)
            .unwrap()
    };
    assert!(!serve(&mut runtime, &window));
    notify(&mut runtime, &mut window, target, now + PERIOD);
    assert!(serve(&mut runtime, &window));
    assert_eq!(admission(&runtime, &window).0, target);
    assert!(runtime.intent.as_ref().unwrap().manual_reaction_active());
}

/// Moved from outside, then dragged back to where she was asked to be last:
/// nothing is sent, because that request is still the latest one. Then the
/// notification of the outside move ends the gesture. This is as it was.
#[test]
fn a_drag_back_to_the_last_requested_place_sends_nothing() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    let outside = at(150, 130);
    seen(&mut runtime, &mut window, outside);
    runtime.pending_move = Some(HERE);
    runtime
        .flush_move_with(&mut window, |_, p| panic!("sent to {p}"))
        .unwrap();
    assert!(runtime.pending_move.is_none());
    assert_eq!(admission(&runtime, &window).0, outside);
    let reason = notify(&mut runtime, &mut window, outside, now);
    assert_eq!(reason, Some("WM movement mismatch"));
    cancel(&mut runtime, &mut window);
    assert_eq!(admission(&runtime, &window), (outside, true));
    // From then on the same drag is sent.
    runtime.pending_move = Some(HERE);
    runtime
        .flush_move_with(&mut window, record_request)
        .unwrap();
    assert_eq!(window.in_flight_moves, [HERE]);
}

/// Her canvas at any place, also partly off the desktop, and at both sizes she
/// is drawn in. A place on the desktop, on her, and back.
#[test]
fn a_place_on_the_desktop_is_the_same_pixel_of_her_wherever_she_is() {
    for edge in [380, 1024] {
        let size = Size::new(edge, edge);
        for origin in [at(0, 0), at(-300, -41), at(2500, 1300), at(-32768, 32767)] {
            let canvas = Canvas { origin, size };
            let last = edge as i32 - 1;
            for (x, y) in [
                (0, 0),
                (1, last),
                (last, 0),
                (last, last),
                (-1, 5),
                (5, last + 1),
            ] {
                let on_desktop = at(origin.x + x, origin.y + y);
                let on_her = canvas.point_from_desktop(on_desktop).unwrap();
                assert_eq!(on_her.pixel(), [x, y]);
                assert_eq!(on_her.point(), at(x, y));
            }
        }
        // The two ways to the same pixel agree: from the event, and from where
        // the hand is on the desktop.
        for (x, y) in [(0, 0), (17, 379), (-5, 3), (i16::MAX, i16::MIN)] {
            let canvas = Canvas {
                origin: at(-120, 640),
                size,
            };
            let hand = at(-120 + i32::from(x), 640 + i32::from(y));
            assert!(canvas.point_from_desktop(hand) == Some(canvas_from_surface(x, y)));
        }
    }
    // Too far apart to count is not on her. It must neither wrap nor saturate
    // onto a pixel she has.
    let far = |origin, place| {
        let size = Size::new(380, 380);
        Canvas { origin, size }.point_from_desktop(place).is_none()
    };
    assert!(far(at(i32::MIN, 0), at(0, 0)));
    assert!(far(at(0, i32::MIN), at(0, i32::MAX)));
    assert!(far(at(i32::MAX, 0), at(-2, 0)));
    assert!(!far(at(i32::MAX, 0), at(-1, 0)));
}

/// The end of a right click and a waiting pet look for her under a place of
/// the desktop: where the window is, and not where a step will take her.
#[test]
fn a_hand_on_the_desktop_is_on_her_where_her_window_is() {
    let now = Instant::now();
    let (mut runtime, mut window) = semantic(now);
    let hand = at(140, 160); // 40, 60 on her
    let hit = |runtime: &ProbeRuntime, shown| {
        let on_her = CanvasPoint::new(hand.x - HERE.x, hand.y - HERE.y);
        assert_eq!(
            runtime.body_hit_from_desktop(hand, HERE),
            runtime.body_hit(on_her)
        );
        runtime.body_hit_from_desktop(hand, shown)
    };
    assert!(hit(&runtime, HERE));
    runtime
        .move_window(&mut window, at(150, 100), record_request)
        .unwrap();
    assert!(hit(&runtime, window.confirmed_origin()));
    assert!(!hit(&runtime, at(1000, 1000)));
    assert!(!hit(&runtime, at(i32::MIN, i32::MIN)));
    runtime.input_fence.blocked = true;
    assert!(!hit(&runtime, HERE));
}

/// The routine measures its walks by the canvas she is drawn on now, up to one
/// and a quarter of its 160 px, and not by the size a presenter began with.
#[test]
fn the_routine_walks_by_her_committed_size() {
    let now = Instant::now();
    let bounds = ValidOriginBounds::new(-1000, 1000, -1000, 1000);
    for began in [160, 640] {
        let (mut runtime, window) = semantic(now);
        let extent = crate::presentation::ClientExtent::new(Size::new(began, began)).unwrap();
        runtime.frames = FrameGeometry::new(extent);
        assert_eq!(runtime.committed_size().unwrap(), Size::new(160, 160));
        let mut routine = autonomy::QuietRoutine::new(7);
        routine.settled(0, HERE);
        runtime.brain.routine = Some(routine);
        let (mut time, mut furthest, mut walks) = (now, 0, 0);
        for _ in 0..4000 {
            time += Duration::from_secs(20);
            let (accepted, _) = runtime
                .routine_turn(&window, bounds, 0, false, time, None)
                .unwrap();
            if !accepted {
                continue;
            }
            if let Some(target) = runtime.intent.as_ref().unwrap().walk_target() {
                furthest = furthest.max((target.x - HERE.x).abs());
                walks += 1;
            }
            runtime.reset_intent_standing("test").unwrap();
            return_selection(&mut runtime, Duration::ZERO, now);
        }
        assert!(walks > 50, "{walks}");
        assert!((150..=200).contains(&furthest), "{began}: {furthest}");
    }
}

/// Every source file under `dir` without its tests, as path and text.
fn sources(dir: &str) -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut found, mut dirs) = (Vec::new(), vec![root.join(dir)]);
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(&root).unwrap().to_str().unwrap();
            if path.is_dir() {
                if name != "probe_tests" {
                    dirs.push(path);
                }
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let tests = text.find("#[cfg(test)]\nmod tests {");
                let code = &text[..tests.unwrap_or(text.len())];
                found.push((name.to_owned(), code.to_owned()));
            }
        }
    }
    found.sort();
    assert!(found.len() > 5);
    found
}

/// Whether the code, without its comments, uses this whole word.
fn names(code: &str, word: &str) -> bool {
    code.lines()
        .map(|line| line.split("//").next().unwrap())
        .flat_map(|line| line.split(|c: char| !c.is_alphanumeric() && c != '_'))
        .any(|found| found == word)
}

/// Her place and the desktop know no window system and no character. The window
/// knows nothing of her place.
#[test]
fn her_place_and_the_window_do_not_know_each_other() {
    for own in [include_str!("../world.rs"), include_str!("../desktop.rs")] {
        for other in [
            "x11",
            "x11rb",
            "direct",
            "ManagedProbeWindow",
            "ProbeRuntime",
        ] {
            assert!(!names(own, other), "{other}");
        }
    }
    for (file, code) in sources("x11") {
        assert!(!names(&code, "World") && !names(&code, "world"), "{file}");
    }
}

/// Who reads where the window was sent or seen. A rule of movement or admission
/// belongs to [`ProbeRuntime::position`] and never in this list.
#[test]
fn only_the_transport_input_attention_logs_saving_and_proofs_read_the_window() {
    const READERS: [(&str, &str); 18] = [
        // The window itself, and what is passed on between it and her.
        ("lib.rs", "flush_move_with"),
        ("lib.rs", "placement_with"),
        ("lib.rs", "enable"),
        ("runtime_movement.rs", "observed"),
        ("runtime_movement.rs", "debug_check_follower"),
        // The hand is on the window.
        ("runtime_input.rs", "body_press_with"),
        ("runtime_input.rs", "service_pending_pet"),
        // She looks from where she is seen.
        ("runtime_presentation.rs", "service_admitted_direct_turn"),
        // Logs.
        ("runtime_flight.rs", "end_flight"),
        ("runtime_movement.rs", "check_confirmation_timeout_with"),
        // Saving, and the proofs that the window is where it was sent.
        ("lib.rs", "snapshot_position"),
        ("lib.rs", "restore_visibility_input_with"),
        ("lib.rs", "observation_target"),
        ("held.rs", "owns"),
        ("held.rs", "return_ready"),
        ("runtime_movement.rs", "finish_drag_placement"),
        ("runtime_movement.rs", "refresh_ordinary_layout"),
        // The owner loop: a log, the trace of a carry, and the drag release.
        ("lib.rs", "run_probe"),
    ];
    let mut found = std::collections::BTreeSet::new();
    for (file, code) in sources("") {
        if file.starts_with("x11/") {
            continue;
        }
        let mut function = "";
        for line in code.lines() {
            if let Some((_, rest)) = line.split_once("fn ") {
                let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_');
                function = &rest[..end.unwrap_or(rest.len())];
            }
            let reads = [".confirmed_origin", ".requested_origin"];
            if reads.iter().any(|read| line.contains(read)) {
                found.insert((file.clone(), function.to_owned()));
            }
            // One query of the window also tells where she is.
            if line.contains("query_actual_root_geometry") {
                let here = (file.as_str(), function);
                assert_eq!(here, ("runtime_movement.rs", "look_at_window"));
            }
        }
    }
    let expected = READERS.map(|(file, function)| (file.to_owned(), function.to_owned()));
    assert_eq!(found, expected.into());
}

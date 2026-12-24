//! Flight ownership through the production press, motion, release, step and
//! confirmation functions. Only the X server is absent.
use super::*;
use crate::direct::{Capabilities, Landing, PerformanceTransitions, Physical, Pose};
use crate::geometry::ValidOriginBounds;
use crate::movement::{MovementMode, MovementSettings};
use x11rb::protocol::xproto::{ButtonPressEvent, KeyButMask, Motion};

impl std::ops::Add<(i32, i32)> for Point {
    type Output = Self;
    fn add(self, (x, y): (i32, i32)) -> Self {
        Self::new(self.x + x, self.y + y)
    }
}

const ROOT: Size = Size::new(3000, 2000);
const BOUNDS: ValidOriginBounds = ValidOriginBounds::new(0, 840, 0, 640);
const PERIOD: Duration = Duration::from_millis(16);
const START: Point = Point::new(100, 100);
const PIN: Point = Point::new(60, 50);

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn caps(physical: Physical) -> Capabilities {
    Capabilities {
        springs: [None; 8],
        held_pins: Some([[PIN.x, PIN.y], [99, 50]]),
        walk_edges_per_second: 0.5,
        posture: None,
        pet: None,
        reactions: true,
        idle_cue_standing: false,
        idle_cue_sitting: false,
        seated_pet: false,
        standing_pet: false,
        transitions: true,
        overlay_channels: 0,
        pose_channels: direct::PoseChannels::NONE,
        pose_transitions: direct::PoseTransitions::NONE,
        physical,
    }
}

const FLYING: Physical = Physical {
    airborne: Some(PerformanceTransitions {
        entry_ms: None,
        exit_ms: None,
    }),
    land: Some(Landing {
        duration: Duration::from_millis(400),
        transitions: PerformanceTransitions {
            entry_ms: Some(0),
            exit_ms: None,
        },
    }),
};

struct Rig {
    r: ProbeRuntime,
    w: ManagedProbeWindow,
    base: Instant,
    /// X server and frame time, in ms.
    time: u64,
    pointer: Point,
}

impl Rig {
    fn new(ground: bool, physical: Physical) -> Self {
        let base = Instant::now();
        let mut r = ProbeRuntime::test_input_enabled();
        let w = crate::tests::test_window();
        direct::install_test_coverage(&mut r, w.window, base, false);
        r.body = BodyAvailability::Ready;
        if ground {
            r.ground = MovementSettings::new(MovementMode::Ground, None, Some(60))
                .unwrap()
                .ground();
        }
        r.movement_period = PERIOD;
        r.intent = Some(
            intentional::Intentional::new(1.0, ms(8), caps(physical), 0).with_transitions(ms(250)),
        );
        let mut routine = autonomy::QuietRoutine::new(1);
        routine.settled(0, START);
        r.routine = Some(routine);
        r.preferences = Some(settings::Preferences::load(
            std::env::temp_dir().join("missing-roomie-flight/settings.conf"),
            false,
        ));
        Self {
            r,
            w,
            base,
            time: 1000,
            pointer: Point::new(180, 180),
        }
    }

    fn at(&self, time: u64) -> Instant {
        self.base + ms(time)
    }

    fn now(&self) -> Instant {
        self.at(self.time)
    }

    fn intent(&self) -> &intentional::Intentional {
        self.r.intent.as_ref().unwrap()
    }

    fn home(&self) -> Option<Point> {
        self.r.routine.as_ref().unwrap().anchor()
    }

    /// One positive returned frame.
    fn frame(&mut self) -> direct::Selection {
        self.time += 8;
        let (time, now) = (ms(self.time), self.now());
        let intent = self.r.intent.as_mut().unwrap();
        let selection = intent.sample(time, ms(8)).unwrap();
        intent.returned(selection, time, now).unwrap();
        self.r.retarget_grip();
        self.flush();
        selection
    }

    /// `flush_move` and an immediate confirmation.
    fn flush(&mut self) {
        let before = self.w.requested_origin();
        self.r.flush_move_with(&mut self.w, send).unwrap();
        if self.w.requested_origin() != before {
            self.confirm(self.time);
        }
    }

    fn event(&self, detail: u8) -> ButtonPressEvent {
        let origin = self.w.confirmed_origin();
        ButtonPressEvent {
            response_type: 4,
            detail,
            time: self.time as u32,
            root: 1,
            event: self.w.window,
            root_x: self.pointer.x as i16,
            root_y: self.pointer.y as i16,
            event_x: (self.pointer.x - origin.x) as i16,
            event_y: (self.pointer.y - origin.y) as i16,
            same_screen: true,
            state: KeyButMask::from(0u16),
            ..Default::default()
        }
    }

    fn press(&mut self, button: u8) {
        self.time += 1;
        let (event, now) = (self.event(button), self.now());
        self.r.offer_motion(&Event::ButtonPress(event));
        assert!(self.r.accepts_input());
        self.r
            .body_press_with(
                &mut self.w,
                &event,
                1,
                false,
                || now,
                |_, w| Ok(w.confirmed_origin()),
                |_, _| Ok((x11rb::protocol::xproto::GrabStatus::SUCCESS, 1)),
            )
            .unwrap();
        if self.r.wants_throw() {
            self.r.begin_throw(event.time, self.pointer, ROOT);
        }
    }

    fn motion_event(&self) -> MotionNotifyEvent {
        let e = self.event(0);
        MotionNotifyEvent {
            response_type: 6,
            detail: Motion::NORMAL,
            sequence: 1,
            time: e.time,
            root: 1,
            event: e.event,
            child: 0,
            root_x: e.root_x,
            root_y: e.root_y,
            event_x: e.event_x,
            event_y: e.event_y,
            state: e.state,
            same_screen: true,
        }
    }

    /// A motion that ends its event batch.
    fn motion(&mut self, to: Point) {
        self.queue(to);
        self.flush();
    }

    /// The owner loop's motion arm. More events of the batch may follow.
    fn queue(&mut self, to: Point) {
        self.time += 2;
        self.pointer = to;
        let event = self.motion_event();
        self.r.offer_motion(&Event::MotionNotify(event));
        assert!(self.r.accepts_input());
        self.r.accept_motion(&event);
        if self.r.interaction.is_dragging() && self.r.carry.active() {
            self.r.grip_motion(to, BOUNDS, false).unwrap();
        } else if let HostAction::MoveWindow { target } =
            self.r.interaction.handle_motion(to, event.time, &BOUNDS)
        {
            if !self.r.grip_motion(to, BOUNDS, true).unwrap() {
                self.r.reset_intent_standing("drag started").unwrap();
                self.r.pending_move = Some(target);
            }
        }
    }

    /// The owner loop's left release arm. The release position stays
    /// outstanding unless she already is there.
    fn release(&mut self) -> Point {
        self.time += 1;
        let event = self.event(1);
        self.r.offer_motion(&Event::ButtonRelease(event));
        let displacement = self.r.finish_throw(&event);
        let HostAction::ReleaseGrabAndMoveWindow { target, .. } = self
            .r
            .interaction
            .handle_left_release_on_body(self.pointer, false, event.time, &BOUNDS)
        else {
            panic!("missing drag release")
        };
        let target = self
            .r
            .release_or_launch(self.pointer, target, displacement)
            .unwrap();
        if target != self.w.requested_origin() {
            send(&mut self.w, target).unwrap();
        }
        self.r.pointer.release_with(|| Ok(())).unwrap();
        self.r.safety.clear();
        let now = self.now();
        self.r.finish_drag_placement(&self.w, target, now);
        target
    }

    /// Drag her to `origin` and rest there. `shown` draws Held frames.
    fn carry(&mut self, origin: Point, shown: bool) {
        self.press(1);
        self.motion(self.pointer + (12, 0));
        if shown {
            self.frame();
            assert!(self.intent().attached());
        }
        let grip = if shown {
            PIN
        } else {
            // Every press in these tests is 80,80 inside the body.
            Point::new(80, 80)
        };
        for _ in 0..60 {
            self.motion(origin + (grip.x, grip.y));
        }
        // The hand keeps at least one pixel of the pin on the screen.
        assert_eq!(self.w.confirmed_origin().y, origin.y);
        assert_eq!(self.w.confirmed_origin().x, origin.x.min(939));
    }

    /// Move `step` px every 2 ms for 80 ms, ending at `origin`, and let go.
    fn throw(&mut self, origin: Point, step: (i32, i32), shown: bool) -> Point {
        self.carry(origin + (-40 * step.0, -40 * step.1), shown);
        for _ in 0..40 {
            self.motion(self.pointer + step);
        }
        // One more event settles the position before the release.
        self.release()
    }

    fn confirm(&mut self, time: u64) -> Option<&'static str> {
        let origin = self.w.requested_origin();
        self.notify(origin, time)
    }

    fn notify(&mut self, origin: Point, time: u64) -> Option<&'static str> {
        let pending = self.r.ordinary_target_pending(&self.w);
        let size = self.r.committed_size().unwrap();
        let reconciliation = self.w.reconcile_origin(origin, size);
        let now = self.at(time);
        self.r
            .settle_ordinary_notification(&self.w, reconciliation, pending, now)
            .unwrap()
    }

    /// A synthetic notice verified against the live origin, as the owner loop
    /// asks for while `unplaced` is set, and the cancellation it may cause.
    fn live(&mut self, origin: Point) {
        assert!(self.r.unplaced);
        let pending = self.r.ordinary_target_pending(&self.w);
        let event = x11rb::protocol::xproto::ConfigureNotifyEvent {
            response_type: 0x80 | 22,
            x: origin.x as i16,
            y: origin.y as i16,
            width: self.w.width,
            height: self.w.height,
            ..Default::default()
        };
        let rec = self.w.verify_configure_notify(&event, origin);
        let now = self.now();
        let settled = self
            .r
            .settle_ordinary_notification(&self.w, rec, pending, now)
            .unwrap();
        if settled.is_some() {
            self.cancel();
        }
    }

    fn step(&mut self, time: u64) -> bool {
        assert!(self.r.direct_interaction_admitted(&self.w, false, false));
        let now = self.at(time);
        let sent = self.r.flight_step(&mut self.w, now, send).unwrap();
        // The presenter keeps drawing while a step is outstanding.
        assert!(self.r.direct_interaction_admitted(&self.w, false, false));
        sent
    }

    /// Fly to the end: a step at its due time plus `late`, each confirmed
    /// after `wait`. Returns `(flight ms, origin)` per confirmed step.
    fn land(&mut self, clock: u64, late: Late, wait: u64) -> Vec<(u64, Point)> {
        let mut path = Vec::new();
        let mut time = clock;
        while self.r.flight.is_some() {
            let due = self.r.flight_due().unwrap();
            let due = due.duration_since(self.base).as_nanos().div_ceil(1_000_000) as u64;
            time = due.max(time) + late(path.len());
            assert_eq!(self.r.drag_save, None);
            self.step(time);
            path.push((time - clock, self.w.requested_origin()));
            time += wait;
            if !self.w.in_flight_moves.is_empty() {
                assert_eq!(self.confirm(time), None);
            }
            assert!(path.len() < 2000);
        }
        self.time = time;
        path
    }

    /// Let ground mode finish its ordinary fall. Plane mode does nothing.
    fn fall(&mut self) {
        for _ in 0..1000 {
            self.time += 16;
            let (now, at) = (self.now(), self.w.confirmed_origin());
            let size = self.r.committed_size().unwrap();
            self.r
                .evaluate_ground_with(
                    &mut self.w,
                    &BOUNDS,
                    || {
                        Ok(Some(geometry::Rect::new(
                            at.x,
                            at.y,
                            size.width,
                            size.height,
                        )))
                    },
                    |_, _, _| Ok(()),
                    || now,
                )
                .unwrap();
            if self
                .r
                .service_ground_step_with(&mut self.w, || now, send)
                .unwrap()
            {
                self.confirm(self.time + 1);
            }
        }
    }

    /// One complete autonomous walk, at this fixture's 1 px/s.
    fn walk(&mut self, to: Point) {
        self.frame();
        let host = self.r.semantic_admission(&self.w, BOUNDS, false);
        let outcome = self.r.intent.as_mut().unwrap().admit(
            intentional::Command::Walk(to),
            intentional::ActionOrigin::Developer,
            host,
            &mut crate::intentional::no_reactions,
        );
        assert!(
            matches!(outcome, Ok(intentional::AdmitOutcome::Accepted(_))),
            "walk refused"
        );
        for _ in 0..1000 {
            self.frame();
            let now = self.now();
            if self
                .r
                .service_directed_step_with(&mut self.w, || now, send)
                .unwrap()
            {
                self.confirm(self.time);
            }
            if self.w.confirmed_origin() == to {
                return;
            }
        }
        panic!("the walk never arrived");
    }

    fn cancel(&mut self) {
        self.r
            .cancel_with(&mut self.w, |p| p.release_with(|| Ok(())).map(|_| ()))
            .unwrap();
    }
}

fn send(w: &mut ManagedProbeWindow, p: Point) -> Result<(), HostError> {
    w.requested_origin = p;
    w.in_flight_moves.push_back(p);
    Ok(())
}

/// How late the step with this index is served, in ms.
type Late<'a> = &'a dyn Fn(usize) -> u64;

/// Resting at 300,300 and thrown up and to the right, everywhere below.
const THROW: (i32, i32) = (3, -3);
const FROM: Point = Point::new(300, 300);

#[test]
fn the_release_position_starts_the_clock_and_waiting_costs_no_distance() {
    for ground in [false, true] {
        let mut expected: Option<Vec<(u64, Point)>> = None;
        for delay in [0, 5, 50, 149] {
            let mut rig = Rig::new(ground, FLYING);
            let release = rig.throw(FROM, THROW, true);
            assert_eq!(release, FROM);
            let clock = rig.time + delay;
            // The carry had already confirmed this very position.
            if rig.r.flight_due().is_none() {
                rig.confirm(clock);
            }
            let start = rig.r.flight.as_ref().unwrap().clock.unwrap();
            let clock = start.duration_since(rig.base).as_millis() as u64;
            assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
            let path = rig.land(clock, &|_| 0, 1);
            assert_eq!(path[0].0, 16);
            match &expected {
                None => expected = Some(path),
                Some(expected) => assert_eq!(&path, expected),
            }
            let landing = rig.w.confirmed_origin();
            assert_eq!(landing.y, BOUNDS.max_y);
            assert_eq!(rig.r.drag_save.take(), Some(landing));
            assert_eq!(rig.home(), Some(landing));
            assert_eq!(rig.r.ground.is_some(), ground);
            // Exactly once: a repeated notice neither lands nor saves again.
            rig.confirm(rig.time + 1);
            assert_eq!(rig.r.drag_save, None);
        }
    }
}

#[test]
fn an_outstanding_release_position_delays_the_flight_and_can_refuse_it() {
    for ground in [false, true] {
        for refused in [false, true] {
            let mut rig = Rig::new(ground, FLYING);
            rig.carry(Point::new(180, 420), true);
            for _ in 0..40 {
                rig.motion(rig.pointer + THROW);
            }
            // The last pointer move arrives together with the release.
            rig.pointer = rig.pointer + (5, -5);
            let release = rig.release();
            assert_eq!(rig.w.confirmed_origin(), Point::new(300, 300));
            assert_eq!(release, Point::new(305, 295));
            assert!(rig.r.flight.is_some() && rig.r.flight_due().is_none());
            let early = rig.now() + ms(100);
            assert!(!rig.r.flight_step(&mut rig.w, early, send).unwrap());
            if refused {
                let reason = rig.notify(Point::new(250, 250), rig.time + 9);
                assert!(reason.is_some());
                rig.cancel();
                assert!(rig.r.flight.is_none() && !rig.r.carry.repair);
                assert_eq!(rig.home(), Some(START));
                assert!(rig.r.unplaced);
                assert_eq!(rig.intent().planned_pose(), Pose::Idle);
            } else {
                let clock = rig.time + 120;
                assert_eq!(rig.confirm(clock), None);
                assert_eq!(rig.land(clock, &|_| 0, 1)[0].0, 16);
                assert!(rig.r.drag_save.is_some());
                continue;
            }
            assert_eq!(rig.r.drag_save, None);
        }
    }
}

/// The owner loop drains a batch before `flush_move`, so the last drag move can
/// still be queued when the release from the same batch is handled.
#[test]
fn a_queued_drag_move_never_outlives_the_release() {
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Release {
        Flight,
        /// A flight that starts with a release offset.
        Outside,
        Placement,
        Recovery,
        /// An ordinary drag of a presenter without Held.
        Plain,
    }
    use Release::*;
    for ground in [false, true] {
        for kind in [Flight, Outside, Placement, Recovery, Plain] {
            // The release is at the last sent position, or at a third one.
            // Then it is confirmed before the flush, or this long after it.
            for wait in [
                None,
                Some(None),
                Some(Some(0)),
                Some(Some(50)),
                Some(Some(149)),
            ] {
                let case = (kind, ground, wait);
                let mut rig = Rig::new(ground, FLYING);
                if kind == Plain {
                    let caps = Capabilities {
                        held_pins: None,
                        ..caps(Physical::NONE)
                    };
                    rig.r.intent = Some(intentional::Intentional::new(1.0, ms(8), caps, 0));
                }
                let (from, step) = match kind {
                    Flight => (FROM, THROW),
                    Outside => (Point::new(860, 300), (-3, -3)),
                    Recovery => (Point::new(860, 300), (0, 0)),
                    Placement | Plain => (FROM, (0, 0)),
                };
                if kind == Plain {
                    rig.press(1);
                    rig.motion(rig.pointer + (120, 120));
                } else {
                    rig.carry(from + (-40 * step.0, -40 * step.1), true);
                }
                for _ in 0..40 {
                    rig.motion(rig.pointer + step);
                }
                let sent = (rig.pointer, rig.w.confirmed_origin());
                rig.queue(rig.pointer + (7, -4));
                let queued = rig.r.pending_move.expect("a queued drag move");
                rig.pointer = match wait {
                    None => sent.0,
                    Some(_) => rig.pointer + (5, -6),
                };
                let target = rig.release();
                assert!(target != queued && queued != sent.1, "{case:?}");
                assert_eq!(target == sent.1, wait.is_none(), "{case:?}");
                assert_eq!(BOUNDS.contains(target), !matches!(kind, Outside | Recovery));
                assert_eq!(rig.r.flight.is_some(), matches!(kind, Flight | Outside));

                let released = rig.time;
                if let Some(None) = wait {
                    assert_eq!(rig.confirm(released), None);
                }
                let deadline = rig.r.confirmation_deadline;
                let outstanding = matches!(wait, Some(Some(_)));
                assert_eq!(
                    deadline,
                    outstanding.then(|| rig.at(released) + CONFIRMATION_TIMEOUT)
                );
                rig.r
                    .flush_move_with(&mut rig.w, |_, p| panic!("{case:?} sent {p}"))
                    .unwrap();
                assert_eq!(rig.w.requested_origin(), target);
                assert_eq!(rig.r.confirmation_deadline, deadline);
                let clock = released + wait.flatten().unwrap_or(0);
                if outstanding {
                    assert_eq!(rig.w.in_flight_moves, [target]);
                    assert_eq!(rig.confirm(clock), None);
                }
                assert_eq!(rig.w.confirmed_origin(), target);
                assert!(!rig.r.ordinary_target_pending(&rig.w));
                match kind {
                    Flight | Outside => {
                        let started = rig.r.flight.as_ref().unwrap().clock;
                        assert_eq!(started, Some(rig.at(clock)), "{case:?}");
                        assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                        assert_eq!(rig.land(clock, &|_| 0, 1)[0].0, 16);
                        assert_eq!(rig.r.drag_save, Some(rig.w.confirmed_origin()));
                    }
                    Recovery => {
                        assert!(rig.r.carry.returning());
                        assert_eq!(rig.r.return_due(), Some(rig.at(clock)));
                        assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                    }
                    Placement | Plain => {
                        assert_eq!((rig.r.drag_save, rig.home()), (Some(target), Some(target)));
                    }
                }
            }
        }
    }
}

#[test]
fn an_earlier_drag_move_confirmed_late_never_extends_the_release_deadline() {
    let mut rig = Rig::new(false, FLYING);
    rig.carry(Point::new(180, 420), true);
    for _ in 0..39 {
        rig.motion(rig.pointer + THROW);
    }
    // This drag move was really sent, and is still unconfirmed at the release.
    rig.queue(rig.pointer + THROW);
    rig.r.flush_move_with(&mut rig.w, send).unwrap();
    let earlier = rig.w.requested_origin();
    rig.pointer = rig.pointer + (5, -5);
    let release = rig.release();
    let deadline = Some(rig.now() + CONFIRMATION_TIMEOUT);
    assert_eq!(rig.w.in_flight_moves, [earlier, release]);
    assert_eq!(rig.notify(earlier, rig.time + 60), None);
    assert_eq!(rig.r.confirmation_deadline, deadline);
    assert!(rig.r.flight.as_ref().unwrap().clock.is_none());
    assert_eq!(rig.confirm(rig.time + 90), None);
    let clock = rig.r.flight.as_ref().unwrap().clock;
    assert_eq!(clock, Some(rig.at(rig.time + 90)));
}

#[test]
fn rate_slow_confirmations_and_a_long_stall_keep_path_place_and_duration() {
    let mut landing = None;
    let stall = |step| if step == 7 { 400 } else { 0 };
    let cases: [(u64, Late, u64); 7] = [
        (7, &|_| 0, 1),
        (16, &|_| 0, 1),
        (66, &|_| 0, 1),
        (250, &|_| 0, 1),
        (16, &|_| 0, 30),
        (16, &|_| 0, 149),
        (16, &stall, 1),
    ];
    for (period, late, wait) in cases {
        let mut rig = Rig::new(false, FLYING);
        rig.r.movement_period = ms(period);
        rig.throw(FROM, THROW, true);
        let mut reference = rig.r.flight.as_ref().unwrap().flight;
        let end = reference.duration();
        let clock = rig.time;
        let path = rig.land(clock, late, wait);
        for &(time, origin) in &path {
            // Every step is where real time puts her, however late it is.
            assert_eq!(origin, reference.at(ms(time)).target);
        }
        let (time, origin) = *path.last().unwrap();
        // Nothing is ever delayed by more than the lateness of one step.
        let overdue = ms(time).checked_sub(end).unwrap();
        assert!(overdue <= ms(1 + wait.max(late(7))), "{period} {overdue:?}");
        assert_eq!(*landing.get_or_insert(origin), origin);
    }
}

#[test]
fn every_failed_throw_condition_is_todays_placement() {
    enum Case {
        NoAirborne,
        Gentle,
        Skipped,
        Paused,
        LayerChanged,
        Level,
        Down,
    }
    use Case::*;
    for ground in [false, true] {
        for case in [
            NoAirborne,
            Gentle,
            Skipped,
            Paused,
            LayerChanged,
            Level,
            Down,
        ] {
            let physical = if matches!(case, NoAirborne) {
                Physical::NONE
            } else {
                FLYING
            };
            let mut rig = Rig::new(ground, physical);
            let (from, step) = match case {
                Gentle => (FROM, (0, 0)),
                Level => (Point::new(400, BOUNDS.max_y), (3, 0)),
                Down => (Point::new(400, BOUNDS.max_y), (3, 1)),
                _ => (FROM, THROW),
            };
            rig.carry(
                from + (
                    -40 * step.0,
                    if matches!(case, Down) {
                        0
                    } else {
                        -40 * step.1
                    },
                ),
                true,
            );
            for i in 0..40 {
                if i == 20 && matches!(case, Skipped) {
                    let event = Event::MotionNotify(rig.motion_event());
                    rig.r.offer_motion(&event);
                }
                rig.motion(rig.pointer + step);
            }
            match case {
                Paused => rig.r.paused = true,
                LayerChanged => {
                    rig.r.interrupt_intent("layer changed").unwrap();
                    rig.r.interrupt_ground(&mut rig.w);
                    rig.r.reset_intent_standing("layer changed").unwrap();
                    assert!(rig.r.carry.drag.is_some());
                }
                _ => {}
            }
            let origin = rig.release();
            assert!(rig.r.flight.is_none());
            assert!(!rig.r.unplaced);
            assert_eq!(rig.intent().planned_pose(), Pose::Idle);
            if matches!(case, Down) {
                // Below the floor: today's recovery, not a flight.
                assert!(origin.y > BOUNDS.max_y && rig.r.carry.returning());
                continue;
            }
            if !rig.w.in_flight_moves.is_empty() {
                rig.confirm(rig.time);
            }
            assert_eq!(rig.r.drag_save, Some(origin));
            assert_eq!(rig.home(), Some(origin));
        }
    }
}

#[test]
fn a_throw_before_any_held_frame_flies_from_the_press_position() {
    let mut rig = Rig::new(false, FLYING);
    let release = rig.throw(FROM, THROW, false);
    assert_eq!(release, FROM);
    assert!(rig.r.flight.is_some());
    let first = rig.frame();
    assert_eq!((first.pose, first.transition), (Pose::Airborne, None));
    assert_eq!(first.pin_weight, None);
    rig.land(rig.time, &|_| 0, 1);
    assert_eq!(rig.r.drag_save, Some(rig.w.confirmed_origin()));
}

#[test]
fn airborne_gets_the_fixed_release_and_land_plays_once_before_idle() {
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    let clock = rig.time;
    let first = rig.frame();
    assert_eq!(first.pose, Pose::Airborne);
    assert_eq!(first.pin_weight, Some(1_000_000));
    let mut release = 0;
    while rig.frame().transition.is_some() {
        release += 1;
        assert_eq!(rig.intent().planned_pose(), Pose::Airborne);
    }
    // 250 ms of 8 ms frames, although no step was confirmed meanwhile.
    assert_eq!(release, 31);
    let looping = rig.frame();
    assert_eq!((looping.pose, looping.pin_weight), (Pose::Airborne, None));
    // Commands wait for the landing.
    let host = rig.r.semantic_admission(&rig.w, BOUNDS, false);
    assert!(!host.ready);

    rig.time = clock;
    rig.land(clock, &|_| 0, 1);
    rig.time += 2000;
    let mut poses = vec![rig.frame()];
    assert_eq!((poses[0].pose, poses[0].transition), (Pose::Land, None));
    while poses.last().unwrap().pose == Pose::Land {
        poses.push(rig.frame());
        assert!(poses.len() < 100);
    }
    assert_eq!(poses.last().unwrap().pose, Pose::Idle);
    assert!(poses.len() >= 400 / 8);
    assert!(!rig.intent().press_interrupts());

    // Without a Land performance the landing returns to Idle.
    let only = Physical {
        land: None,
        ..FLYING
    };
    let mut rig = Rig::new(false, only);
    rig.throw(FROM, THROW, true);
    rig.land(rig.time, &|_| 0, 1);
    assert_eq!(rig.intent().planned_pose(), Pose::Idle);
}

/// Thrown from past the right edge: one step is confirmed, still outside.
fn outside(ground: bool) -> (Rig, u64) {
    let mut rig = Rig::new(ground, FLYING);
    // Monitors all around are absent, so the carry may overhang.
    let release = rig.throw(Point::new(860, 300), (-3, -3), true);
    assert_eq!(release, Point::new(860, 300));
    assert!(!rig.r.carry.returning());
    let clock = rig.time;
    if rig.r.flight_due().is_none() {
        rig.confirm(clock);
    }
    (rig, clock)
}

#[test]
fn outside_nobody_else_corrects_and_input_reopens_only_inside() {
    for ground in [false, true] {
        let (mut rig, clock) = outside(ground);
        let mut closed = 0;
        let mut time = clock;
        loop {
            time += 16;
            rig.step(time);
            let (confirmed, live) = (rig.w.confirmed_origin(), rig.w.requested_origin());
            // A redraw or a repeated layout report sees either position.
            for actual in [confirmed, live] {
                assert!(rig.r.flight_expects(&rig.w, confirmed, actual));
            }
            assert!(!rig.r.flight_expects(&rig.w, confirmed, live + (400, 0)));
            assert!(!rig.r.accepts_input() && rig.r.placement_closes_input());
            rig.confirm(time);
            assert!(!rig.r.flight_superseded(false));
            assert!(rig.r.flight_superseded(true));
            // Nothing else moves her between two steps.
            rig.r.ground_evaluation_needed();
            let now = rig.at(time);
            let evaluated = rig.r.evaluate_ground_with(
                &mut rig.w,
                &BOUNDS,
                || panic!("no query during a flight"),
                |_, _, _| Ok(()),
                || now,
            );
            assert!(!evaluated.unwrap());
            assert!(!rig.r.ground_eligible(&rig.w, true, false));
            let r = &mut rig.r;
            assert!(!r
                .service_ground_step_with(&mut rig.w, || now, send)
                .unwrap());
            assert!(!r
                .service_directed_step_with(&mut rig.w, || now, send)
                .unwrap());
            assert!(!r.carry.repair && r.drag_save.is_none());
            if rig.r.carry.reopen {
                break;
            }
            closed += 1;
        }
        // 200 ms: twelve steps outside, the thirteenth is inside.
        assert_eq!((closed, time - clock), (12, 208));
        assert!(BOUNDS.contains(rig.w.confirmed_origin()));
        rig.r.carry.reopen = false;
        assert!(rig.r.accepts_input() && rig.r.flight.is_some());
        rig.land(clock, &|_| 0, 1);
        assert_eq!(rig.r.drag_save, Some(rig.w.confirmed_origin()));
    }
}

#[test]
fn an_interruption_repairs_only_outside_and_never_saves() {
    for ground in [false, true] {
        for past_edge in [false, true] {
            for outstanding in [false, true] {
                for how in 0..4 {
                    let (mut rig, clock) = if past_edge {
                        outside(ground)
                    } else {
                        let mut rig = Rig::new(ground, FLYING);
                        rig.throw(FROM, THROW, true);
                        let clock = rig.time;
                        (rig, clock)
                    };
                    rig.step(clock + 16);
                    let step = rig.w.requested_origin();
                    if !outstanding {
                        rig.confirm(clock + 17);
                    }
                    match how {
                        0 => rig.cancel(),
                        1 => rig.r.pause_movement(&mut rig.w, true).unwrap(),
                        2 => rig.r.end_flight(&mut rig.w, "owner operation").unwrap(),
                        _ => {
                            rig.r.end_flight(&mut rig.w, "layer changed").unwrap();
                            rig.r.interrupt_intent("layer changed").unwrap();
                            rig.r.interrupt_ground(&mut rig.w);
                        }
                    }
                    assert!(rig.r.flight.is_none() && rig.r.flight_due().is_none());
                    assert_eq!(rig.r.carry.repair, past_edge);
                    assert_eq!(rig.intent().planned_pose(), Pose::Idle);
                    assert!(rig.r.unplaced);
                    // A late confirmation, even repeated, only settles her.
                    // Retired steps are checked against the live position.
                    for time in [40, 41] {
                        if rig.w.superseded_moves.contains(&step) {
                            rig.live(step);
                        } else {
                            rig.notify(step, clock + time);
                        }
                    }
                    assert!(rig.r.unplaced);
                    assert!(!rig.r.ordinary_target_pending(&rig.w));
                    assert!(rig.r.flight.is_none());
                    assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                    assert_eq!(rig.w.confirmed_origin(), step);
                    assert_eq!(rig.intent().planned_pose(), Pose::Idle);
                    assert_eq!(rig.r.ground.is_some(), ground);
                    if let Some(ground) = &rig.r.ground {
                        assert!(ground.needs_evaluation());
                    }
                    // Ending twice is harmless.
                    rig.r.end_flight(&mut rig.w, "again").unwrap();
                }
            }
        }
    }
}

#[test]
fn a_catch_is_no_placement_and_a_tap_after_it_is_no_poke() {
    for ground in [false, true] {
        for outstanding in [false, true] {
            for button in [1, 3] {
                let mut rig = Rig::new(ground, FLYING);
                rig.throw(FROM, THROW, true);
                let clock = rig.time;
                for i in 1..=10 {
                    rig.step(clock + 16 * i);
                    if i < 10 || !outstanding {
                        rig.confirm(clock + 16 * i + 1);
                    }
                }
                let there = rig.w.requested_origin();
                rig.time = clock + 170;
                rig.pointer = there + (80, 80);
                rig.press(button);
                assert!(rig.r.flight.is_none());
                assert_eq!(rig.intent().planned_pose(), Pose::Idle);
                if outstanding {
                    assert_eq!(rig.confirm(clock + 175), None);
                }
                assert_eq!(rig.w.confirmed_origin(), there);
                if button == 3 {
                    assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                    continue;
                }
                assert!(rig.r.left_click.as_ref().unwrap().interrupted_action);
                // A tap: nothing is placed, and quitting saves nothing.
                let event = rig.event(1);
                assert_eq!(rig.r.finish_throw(&event), None);
                let action = rig.r.interaction.handle_left_release_on_body(
                    rig.pointer,
                    true,
                    event.time,
                    &BOUNDS,
                );
                assert!(matches!(
                    action,
                    HostAction::ReleaseGrabAndToggleColor { .. }
                ));
                rig.r.pointer.release_with(|| Ok(())).unwrap();
                rig.r.safety.clear();
                rig.r.left_click = None;
                assert!(rig.r.unplaced);
                assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                assert_eq!(rig.r.ground_eligible(&rig.w, true, false), ground);

                // Picked up again: a new gesture, and a new throw.
                rig.pointer = there + (80, 80);
                rig.time += 100;
                rig.throw(FROM, THROW, true);
                assert!(rig.r.flight.is_some() && rig.r.unplaced);
                rig.land(rig.time, &|_| 0, 1);
                assert_eq!(rig.home(), Some(rig.w.confirmed_origin()));
                assert!(!rig.r.unplaced);
            }
        }
    }
}

#[test]
fn a_catch_then_a_gentle_drag_places_and_a_press_during_land_is_no_poke() {
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    let clock = rig.time;
    rig.step(clock + 16);
    rig.confirm(clock + 17);
    rig.time = clock + 20;
    rig.pointer = rig.w.confirmed_origin() + (80, 80);
    rig.carry(Point::new(200, 200), true);
    let origin = rig.release();
    if !rig.w.in_flight_moves.is_empty() {
        rig.confirm(rig.time);
    }
    assert_eq!(
        (rig.r.drag_save.take(), rig.home()),
        (Some(origin), Some(origin))
    );

    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    rig.land(rig.time, &|_| 0, 1);
    rig.frame();
    assert_eq!(rig.intent().planned_pose(), Pose::Land);
    rig.pointer = rig.w.confirmed_origin() + (80, 80);
    rig.press(1);
    assert!(rig.r.left_click.as_ref().unwrap().interrupted_action);
    assert_eq!(rig.intent().planned_pose(), Pose::Idle);
}

/// After a flight ends early she can fall, be corrected or walk anywhere. None
/// of it is a placement, so quitting saves nothing and her home stays.
#[test]
fn only_a_landing_or_a_completed_drag_restores_saving() {
    for ground in [false, true] {
        for how in ["tap", "layout", "paused"] {
            for restore in ["drag", "landing"] {
                let mut rig = Rig::new(ground, FLYING);
                rig.throw(FROM, THROW, true);
                let clock = rig.time;
                assert!(rig.r.unplaced, "from the launch on");
                for i in 1..=10 {
                    rig.step(clock + 16 * i);
                    rig.confirm(clock + 16 * i + 1);
                }
                rig.time = clock + 170;
                let caught = rig.w.confirmed_origin();
                match how {
                    "tap" => {
                        rig.pointer = caught + (80, 80);
                        rig.press(1);
                        let event = rig.event(1);
                        rig.r.finish_throw(&event);
                        rig.r.interaction.handle_left_release_on_body(
                            rig.pointer,
                            true,
                            event.time,
                            &BOUNDS,
                        );
                        rig.r.pointer.release_with(|| Ok(())).unwrap();
                        rig.r.safety.clear();
                        rig.r.left_click = None;
                    }
                    "layout" => rig.cancel(),
                    _ => {
                        rig.r.pause_movement(&mut rig.w, true).unwrap();
                        rig.r.pause_movement(&mut rig.w, false).unwrap();
                    }
                }
                let unsaved = |rig: &mut Rig, moved: bool| {
                    assert_eq!(rig.w.confirmed_origin() != caught, moved, "{how}");
                    let now = rig.now();
                    rig.r
                        .routine_turn(&rig.w, BOUNDS, 0, false, now, None)
                        .unwrap();
                    assert!(rig.r.unplaced);
                    assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
                };
                unsaved(&mut rig, false);
                rig.fall();
                assert_eq!(rig.w.confirmed_origin().y == BOUNDS.max_y, ground);
                unsaved(&mut rig, ground);

                // A smaller work area pushes her somewhere new, then she walks.
                let narrow = ValidOriginBounds::new(0, 200, 0, 640);
                let at = rig.w.confirmed_origin();
                let size = rig.r.committed_size().unwrap();
                let actual = geometry::Rect::new(at.x, at.y, size.width, size.height);
                rig.r
                    .placement_with(&mut rig.w, actual, &narrow, send)
                    .unwrap();
                let target = Point::new(200, at.y);
                assert_eq!(rig.confirm(rig.time), None);
                let later = Instant::now() + CONFIRMATION_TIMEOUT;
                assert!(rig.r.check_correction(later, target, &narrow).unwrap());
                assert_eq!(rig.w.confirmed_origin(), target);
                unsaved(&mut rig, true);
                rig.walk(target + (-5, 0));
                unsaved(&mut rig, true);

                rig.pointer = rig.w.confirmed_origin() + (80, 80);
                rig.time += 100;
                let origin = if restore == "drag" {
                    rig.carry(Point::new(200, 200), true);
                    assert!(rig.r.unplaced, "a drag in progress is no placement");
                    let origin = rig.release();
                    if !rig.w.in_flight_moves.is_empty() {
                        assert!(rig.r.unplaced);
                        rig.confirm(rig.time);
                    }
                    origin
                } else {
                    rig.throw(FROM, THROW, true);
                    assert!(rig.r.unplaced);
                    rig.land(rig.time, &|_| 0, 1);
                    rig.w.confirmed_origin()
                };
                assert!(!rig.r.unplaced);
                assert_eq!(
                    (rig.r.drag_save.take(), rig.home()),
                    (Some(origin), Some(origin))
                );
                // What follows a placement is saved at Quit as always.
                rig.fall();
                assert!(!rig.r.unplaced && rig.r.drag_save.is_none());
            }
        }
    }
}

#[test]
fn a_refused_throw_names_the_rule_that_refused_it() {
    let mut rig = Rig::new(false, FLYING);
    rig.carry(FROM, true);
    let (pointer, up) = (rig.pointer, Some([200, -200]));
    let why = |rig: &Rig, d| rig.r.decide_flight(pointer, d).err();
    assert_eq!(why(&rig, up), None);
    assert_eq!(why(&rig, None), Some(Refusal::Gentle));
    rig.r.paused = true;
    assert_eq!(why(&rig, up), Some(Refusal::Paused));
    rig.r.reset_intent_standing("layer changed").unwrap();
    assert_eq!(why(&rig, up), Some(Refusal::NotHeld));

    let mut rig = Rig::new(false, FLYING);
    rig.carry(Point::new(400, BOUNDS.max_y), true);
    let floor = rig.r.decide_flight(rig.pointer, Some([200, 0]));
    assert_eq!(floor.err(), Some(Refusal::NoMovement));
}

#[test]
fn a_moved_or_unconfirmed_step_ends_the_flight_through_the_mismatch_path() {
    for ground in [false, true] {
        for timeout in [false, true] {
            let mut rig = Rig::new(ground, FLYING);
            rig.throw(FROM, THROW, true);
            let clock = rig.time;
            rig.step(clock + 16);
            let elsewhere = Point::new(500, 77);
            if timeout {
                let (now, size) = (rig.at(clock + 170), rig.r.committed_size().unwrap());
                rig.r
                    .check_confirmation_timeout_with(
                        &mut rig.w,
                        || now,
                        || Ok((elsewhere, size)),
                        |p| p.release_with(|| Ok(())).map(|_| ()),
                    )
                    .unwrap();
            } else {
                assert!(rig.notify(elsewhere, clock + 20).is_some());
                rig.cancel();
            }
            assert!(rig.r.flight.is_none());
            assert_eq!((rig.r.drag_save, rig.home()), (None, Some(START)));
            assert_eq!(rig.w.confirmed_origin(), elsewhere);
            assert!(rig.r.unplaced);
            if let Some(ground) = &rig.r.ground {
                assert!(!ground.needs_evaluation(), "gravity stays inhibited");
            }
        }
    }
}

#[test]
fn the_owner_loop_wires_every_flight_boundary_in_order() {
    let source = include_str!("../lib.rs");
    let owner = source.split_once("\nfn run_probe(").unwrap().1;
    let find = |text: &str| owner.find(text).unwrap_or_else(|| panic!("{text}"));
    // Every dequeued event passes the estimator before any filter.
    let dequeue = find("while let Some((event, sequence)) = batch.next() {");
    let offer = find("runtime.offer_motion(&event);");
    assert!(owner[dequeue..offer].lines().count() <= 2);
    // Motion is accepted only after admission, and before the drag handler.
    let motion = &owner[find("Event::MotionNotify(ev) if ev.event == window.window")..];
    let admitted = motion.find("if !runtime.accepts_input()").unwrap();
    let accepted = motion.find("runtime.accept_motion(&ev);").unwrap();
    assert!(admitted < accepted && accepted < motion.find("grip_motion").unwrap());
    // The estimate is final before the release is decided.
    assert!(
        find("let displacement = runtime.finish_throw(&ev);") < find("runtime.release_or_launch(")
    );
    // An owner operation or layer change ends a flight before frames resume.
    let superseded = find("if runtime.flight_superseded(owner.active().is_some())");
    assert!(superseded < offer);
    assert!(find("runtime.end_flight(window, \"layer changed\")?;") > offer);
    // Quitting asks for a placement, not for coordinates.
    let quit = owner.rfind(".snapshot_position(owner, None)").unwrap();
    let guard = owner.rfind("&& !runtime.unplaced").unwrap();
    assert!(guard < quit && owner[guard..quit].lines().count() < 20);
    // One handoff from the carry, which drops a move that is still queued.
    assert_eq!(owner.matches("release_or_launch(").count(), 1);
    assert!(!owner.contains("release_target("));
}

#[test]
fn the_release_into_airborne_equals_the_release_into_idle() {
    for entry_ms in [None, Some(0), Some(80), Some(500)] {
        for global in [0, 250] {
            let transitions = PerformanceTransitions {
                entry_ms,
                exit_ms: None,
            };
            let physical = Physical {
                airborne: Some(transitions),
                land: None,
            };
            let run = |thrown: bool| {
                let caps = Capabilities {
                    pose_transitions: direct::PoseTransitions {
                        idle: transitions,
                        ..direct::PoseTransitions::NONE
                    },
                    ..caps(physical)
                };
                let mut intent =
                    intentional::Intentional::new(1.0, ms(8), caps, 0).with_transitions(ms(global));
                let mut frames = Vec::new();
                for time in (8..=600).step_by(8) {
                    match time {
                        104 => assert!(intent.acquire().unwrap().is_some()),
                        208 if thrown => {
                            assert!(intent.throwable());
                            intent.launch().unwrap();
                        }
                        208 => intent.release_grip().unwrap(),
                        _ => {}
                    }
                    let selection = intent.sample(ms(time), ms(8)).unwrap();
                    intent
                        .returned(selection, ms(time), Instant::now())
                        .unwrap();
                    let stage = selection
                        .transition
                        .map(|t| t.stages.map(|s| s.map(|s| (s.duration, s.elapsed))));
                    frames.push((selection.pin_weight, stage));
                }
                frames
            };
            assert_eq!(run(true), run(false), "{entry_ms:?} {global}");
        }
    }
}

#[test]
fn physical_capabilities_are_validated() {
    let transitions = PerformanceTransitions::default();
    let land = |duration, entry_ms| {
        Some(Landing {
            duration: ms(duration),
            transitions: PerformanceTransitions {
                entry_ms,
                exit_ms: None,
            },
        })
    };
    let check = |airborne: bool, land, held: bool| {
        let mut caps = caps(Physical {
            airborne: airborne.then_some(transitions),
            land,
        });
        if !held {
            caps.held_pins = None;
        }
        caps.validate().is_ok()
    };
    assert!(check(false, None, true) && check(true, None, true));
    assert!(!check(true, None, false), "Airborne needs Held");
    assert!(!check(false, land(400, None), true), "Land needs Airborne");
    assert!(check(true, land(250, None), true));
    assert!(!check(true, land(249, None), true));
    assert!(!check(true, land(249, Some(100)), true));
    assert!(check(true, land(80, Some(0)), true));
    assert!(!check(true, land(0, Some(0)), true));
}

/// The Workbench model: a scripted gesture, sampled at one frame period.
fn replay(physical: Physical, period: u64) -> Vec<(u64, Pose, [i32; 2])> {
    let mut replay = crate::held::Replay::new(
        caps(physical),
        direct::Selection::default(),
        160,
        [0, 0, 1600, 900],
        [300, 500],
        true,
    )
    .unwrap();
    replay.set_period(ms(period));
    let mut frames = Vec::new();
    let mut input = vec![(100, "press", [350, 550]), (110, "grab", [360, 550])];
    for i in 0..=40 {
        let t = 400 + 4 * i;
        let i = i as i32;
        input.push((t, "move", [360 + 6 * i, 550 - 8 * i]));
    }
    input.push((562, "release", [600, 230]));
    let mut input = input.into_iter().peekable();
    for time in (period..=3000).step_by(period as usize) {
        while let Some((at, kind, p)) = input.next_if(|(at, ..)| *at <= time) {
            replay.input(ms(at), kind, p).unwrap();
        }
        let (selection, origin) = replay.frame(ms(time)).unwrap();
        frames.push((time, selection.pose, origin));
    }
    frames
}

#[test]
fn replay_flies_and_lands_with_the_production_trajectory_at_any_rate() {
    let floor = checked_probe_bounds(geometry::Rect::new(0, 0, 1600, 900), Size::new(160, 160))
        .unwrap()
        .max_y;
    let mut landing = None;
    for period in [4, 16, 60, 250] {
        let frames = replay(FLYING, period);
        assert!(frames.iter().any(|(_, pose, _)| *pose == Pose::Airborne));
        let land = frames
            .iter()
            .find(|(_, pose, _)| *pose == Pose::Land)
            .unwrap();
        assert_eq!(land.2[1], floor);
        assert_eq!(*landing.get_or_insert(land.2), land.2);
        let last = frames.last().unwrap();
        assert_eq!((last.1, last.2), (Pose::Idle, land.2));
    }
    // Without the role the same gesture is today's placement.
    let frames = replay(Physical::NONE, 16);
    let after: Vec<_> = frames.iter().filter(|(t, ..)| *t > 562).collect();
    assert!(after
        .iter()
        .all(|(_, pose, p)| *pose == Pose::Idle && *p == after[0].2));
}

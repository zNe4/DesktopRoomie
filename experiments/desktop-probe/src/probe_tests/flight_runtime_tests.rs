//! Flight ownership through the production press, motion, release, step and
//! confirmation functions. Only the X server is absent.
use super::*;
use crate::direct::{
    Airborne, Capabilities, Facing, Landing, PerformanceTransitions, Physical, Pose, Throw,
};
use crate::geometry::ValidOriginBounds;
use crate::movement::{MovementMode, MovementSettings};
use x11rb::protocol::xproto::{ButtonPressEvent, KeyButMask, Motion};

impl std::ops::Add<(i32, i32)> for Point {
    type Output = Self;
    fn add(self, (x, y): (i32, i32)) -> Self {
        Self::new(self.x + x, self.y + y)
    }
}

#[path = "quiet_run_tests.rs"]
mod quiet_run_tests;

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
        held: crate::held::one([[PIN.x, PIN.y], [99, 50]]),
        walk_edges_per_second: Some(0.5),
        posture: None,
        pet: None,
        reactions: true,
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
        pose_transitions: direct::PoseTransitions::NONE,
        physical,
        attention: None,
        regions: 0,
        poke_regions: false,
        pet_regions: false,
    }
}

/// Never the configured gravity, which stays 1200 in every rig.
const VANILLA: Throw = Throw {
    gravity: 3600,
    launch_strength: 3000,
};

const fn airborne(entry_ms: Option<u16>, throw: Throw) -> Option<Airborne> {
    Some(Airborne {
        transitions: PerformanceTransitions {
            entry_ms,
            exit_ms: None,
        },
        throw,
    })
}

/// One monitor that fills the desktop.
fn whole() -> Option<ThrowLayout> {
    ThrowLayout::new(
        ROOT,
        vec![geometry::Rect::new(0, 0, ROOT.width, ROOT.height)],
    )
}

const FLYING: Physical = Physical {
    airborne: airborne(None, VANILLA),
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
    /// What the server answers.
    layout: Option<ThrowLayout>,
}

impl Rig {
    fn new(ground: bool, physical: Physical) -> Self {
        Self::with(ground, caps(physical))
    }

    fn with(ground: bool, caps: Capabilities) -> Self {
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
            intentional::Intentional::new(Some(1.0), ms(8), caps, 0).with_transitions(ms(250)),
        );
        r.brain.seed_held(0);
        let mut routine = autonomy::QuietRoutine::new(1);
        routine.settled(0, START);
        r.brain.routine = Some(routine);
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
            layout: whole(),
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

    /// The reaction and the Held state.
    fn seeds(&self) -> [u64; 2] {
        [self.intent().reaction_state(), self.r.brain.held_state()]
    }

    fn home(&self) -> Option<Point> {
        self.r.brain.routine.as_ref().unwrap().anchor()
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
        self.r.offer_event(&Event::ButtonPress(event), 1);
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
                None,
            )
            .unwrap();
        if self.r.wants_throw() {
            self.r
                .begin_throw(event.time, self.pointer, self.now_layout());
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
        self.r.offer_event(&Event::MotionNotify(event), 1);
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
        self.r.offer_event(&Event::ButtonRelease(event), 1);
        let throw = self.r.finish_throw(&event);
        let HostAction::ReleaseGrabAndMoveWindow { target, .. } = self
            .r
            .interaction
            .handle_left_release_on_body(self.pointer, false, event.time, &BOUNDS)
        else {
            panic!("missing drag release")
        };
        let measured = throw.map_or(Err(Refusal::Gentle), |throw| {
            throw.measure(&event, || Ok(self.now_layout())).unwrap()
        });
        let target = self
            .r
            .release_or_launch(self.pointer, target, measured)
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

    fn now_layout(&self) -> Option<ThrowLayout> {
        self.layout.clone()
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
            match self.intent().facing() {
                Facing::Left => PIN,
                Facing::Right => Point::new(99, 50),
            }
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
                        held: Vec::new(),
                        ..caps(Physical::NONE)
                    };
                    rig.r.intent = Some(intentional::Intentional::new(Some(1.0), ms(8), caps, 0));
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
                    rig.r.offer_event(&event, 1);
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
    assert_eq!(first.pin_weight(), None);
    rig.land(rig.time, &|_| 0, 1);
    assert_eq!(rig.r.drag_save, Some(rig.w.confirmed_origin()));
}

#[test]
fn airborne_gets_the_fixed_release_and_land_plays_once_before_idle() {
    let mut rig = Rig::new(false, FLYING);
    // To the side she already faces.
    rig.throw(FROM, (-3, -3), true);
    let clock = rig.time;
    let first = rig.frame();
    assert_eq!(first.pose, Pose::Airborne);
    assert_eq!(first.pin_weight(), Some(1_000_000));
    let mut release = 0;
    while rig.frame().transition.is_some() {
        release += 1;
        assert_eq!(rig.intent().planned_pose(), Pose::Airborne);
    }
    // 250 ms of 8 ms frames, although no step was confirmed meanwhile.
    assert_eq!(release, 31);
    let looping = rig.frame();
    assert_eq!((looping.pose, looping.pin_weight()), (Pose::Airborne, None));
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
                assert!(rig.r.finish_throw(&event).is_some() && rig.r.throw.is_none());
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
    let (pointer, up) = (rig.pointer, Ok(([200, -200], whole().unwrap())));
    let why = |rig: &Rig, measured: &Measured| rig.r.decide_flight(pointer, measured).err();
    assert_eq!(why(&rig, &up), None);
    rig.r.paused = true;
    for first in [Refusal::Layout, Refusal::Gentle] {
        assert_eq!(why(&rig, &Err(first)), Some(first));
    }
    assert_eq!(why(&rig, &up), Some(Refusal::Paused));
    rig.r.reset_intent_standing("layer changed").unwrap();
    assert_eq!(why(&rig, &up), Some(Refusal::NotHeld));

    let mut rig = Rig::new(false, FLYING);
    rig.carry(Point::new(400, BOUNDS.max_y), true);
    let level = Ok(([200, 0], whole().unwrap()));
    let floor = rig.r.decide_flight(rig.pointer, &level);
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
    let offer = find("runtime.offer_event(&event, root);");
    assert!(owner[dequeue..offer].lines().count() <= 2);
    // Motion is accepted only after admission, and before the drag handler.
    let motion = &owner[find("Event::MotionNotify(ev) if ev.event == window.window")..];
    let admitted = motion.find("if !runtime.accepts_input()").unwrap();
    let accepted = motion.find("runtime.accept_motion(&ev);").unwrap();
    assert!(admitted < accepted && accepted < motion.find("grip_motion").unwrap());
    // Every release ends its gesture. Only a drag then reads the layout, and
    // only then asks the estimator.
    assert!(
        find("let throw = runtime.finish_throw(&ev);") < find("|throw| throw.measure(&ev, query)")
    );
    // The press reads the layout itself. A refresh and a redraw compare it.
    let press = find("let layout = x11::monitors::query_throw_layout(conn, root)?;");
    let begin = find("runtime.begin_throw(");
    assert!(press < begin && owner[press..begin].lines().count() <= 2);
    let refresh = include_str!("../runtime_movement.rs");
    assert!(refresh.contains(
        "| self.flight_layout_changed(&layout.monitors, || query_root_size(conn, root))?;"
    ));
    let redraw = include_str!("../runtime_presentation.rs");
    assert!(redraw.contains(".is_some_and(|f| f.monitors_changed(&layout.monitors))"));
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
                airborne: airborne(entry_ms, VANILLA),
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
                let mut intent = intentional::Intentional::new(Some(1.0), ms(8), caps, 0)
                    .with_transitions(ms(global));
                let mut frames = Vec::new();
                for time in (8..=600).step_by(8) {
                    match time {
                        104 => {
                            assert_eq!(intent.acquire(crate::held::ONE).unwrap(), [PIN.x, PIN.y])
                        }
                        208 if thrown => {
                            assert!(intent.throwable());
                            assert_eq!(intent.launch(-1).unwrap(), Facing::Left);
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
                    frames.push((selection.pin_weight(), stage));
                }
                frames
            };
            assert_eq!(run(true), run(false), "{entry_ms:?} {global}");
        }
    }
}

#[test]
fn physical_capabilities_are_validated() {
    let flying = airborne(None, VANILLA).unwrap();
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
            airborne: airborne.then_some(flying),
            land,
        });
        if !held {
            caps.held.clear();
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
    // The host's limits decide, whatever a presenter lets through.
    for (gravity, launch_strength, valid) in [
        (600, 500, true),
        (9600, 12_000, true),
        (599, 3000, false),
        (9601, 3000, false),
        (3600, 499, false),
        (3600, 12_001, false),
        (0, 0, false),
        (u32::MAX, u32::MAX, false),
    ] {
        let throw = Throw {
            gravity,
            launch_strength,
        };
        let physical = Physical {
            airborne: airborne(None, throw),
            land: None,
        };
        assert_eq!(caps(physical).validate().is_ok(), valid, "{throw:?}");
    }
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
    // 2,500 px/s, 560 px above the floor: plain ballistics with her own numbers.
    for (gravity, launch_strength) in [(3600, 3000), (1200, 3000), (9600, 500)] {
        let throw = Throw {
            gravity,
            launch_strength,
        };
        let physical = Physical {
            airborne: airborne(None, throw),
            ..FLYING
        };
        let frames = replay(physical, 4);
        let airborne = frames.iter().filter(|(_, pose, _)| *pose == Pose::Airborne);
        let (g, c) = (f64::from(gravity), f64::from(launch_strength));
        let up = 2000.0 * c / (2500.0 + c);
        let (above, below) = (180.0, 560.0);
        let fall = if up * up > 2.0 * g * above {
            // The ceiling stops the rise.
            (up - (up * up - 2.0 * g * above).sqrt()) / g + (2.0 * (above + below) / g).sqrt()
        } else {
            (up + (up * up + 2.0 * g * below).sqrt()) / g
        };
        let shown = airborne.count() as f64 * 0.004;
        assert!((shown - fall).abs() < 0.013, "{throw:?} {shown} {fall}");
    }
    // Without the role the same gesture is today's placement.
    let frames = replay(Physical::NONE, 16);
    let after: Vec<_> = frames.iter().filter(|(t, ..)| *t > 562).collect();
    assert!(after
        .iter()
        .all(|(_, pose, p)| *pose == Pose::Idle && *p == after[0].2));
}

/// Ends the gesture of an uninterrupted fast drag, facing Left all the while.
fn caught(rig: &mut Rig) -> direct::Selection {
    rig.pointer = rig.w.requested_origin() + (80, 80);
    rig.press(1);
    rig.motion(rig.pointer + (12, 0));
    rig.frame()
}

#[test]
fn each_pickup_draws_once_and_a_press_or_a_click_never() {
    use crate::held::{HeldHandle, HeldPerformance};
    let mut caps = caps(FLYING);
    caps.held.push(HeldPerformance {
        handle: HeldHandle(10),
        pins: [[40, 70], [119, 70]],
        ..caps.held[0]
    });
    let both = [caps.held[0], caps.held[1]];
    for ground in [false, true] {
        let mut rig = Rig::with(ground, caps.clone());
        rig.frame();
        let [reactions, mut state] = rig.seeds();
        let mut seen = std::collections::BTreeSet::new();
        // A click, held still and let go.
        rig.pointer = rig.w.confirmed_origin() + (80, 80);
        rig.press(1);
        rig.time += 30;
        let action = (rig.r.interaction).handle_left_release_on_body(
            rig.pointer,
            true,
            rig.time as u32,
            &BOUNDS,
        );
        assert!(matches!(
            action,
            HostAction::ReleaseGrabAndToggleColor { .. }
        ));
        rig.r.pointer.release_with(|| Ok(())).unwrap();
        rig.r.safety.clear();
        rig.r.left_click = None;
        assert_eq!(rig.seeds(), [reactions, state]);
        for pickup in 0..24 {
            // Regrabbed at once, during the release, after it, or in flight.
            for _ in 0..[0, 5, 60][pickup % 3] {
                rig.frame();
            }
            rig.time += 100;
            rig.pointer = rig.w.requested_origin() + (80, 80);
            rig.press(1);
            assert_eq!(rig.seeds(), [reactions, state], "pressed");
            let shown = rig.intent().sample(ms(rig.time), Duration::ZERO).unwrap();
            rig.motion(rig.pointer + (12, 0));
            let expected = both[(crate::draw::next(&mut state) % 2) as usize];
            assert_eq!(rig.seeds(), [reactions, state], "picked up");
            // Nothing moves to the new pin before its first frame returns.
            assert_eq!(
                rig.intent().sample(ms(rig.time), Duration::ZERO).unwrap(),
                shown
            );
            let offset = rig.r.carry.release_origin(rig.pointer, false).unwrap().0;
            assert_eq!(rig.w.requested_origin(), offset);
            let frame = rig.frame();
            crate::conformance_tests::check_held(&caps, &frame);
            assert_eq!(frame.pose, Pose::Held(expected.handle));
            let [x, y] = expected.pins[usize::from(frame.facing == Facing::Right)];
            for i in 0..40 {
                rig.motion(Point::new(400 + i % 2, 400));
            }
            assert_eq!(rig.w.confirmed_origin() + (x, y), rig.pointer);
            if pickup % 4 == 3 {
                for _ in 0..40 {
                    rig.motion(rig.pointer + (3, -3));
                }
                rig.release();
                assert!(rig.r.flight.is_some());
            } else {
                rig.time += 400;
                rig.release();
                assert!(rig.r.flight.is_none());
            }
            assert_eq!(rig.seeds(), [reactions, state], "released");
            seen.insert(expected.handle.0);
        }
        assert_eq!(seen.len(), 2);
    }
}

#[test]
fn a_throw_faces_its_measured_side_and_only_a_turn_cuts() {
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, (-3, -3), true);
    let same = rig.frame();
    assert_eq!((same.pose, same.facing), (Pose::Airborne, Facing::Left));
    assert!(same.transition.is_some() && same.pin_weight().is_some());

    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    let turned = rig.frame();
    assert_eq!(
        (turned.pose, turned.facing),
        (Pose::Airborne, Facing::Right)
    );
    assert_eq!((turned.transition, turned.pin_weight()), (None, None));
    rig.land(rig.time, &|_| 0, 1);
    let mut frame = rig.frame();
    assert_eq!((frame.pose, frame.facing), (Pose::Land, Facing::Right));
    while frame.pose == Pose::Land {
        frame = rig.frame();
    }
    assert_eq!((frame.pose, frame.facing), (Pose::Idle, Facing::Right));

    // Straight up keeps her facing, and with it the blend.
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, (0, -3), true);
    let up = rig.frame();
    assert_eq!((up.pose, up.facing), (Pose::Airborne, Facing::Left));
    assert!(up.transition.is_some());

    // A refused throw never turns her.
    let mut rig = Rig::new(false, FLYING);
    rig.r.paused = true;
    rig.throw(FROM, THROW, true);
    assert!(rig.r.flight.is_none());
    assert_eq!(rig.frame().facing, Facing::Left);
}

#[test]
fn a_launch_no_frame_has_shown_still_decides_her_facing() {
    // Landing, and standing up after an interruption.
    for interrupted in [false, true] {
        let mut rig = Rig::new(false, FLYING);
        rig.throw(FROM, THROW, true);
        let pose = if interrupted {
            rig.cancel();
            Pose::Idle
        } else {
            rig.land(rig.time, &|_| 0, 1);
            Pose::Land
        };
        let first = rig.frame();
        assert_eq!((first.pose, first.facing), (pose, Facing::Right));
    }
    // The hand catches her by the matching pin.
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    let held = caught(&mut rig);
    assert_eq!(
        (held.pose, held.facing),
        (Pose::Held(crate::held::ONE), Facing::Right)
    );
    for _ in 0..40 {
        rig.frame();
    }
    let at = rig.r.carry.release_origin(rig.pointer, true).unwrap().0;
    assert_eq!(at + (99, 50), rig.pointer);

    // Caught and let go at once: a gentle release, straight up, or back.
    for (step, pose, facing) in [
        ((0, 0), Pose::Idle, Facing::Right),
        ((0, -3), Pose::Airborne, Facing::Right),
        ((-3, -3), Pose::Airborne, Facing::Left),
    ] {
        let mut rig = Rig::new(false, FLYING);
        rig.throw(FROM, THROW, true);
        rig.pointer = rig.w.requested_origin() + (80, 80);
        rig.throw(Point::new(300, 300), step, false);
        let first = rig.frame();
        assert_eq!((first.pose, first.facing), (pose, facing), "{step:?}");
        assert_eq!(first.transition, None);
    }
}

#[test]
fn a_late_frame_from_before_the_launch_does_not_answer_for_it() {
    let mut rig = Rig::new(false, FLYING);
    rig.carry(FROM, true);
    rig.time += 8;
    let old = rig.intent().sample(ms(rig.time), ms(8)).unwrap();
    for _ in 0..40 {
        rig.motion(rig.pointer + THROW);
    }
    rig.release();
    assert!(rig.r.flight.is_some());
    let (time, now) = (ms(rig.time), rig.now());
    let intent = rig.r.intent.as_mut().unwrap();
    intent.returned(old, time, now).unwrap();
    assert_eq!((old.facing, intent.facing()), (Facing::Left, Facing::Right));
    rig.land(rig.time, &|_| 0, 1);
    assert_eq!(rig.frame().facing, Facing::Right);
}

#[test]
fn flight_uses_her_own_numbers_and_the_ground_keeps_the_configured_gravity() {
    let mut falls = Vec::new();
    for (gravity, launch_strength) in [(600, 500), (3600, 3000), (9600, 12_000)] {
        let throw = Throw {
            gravity,
            launch_strength,
        };
        let mut rig = Rig::new(
            true,
            Physical {
                airborne: airborne(None, throw),
                ..FLYING
            },
        );
        // No contact while the first steps are compared.
        rig.throw(Point::new(300, 400), THROW, true);
        let flight = &rig.r.flight.as_ref().unwrap().flight;
        let [dx, dy] = flight.displacement.map(|d| f64::from(d) / 0.08);
        let factor = f64::from(launch_strength) / (dx.hypot(dy) + f64::from(launch_strength));
        let clock = rig.time;
        for (t, at) in rig.land(clock, &|_| 0, 1).into_iter().take(8) {
            let t = t as f64 / 1000.0;
            let x = 300.0 + dx * factor * t;
            let y = 400.0 + dy * factor * t + 0.5 * f64::from(gravity) * t * t;
            assert!((f64::from(at.x) - x).abs() <= 1.0, "{gravity} {at} {x}");
            assert!((f64::from(at.y) - y).abs() <= 1.0, "{gravity} {at} {y}");
        }
        // Afterwards she falls exactly as every other character does.
        let mut ground = MovementSettings::new(MovementMode::Ground, None, Some(60))
            .unwrap()
            .ground()
            .unwrap();
        ground.request_evaluation();
        let start = Point::new(100, 100);
        ground.evaluate(start, BOUNDS, rig.base);
        rig.r.ground_evaluation_needed();
        let own = rig.r.ground.as_mut().unwrap();
        own.evaluate(start, BOUNDS, rig.base);
        let at = rig.base + ms(80);
        assert_eq!(own.step(start, at), ground.step(start, at));
        falls.push(own.step(start, at));
    }
    assert!(falls.iter().all(|fall| *fall == falls[0]));
}

fn rects<const N: usize>(rects: [[i32; 4]; N]) -> Vec<geometry::Rect> {
    rects
        .map(|[x, y, w, h]| geometry::Rect::new(x, y, w as u32, h as u32))
        .to_vec()
}

#[test]
fn only_monitors_that_exactly_fill_the_desktop_support_throwing() {
    let ok = |root: [u32; 2], monitors: Vec<geometry::Rect>| {
        ThrowLayout::new(Size::new(root[0], root[1]), monitors).is_some()
    };
    let (a, b) = ([0, 0, 1920, 1080], [1920, 0, 1920, 1080]);
    assert!(ok([1920, 1080], rects([a])));
    assert!(ok([3840, 1080], rects([a, b])) && ok([3840, 1080], rects([b, a])));
    assert!(ok([1920, 2160], rects([a, [0, 1080, 1920, 1080]])));
    assert!(ok(
        [300, 200],
        rects([[0, 0, 100, 200], [100, 0, 200, 50], [100, 50, 200, 150]])
    ));
    let refused = [
        ("none", [1920, 1080], rects([])),
        ("gap", [3841, 1080], rects([a, [1921, 0, 1920, 1080]])),
        (
            "different heights",
            [3840, 1200],
            rects([a, [1920, 0, 1920, 1200]]),
        ),
        ("mirrored", [1920, 1080], rects([a, a])),
        // The areas add up, but one part is covered twice and one never.
        (
            "overlap",
            [300, 100],
            rects([[0, 0, 200, 100], [100, 0, 100, 100]]),
        ),
        ("past the root", [1920, 1080], rects([[1, 0, 1920, 1080]])),
        ("negative", [1920, 1080], rects([[-1, 0, 1920, 1080]])),
        ("empty monitor", [1920, 1080], rects([a, [0, 0, 0, 1080]])),
        ("empty root", [0, 0], rects([[0, 0, 0, 0]])),
        ("overflow", [1920, 1080], rects([[i32::MAX, 0, 1920, 1080]])),
        ("huge root", [u32::MAX, u32::MAX], rects([a])),
    ];
    for (why, root, monitors) in refused {
        assert!(!ok(root, monitors), "{why}");
    }
}

/// Reports as the server sends them. The root is window 1 here.
fn reports() -> [(Event, bool); 6] {
    use x11rb::protocol::randr;
    let randr = |sub_code| {
        Event::RandrNotify(randr::NotifyEvent {
            response_type: 90,
            sub_code,
            sequence: 1,
            u: randr::ResourceChange::default().into(),
        })
    };
    let configured = |window| {
        Event::ConfigureNotify(x11rb::protocol::xproto::ConfigureNotifyEvent {
            window,
            ..Default::default()
        })
    };
    [
        (randr(Notify::CRTC_CHANGE), true),
        (randr(Notify::OUTPUT_CHANGE), true),
        (randr(Notify::RESOURCE_CHANGE), true),
        (configured(1), true),
        // Brightness, and another window.
        (randr(Notify::OUTPUT_PROPERTY), false),
        (configured(77), false),
    ]
}

#[test]
fn any_layout_report_during_a_drag_makes_its_release_a_placement() {
    for (report, marks) in reports() {
        for early in [false, true] {
            let mut rig = Rig::new(false, FLYING);
            rig.carry(FROM + (-120, 120), true);
            for i in 0..40 {
                // The layout reads the same at the release: it was undone.
                if i == if early { 0 } else { 39 } {
                    rig.r.offer_event(&report, 1);
                }
                rig.motion(rig.pointer + THROW);
            }
            let event = rig.event(1);
            if marks {
                let throw = rig.r.throw.as_ref().unwrap();
                assert!(throw.estimate.is_none());
            }
            assert!(rig.r.throw.is_some() && event.same_screen);
            let place = rig.release();
            assert_eq!(rig.r.flight.is_none(), marks, "{report:?}");
            if marks {
                // Today's placement, and the next gesture is clean.
                if rig.w.requested_origin() != rig.w.confirmed_origin() {
                    rig.confirm(rig.time);
                }
                assert_eq!(
                    (rig.r.drag_save.take(), rig.home()),
                    (Some(place), Some(place))
                );
                rig.frame();
                rig.pointer = place + (80, 80);
                rig.throw(FROM, THROW, true);
                assert!(rig.r.flight.is_some());
            }
        }
    }
}

#[test]
fn the_release_reads_the_layout_again_and_only_for_an_unmarked_drag() {
    let two = |w| {
        ThrowLayout::new(
            ROOT,
            rects([[0, 0, w, 2000], [w, 0, ROOT.width as i32 - w, 2000]]),
        )
    };
    // Unreadable, or eligible but different.
    for changed in [None, two(1000)] {
        let mut rig = Rig::new(false, FLYING);
        rig.carry(FROM + (-120, 120), true);
        for _ in 0..40 {
            rig.motion(rig.pointer + THROW);
        }
        rig.layout = changed;
        let event = rig.event(1);
        let place = rig.release();
        assert!(rig.r.flight.is_none() && event.same_screen);
        assert_eq!(rig.home(), Some(place));
    }
    // Ineligible at the press: never measured, whatever the release would say.
    let mut rig = Rig::new(false, FLYING);
    rig.layout = None;
    rig.press(1);
    rig.layout = whole();
    let event = rig.event(1);
    let throw = rig.r.finish_throw(&event).unwrap();
    let measured = throw.measure(&event, || panic!("a marked drag asks nothing"));
    assert_eq!(measured.unwrap(), Err(Refusal::Layout));

    // Before the estimator: a gentle drag on a changed layout names the layout.
    let mut rig = Rig::new(false, FLYING);
    for (answer, why) in [(two(1000), Refusal::Layout), (whole(), Refusal::Gentle)] {
        let event = rig.event(1);
        rig.r.begin_throw(event.time, rig.pointer, whole());
        let throw = rig.r.finish_throw(&event).unwrap();
        assert_eq!(throw.measure(&event, || Ok(answer)).unwrap(), Err(why));
    }
    // A lost connection stays fatal.
    let event = rig.event(1);
    rig.r.begin_throw(event.time, rig.pointer, whole());
    let throw = rig.r.finish_throw(&event).unwrap();
    assert!(throw
        .measure(&event, || Err("connection lost".into()))
        .is_err());
}

#[test]
fn a_flight_ends_when_its_monitors_or_root_change_but_not_on_a_repeated_report() {
    let mut rig = Rig::new(false, FLYING);
    let same = rects([[0, 0, 3000, 2000]]);
    let other = rects([[0, 0, 1000, 2000], [1000, 0, 2000, 2000]]);
    // Without a flight nothing is asked and nothing changes.
    assert!(!rig
        .r
        .flight_layout_changed(&other, || panic!("no flight"))
        .unwrap());
    rig.throw(FROM, THROW, true);
    let changed = |monitors: &[geometry::Rect], root| {
        rig.r.flight_layout_changed(monitors, || Ok(root)).unwrap()
    };
    assert!(!changed(&same, Some(ROOT)));
    assert!(changed(&other, Some(ROOT)));
    assert!(changed(&same, Some(Size::new(3001, 2000))));
    assert!(changed(&same, None), "an error reply");
    assert!(rig
        .r
        .flight_layout_changed(&same, || Err("connection lost".into()))
        .is_err());
    let flight = rig.r.flight.as_ref().unwrap();
    assert!(!flight.monitors_changed(&same) && flight.monitors_changed(&other));
}

/// The window is seen elsewhere during a flight, by a live query. The flight
/// keeps its own way, and its next step is measured from where she is: if she
/// is there already, nothing is sent.
#[test]
fn a_flight_step_starts_where_she_was_last_seen() {
    for there in [false, true] {
        let mut rig = Rig::new(false, FLYING);
        rig.throw(FROM, THROW, true);
        let clock = rig.time;
        if rig.r.flight_due().is_none() {
            rig.confirm(clock);
        }
        rig.step(clock + 20);
        assert_eq!(rig.confirm(clock + 21), None);
        // The same step in a second rig tells where the next one goes.
        let next = {
            let mut twin = Rig::new(false, FLYING);
            twin.throw(FROM, THROW, true);
            if twin.r.flight_due().is_none() {
                twin.confirm(clock);
            }
            twin.step(clock + 20);
            assert_eq!(twin.confirm(clock + 21), None);
            assert!(twin.step(clock + 40));
            twin.w.requested_origin()
        };
        let place = if there { next } else { next + (-7, 5) };
        rig.w.confirmed_origin = place;
        rig.r.observed(&rig.w);
        assert_eq!(rig.step(clock + 40), !there);
        if there {
            assert!(rig.w.in_flight_moves.is_empty());
        } else {
            assert_eq!(rig.w.in_flight_moves, [next]);
        }
        // Either way it goes on to land and is saved there.
        if !there {
            assert_eq!(rig.confirm(clock + 41), None);
        }
        rig.land(clock + 41, &|_| 0, 1);
        assert_eq!(rig.w.confirmed_origin().y, BOUNDS.max_y);
        assert_eq!(rig.r.drag_save, Some(rig.w.confirmed_origin()));
    }
}

/// A flight step or a step back after a carry that could not be sent.
#[test]
fn a_flight_or_a_return_that_could_not_be_sent_moves_nothing() {
    let mut rig = Rig::new(false, FLYING);
    rig.throw(FROM, THROW, true);
    if rig.r.flight_due().is_none() {
        rig.confirm(rig.time);
    }
    let here = rig.w.confirmed_origin();
    let now = rig.at(rig.time + 20);
    let failed = rig
        .r
        .flight_step(&mut rig.w, now, |_, _| Err("not sent".into()));
    assert!(failed.is_err() && rig.w.in_flight_moves.is_empty());
    let origin = |rig: &Rig| rig.r.semantic_admission(&rig.w, BOUNDS, false).origin;
    assert_eq!(origin(&rig), here);

    let mut rig = Rig::new(false, Physical::NONE);
    let from = Point::new(-60, 40);
    rig.r
        .carry
        .release_past_the_edge(from, Point::new(0, from.y));
    rig.w.requested_origin = from;
    rig.w.confirmed_origin = from;
    rig.r.observed(&rig.w);
    let now = rig.now();
    rig.r.finish_drag_placement(&rig.w, from, now);
    let due = rig.r.return_due().unwrap() + ms(100);
    let failed = rig
        .r
        .return_step(&mut rig.w, due, |_, _| Err("not sent".into()));
    assert!(failed.is_err() && rig.w.in_flight_moves.is_empty());
    assert_eq!(origin(&rig), from);
}

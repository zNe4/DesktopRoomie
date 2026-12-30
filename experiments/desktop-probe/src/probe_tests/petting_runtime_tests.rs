//! A hand on her, through the runtime's own event handlers. Synthetic input only.
use super::*;
use crate::contact::tests::{table, touch_tests::RESPONSE, CROWN};
use crate::direct::{Capture, ReactionTable, Sustain};
use crate::intentional::Hold;

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

#[path = "region_pet_tests.rs"]
mod region_pet_tests;

struct Petted {
    table: ReactionTable,
    slow: RefCell<Vec<bool>>,
    /// The regions, from left to right: where each one ends.
    ends: Vec<i32>,
    asked: RefCell<Vec<[i32; 2]>>,
}
impl direct::Presenter for Petted {
    fn prepare(&mut self, _: direct::NativeTarget<'_>, _: Capture) -> Result<(), HostError> {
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
        seed: u64,
        active: &dyn Fn(direct::ReactionRuleId) -> bool,
    ) -> Result<direct::ReactionResolution, HostError> {
        self.slow.borrow_mut().push(ctx.slow_stroke);
        Ok(self.table.resolve(trigger, ctx, seed, active))
    }
    fn region_at(&self, at: [i32; 2]) -> direct::TouchRegion {
        self.asked.borrow_mut().push(at);
        let index = self.ends.iter().position(|&end| at[0] < end);
        index.map_or(direct::TouchRegion::Elsewhere, |index| {
            direct::TouchRegion::Region(direct::RegionHandle(index as u8))
        })
    }
}

struct Scene {
    r: ProbeRuntime,
    w: ManagedProbeWindow,
    p: Petted,
    epoch: Instant,
    t: u64,
    /// Milliseconds from one picture to the next.
    frame: u64,
    shown: direct::Selection,
}
impl Scene {
    fn new(sustain: Option<Sustain>) -> Self {
        Self::with(table(sustain), Vec::new())
    }
    fn with(table: ReactionTable, ends: Vec<i32>) -> Self {
        let epoch = Instant::now();
        let (mut r, w) = semantic(epoch);
        let mut caps = direct::Capabilities {
            walk_edges_per_second: Some(0.5),
            transitions: true,
            held: crate::held::one([[60, 50], [99, 50]]),
            posture: Some(direct::PostureDurations {
                sit_down: None,
                stand_up: None,
            }),
            ..direct::Capabilities::IDLE
        };
        table.declare(&mut caps);
        caps.validate().unwrap();
        r.intent = Some(
            intentional::Intentional::new(Some(100.0), PERIOD, caps, 0).with_transitions(ms(250)),
        );
        Self {
            r,
            w,
            p: Petted {
                table,
                slow: RefCell::default(),
                ends,
                asked: RefCell::default(),
            },
            epoch,
            t: 0,
            frame: 16,
            shown: Default::default(),
        }
    }
    fn now(&self) -> Instant {
        self.epoch + ms(self.t)
    }
    /// One turn of the owner loop: one picture, after all events.
    fn turn(&mut self) {
        self.t += self.frame;
        let now = self.now();
        self.r.service_contact(now).unwrap();
        let (time, delta) = (ms(self.t), ms(self.frame));
        let step = self
            .r
            .direct
            .as_mut()
            .unwrap()
            .step(time, delta, delta)
            .unwrap();
        let Some(mut step) = step else { return };
        let intent = self.r.intent.as_mut().unwrap();
        let s = intent.sample(time, delta).unwrap();
        // As the owner loop does for every frame.
        let canvas = crate::geometry::Canvas {
            origin: self.w.confirmed_origin(),
            size: self.r.committed_size().unwrap(),
        };
        let intent = self.r.intent.as_mut().unwrap();
        let hand = crate::contact::hand(&self.r.contact);
        let s = intent.touched(s, time, delta, hand, canvas).unwrap();
        step.pose = step.pose.with_selection(s);
        let scheduled = Some((step, time));
        let direct = self.r.direct.as_mut().unwrap();
        direct.tell(self.r.intent.as_ref().unwrap().telling(&s));
        direct
            .finish_present(
                direct::Present::Returned(Some(direct::Submission {
                    pose: step.pose,
                    alpha_submitted_at: step.sample.then_some(now),
                })),
                scheduled,
                now,
                now,
            )
            .unwrap();
        self.r
            .intent
            .as_mut()
            .unwrap()
            .returned(s, time, now)
            .unwrap();
        if step.sample {
            let size = self.r.committed_size().unwrap();
            let [w, h] = [size.width / 2, size.height / 2];
            let full = direct::AlphaSample {
                capture: step.pose,
                extent: [w, h],
                stride: w as usize,
                bytes: vec![255; (w * h) as usize],
            };
            let direct = self.r.direct.as_mut().unwrap();
            direct.note_poll(Some(full), now).unwrap();
            direct.apply_sample(|| now, |_| Ok(())).unwrap();
        }
        self.shown = s;
    }
    fn wait(&mut self, time: u64) {
        let end = self.t + time;
        while self.t < end {
            self.turn();
        }
    }
    fn motion(&mut self, x: i32, buttons: u16) {
        let origin = self.w.confirmed_origin();
        let event = MotionNotifyEvent {
            response_type: 6,
            event: self.w.window,
            root: 1,
            same_screen: true,
            time: 1000 + self.t as u32,
            event_x: x as i16,
            event_y: 60,
            root_x: (origin.x + x) as i16,
            root_y: (origin.y + 60) as i16,
            state: buttons.into(),
            ..Default::default()
        };
        let now = self.now();
        self.r
            .stroke_motion(&self.w, BOUNDS, false, &event, 1, now, Some(&self.p))
            .unwrap();
    }
    fn cross(&mut self, entered: bool) {
        self.cross_as(entered, NotifyMode::NORMAL);
    }
    fn cross_as(&mut self, entered: bool, mode: NotifyMode) {
        let event = EnterNotifyEvent {
            mode,
            root: 1,
            event: self.w.window,
            time: 1000 + self.t as u32,
            same_screen_focus: 2,
            event_x: 60,
            event_y: 60,
            root_x: 160,
            root_y: 160,
            ..Default::default()
        };
        let now = self.now();
        self.r.stroke_crossing(&event, 1, entered, now);
    }
    /// The hand goes back and forth from x 35 to 78.
    fn rub(&mut self, period: f64, time: u64) {
        self.rub_at(56.5, 21.5, period, time);
    }
    fn rub_at(&mut self, middle: f64, reach: f64, period: f64, time: u64) {
        let (end, start) = (self.t + time, self.t);
        while self.t < end {
            // The hand moves on between two pictures.
            let shown = self.t;
            for between in (0..self.frame).step_by(16) {
                self.t = shown + between;
                let phase = (self.t - start) as f64 / 1000.0 / period * std::f64::consts::TAU;
                self.motion((middle - reach * phase.cos()).round() as i32, 0);
            }
            self.t = shown;
            self.turn();
        }
    }
    fn hold(&self) -> Option<Hold> {
        self.r.intent.as_ref().unwrap().sustained().map(|s| s.1)
    }
    fn petted() -> Self {
        Self::petted_as(CROWN)
    }
    /// Petted by a hand that she answers fully.
    fn answering() -> Self {
        let mut s = Self::petted_as(Sustain {
            response: Some(RESPONSE),
            ..CROWN
        });
        s.rub(1.0, 1000);
        assert_eq!(s.shown.touch.unwrap().strength, direct::TOUCH_UNIT);
        assert_eq!(s.answer(), [true; 2]);
        s
    }
    /// Whether anything of her answer is left, and of the hand in it.
    fn answer(&self) -> [bool; 2] {
        self.r.intent.as_ref().unwrap().touch.remembers()
    }
    fn petted_as(sustain: Sustain) -> Self {
        let mut s = Self::new(Some(sustain));
        s.wait(100);
        s.rub(0.6, 1500);
        assert_eq!(s.hold(), Some(Hold::Looping));
        s
    }
    fn forgotten(&self) -> bool {
        self.r.contact.is_none() && !self.r.pet_stroke.as_ref().unwrap().remembers()
    }
}

#[test]
fn slow_and_fast_hands_keep_her_going_and_every_way_of_leaving_ends_it() {
    for period in [0.6, 1.7, 2.5, 4.0] {
        let mut s = Scene::new(Some(CROWN));
        s.wait(100);
        s.rub(period, 14_000);
        assert_eq!(s.hold(), Some(Hold::Looping), "{period}");
        assert_eq!(*s.p.slow.borrow(), [period > 1.0]);
        for _ in 0..60 {
            s.rub(period, 1000);
            assert_eq!(s.hold(), Some(Hold::Looping), "{period}");
        }
        // Rests on her for 1.5 s.
        let rested = s.t;
        while s.hold() == Some(Hold::Looping) {
            s.turn();
        }
        assert!(
            (1000..=1520).contains(&(s.t - rested)),
            "{period} {}",
            s.t - rested
        );
        assert!(s.forgotten());
        // One turn brings her back, slowly or fast, if it comes in time.
        let left = s.t;
        s.rub(period, 1900);
        let back = s.hold() == Some(Hold::Looping);
        println!("RESUME period {period}: {back}");
        assert_eq!(back, period < 2.0, "{period}");
        if !back {
            assert!(s.t - left < 2000);
            s.wait(2100);
            s.rub(period, 14_000);
            assert_eq!(s.hold(), Some(Hold::Looping));
        }
        assert_eq!(s.p.slow.borrow().len(), if back { 1 } else { 2 });
        s.cross(false);
        s.wait(600);
        assert_eq!(s.hold(), Some(Hold::Looping));
        s.wait(200);
        assert_eq!(s.hold(), Some(Hold::Leaving));
        s.wait(3000);
        assert_eq!((s.hold(), s.shown.pose), (None, direct::Pose::Idle));
        assert!(s.forgotten());
    }
}

#[test]
fn a_finite_pet_and_a_character_without_petting_never_see_a_slow_stroke() {
    for sustain in [
        None,
        Some(Sustain {
            slow_strokes: false,
            ..CROWN
        }),
    ] {
        let mut s = Scene::new(sustain);
        s.wait(100);
        s.rub(2.5, 20_000);
        assert!(s.p.slow.borrow().is_empty());
        assert_eq!(s.r.follows_hand(), sustain.is_some());
        s.wait(300);
        s.rub(0.6, 1500);
        assert_eq!(*s.p.slow.borrow(), [false]);
        assert_eq!(s.hold().is_some(), sustain.is_some());
    }
}

#[test]
fn a_slow_stroke_waits_for_a_routine_walk_and_stays_a_slow_one() {
    let mut s = Scene::new(Some(CROWN));
    s.wait(100);
    admit(
        &mut s.r,
        &s.w,
        Command::Walk(Point::new(160, 100)),
        ActionOrigin::Routine,
    );
    s.turn();
    let now = s.now();
    assert!(s
        .r
        .service_directed_step_with(&mut s.w, || now + PERIOD, record_request)
        .unwrap());
    // Without frames, which a waiting step holds back.
    for k in 0..700 {
        s.t += 8;
        s.motion(
            (56.5 - 21.5 * (f64::from(k) * 0.008 / 2.5 * std::f64::consts::TAU).cos()).round()
                as i32,
            0,
        );
        if s.r.pending_pet.is_some() {
            break;
        }
    }
    assert!(s.r.pending_pet.is_some() && s.p.slow.borrow().is_empty());
    let (requested, now) = (s.w.requested_origin(), s.now());
    assert_eq!(notify(&mut s.r, &mut s.w, requested, now), None);
    assert!(s
        .r
        .service_pending_pet(&s.w, BOUNDS, false, now, Some(&s.p))
        .unwrap());
    assert_eq!(
        (s.hold(), s.p.slow.borrow().clone()),
        (Some(Hold::Looping), vec![true])
    );
    assert!(s.r.contact.is_some());
}

#[test]
fn clicks_menus_drags_and_hiding() {
    for held in [200, 1500] {
        let mut s = Scene::petted();
        let (time, now) = (1000 + s.t as u32, s.now());
        left_press(&mut s.r, &mut s.w, time, now);
        assert_eq!(
            s.hold(),
            Some(Hold::Looping),
            "a press alone changes nothing"
        );
        // Frames go on during a press; the harness only keeps the clock.
        s.t += held;
        let now = s.now();
        s.r.service_contact(now).unwrap();
        assert_eq!(
            s.hold(),
            Some(if held < 700 {
                Hold::Looping
            } else {
                Hold::Leaving
            })
        );
        left_release(&mut s.r, time + 100);
        let poke =
            s.r.release_click(&s.w, BOUNDS, false, time + 100, Some(&s.p))
                .unwrap();
        assert_eq!(poke, Some(AdmitOutcome::Rejected(Rejection::Busy)));
    }
    for open in [300, 900] {
        let mut s = Scene::petted();
        let now = s.now();
        open_popup(&mut s.r, &mut s.w, now);
        s.t += open;
        let now = s.now();
        s.r.service_contact(now).unwrap();
        assert_eq!(
            s.hold(),
            Some(if open < 700 {
                Hold::Looping
            } else {
                Hold::Leaving
            })
        );
        select_open_popup(&mut s.r, &mut s.w, MenuItem::Dismiss);
        if open < 700 {
            s.rub(1.7, 3000);
            assert_eq!(s.hold(), Some(Hold::Looping));
        }
    }
    for how in ["hide", "display", "drag", "layer"] {
        let mut s = Scene::petted();
        let now = s.now();
        match how {
            "hide" => {
                s.r.fence_visibility_input_with(&mut s.w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                    .unwrap()
            }
            "display" => {
                s.r.leave_view();
                s.r.interrupt_intent("display unavailable").unwrap();
            }
            "layer" => s.r.interrupt_intent("layer changed").unwrap(),
            _ => {
                let time = 1000 + s.t as u32;
                left_press(&mut s.r, &mut s.w, time, now);
                s.r.interaction
                    .handle_motion(Point::new(400, 400), time + 20, &BOUNDS);
                assert!(s.r.grip_motion(Point::new(400, 400), BOUNDS, true).unwrap());
            }
        }
        assert!(s.forgotten(), "{how}");
        assert_eq!(s.hold(), None, "{how}");
    }
}

#[test]
fn crossing_her_while_she_leaves_never_brings_her_back() {
    let mut s = Scene::petted();
    s.cross(false);
    s.wait(800);
    assert_eq!(s.hold(), Some(Hold::Leaving));
    // In, along one way and out again.
    s.cross(true);
    s.turn();
    assert_eq!(s.hold(), Some(Hold::Leaving));
    for x in (35..80).step_by(3) {
        s.motion(x, 0);
        s.turn();
        assert_eq!(s.hold(), Some(Hold::Leaving));
    }
    s.cross(false);
    s.cross(true);
    s.wait(100);
    assert_eq!(s.hold(), Some(Hold::Leaving));
    assert!(s.r.contact.is_none());
}

#[test]
fn after_the_longest_contact_the_same_hand_has_to_leave_first() {
    let mut s = Scene::new(Some(Sustain {
        max: Some(ms(3000)),
        ..CROWN
    }));
    s.wait(100);
    s.rub(0.6, 30_000);
    assert_eq!(s.p.slow.borrow().len(), 1);
    assert_eq!(s.hold(), None);
    s.cross(false);
    s.wait(800);
    assert!(s.forgotten());
    s.rub(0.6, 2000);
    assert_eq!(s.hold(), Some(Hold::Looping));
}

#[test]
fn a_click_shorter_than_an_absence_ends_nothing() {
    let mut s = Scene::petted();
    let (time, now) = (1000 + s.t as u32, s.now());
    left_press(&mut s.r, &mut s.w, time, now);
    s.t += 100;
    left_release(&mut s.r, time + 100);
    s.r.release_click(&s.w, BOUNDS, false, time + 100, Some(&s.p))
        .unwrap();
    let origin = s.w.confirmed_origin();
    s.r.hand_released(Point::new(origin.x + 78, origin.y + 60), s.now());
    // The hand then rests: that counts from its last movement, not from the press.
    s.wait(1000);
    assert_eq!(s.hold(), Some(Hold::Looping));
    s.wait(700);
    assert_eq!(s.hold(), Some(Hold::Leaving));
}

#[test]
fn another_grab_takes_the_hand_until_it_ends() {
    for back in [true, false] {
        let mut s = Scene::petted();
        s.cross_as(false, NotifyMode::GRAB);
        s.wait(400);
        if back {
            s.cross_as(true, NotifyMode::UNGRAB);
        }
        s.wait(400);
        let hold = if back { Hold::Looping } else { Hold::Leaving };
        assert_eq!(s.hold(), Some(hold));
    }
}

#[test]
fn she_never_goes_on_without_a_hand() {
    let mut s = Scene::petted();
    s.r.forget_hand();
    s.turn();
    assert_eq!(s.hold(), Some(Hold::Leaving));
}

#[test]
fn nothing_about_a_hand_is_kept_longer_than_it_is_used() {
    let quick = Sustain {
        slow_strokes: false,
        ..CROWN
    };
    for sustain in [CROWN, quick] {
        let mut s = Scene::new(Some(sustain));
        s.wait(100);
        // Only crosses her.
        s.cross(true);
        assert!(s.forgotten());
        s.cross(false);
        assert!(s.forgotten());
        // Moves over her, then rests or leaves, and no event follows.
        for leaves in [false, true] {
            s.motion(40, 0);
            assert!(!s.forgotten());
            if leaves {
                s.cross(false);
            }
            s.wait(if leaves { 240 } else { 790 });
            assert!(!s.forgotten());
            s.wait(32);
            assert!(s.forgotten(), "leaves {leaves}");
            s.wait(2000);
        }
        // The same while she leaves a Pet.
        s.rub(0.6, 1500);
        s.wait(1600);
        assert!(s.hold() == Some(Hold::Leaving) && s.forgotten());
        s.motion(40, 0);
        assert!(!s.forgotten());
        s.wait(832);
        assert!(s.hold() == Some(Hold::Leaving) && s.forgotten());
    }
}

#[test]
fn she_answers_the_hand_that_strokes_her_and_forgets_it_with_it() {
    let mut s = Scene::answering();
    // One stroke a second, from side to side.
    let mut sides = [0_i32; 2];
    for k in 0..120 {
        let phase = f64::from(k) * 0.016 * std::f64::consts::TAU;
        s.motion((56.5 - 21.5 * phase.cos()).round() as i32, 0);
        s.turn();
        let x = s.shown.touch.unwrap().place[0];
        sides = [sides[0].min(x), sides[1].max(x)];
    }
    assert!(sides[1] - sides[0] > 100_000, "{sides:?}");
    // Resting: the place stays, the movement ends.
    s.wait(900);
    let resting = s.shown.touch.unwrap();
    assert!(resting.motion.iter().all(|v| v.abs() < 2_000));
    assert_eq!(resting.strength, direct::TOUCH_UNIT);
    // Off her, she knows no position, and after `away` fades the answer out.
    s.cross(false);
    s.turn();
    assert_eq!(s.answer(), [true, false]);
    assert_eq!(s.shown.touch.unwrap().place, resting.place);
    s.wait(1600);
    assert!(s.forgotten() && s.answer() == [false; 2]);
}

#[test]
fn every_event_that_takes_her_from_the_hand_erases_it_before_the_next_frame() {
    let mut s = Scene::answering();
    let now = s.now();
    s.r.fence_visibility_input_with(&mut s.w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
        .unwrap();
    assert!(s.forgotten() && s.answer() == [false; 2], "hidden");

    let mut s = Scene::answering();
    s.r.leave_view();
    assert!(s.forgotten() && s.answer() == [false; 2], "display off");

    let mut s = Scene::answering();
    let time = 1000 + s.t as u32;
    left_press(&mut s.r, &mut s.w, time, now + ms(s.t));
    (s.r.interaction).handle_motion(Point::new(400, 400), time + 20, &BOUNDS);
    assert!(s.r.grip_motion(Point::new(400, 400), BOUNDS, true).unwrap());
    assert!(s.forgotten() && s.answer() == [false; 2], "picked up");

    let mut s = Scene::answering();
    s.r.reset_intent_standing("ground fall").unwrap();
    assert!(s.forgotten() && s.answer() == [false; 2], "falling");

    let mut s = Scene::answering();
    s.r.intent.as_mut().unwrap().close(false);
    assert_eq!(s.answer(), [false; 2], "closing");

    // An interruption forgets the hand, and only her answer fades.
    let mut s = Scene::answering();
    s.r.interrupt_intent("layer changed").unwrap();
    assert!(s.forgotten() && s.answer() == [true, false]);
    s.turn();
    assert!(s.shown.touch.is_some());
    s.wait(400);
    assert_eq!((s.answer(), s.shown.touch), ([false; 2], None));
}

/// Prints one session to stderr. The next test compares them.
#[test]
#[ignore = "started by the_log_does_not_depend_on_the_hand"]
fn log_session() {
    let Ok(session) = std::env::var("OI050_HAND") else {
        return;
    };
    let (ending, hand) = session.split_once(' ').unwrap();
    let mut s = Scene::new(Some(Sustain {
        response: Some(RESPONSE),
        max: (ending == "maximum").then_some(ms(9000)),
        ..CROWN
    }));
    s.wait(100);
    s.rub(0.6, 1008);
    assert_eq!(s.hold(), Some(Hold::Looping));
    eprintln!("MARK petting");
    match hand {
        "gone" => s.cross(false),
        "short" => {}
        "long" => {
            for _ in 0..3 {
                s.rub(1.7, 5000);
                s.wait(1700);
                s.rub(1.7, 2000);
            }
        }
        _ => s.rub(1.7, 20_000),
    }
    if ending == "drag" || ending == "hide" {
        s.wait(40_000 - s.t);
        // Petted again, so that these end a contact.
        s.rub(0.6, 1500);
        s.wait(42_000 - s.t);
        let now = s.now();
        if ending == "hide" {
            s.r.fence_visibility_input_with(&mut s.w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                .unwrap();
        } else {
            let time = 1000 + s.t as u32;
            left_press(&mut s.r, &mut s.w, time, now);
            s.r.interaction
                .handle_motion(Point::new(400, 400), time + 20, &BOUNDS);
            assert!(s.r.grip_motion(Point::new(400, 400), BOUNDS, true).unwrap());
        }
        return;
    }
    s.wait(45_000 - s.t);
    assert_eq!((s.hold(), s.shown.pose), (None, direct::Pose::Idle));
    for facing in [direct::Facing::Right, direct::Facing::Left] {
        admit(
            &mut s.r,
            &s.w,
            Command::Turn(facing),
            ActionOrigin::Developer,
        );
        s.wait(1000);
    }
}

#[test]
fn the_log_does_not_depend_on_the_hand() {
    let run = |ending: &str, hand: &str| {
        let name = format!(
            "{}::log_session",
            module_path!().split_once("::").unwrap().1
        );
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([&name, "--exact", "--ignored", "--nocapture"])
            .env("OI050_HAND", format!("{ending} {hand}"))
            .output()
            .unwrap();
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{text}");
        assert!(text.contains("Accepted Pet") && text.contains("MARK"));
        let private = |line: &&str| {
            line.contains("source=stroke") && line.contains("Completed")
                || (line.split_whitespace()).any(|word| {
                    ["phase", "transition", "interception"]
                        .iter()
                        .any(|p| word.starts_with(p))
                })
        };
        let lower = text.to_lowercase();
        for word in ["touch", "redacted", "strength", "motion", "place", "hand "] {
            assert!(!lower.contains(word), "{word}: {text}");
        }
        let (_, after) = text.split_once("MARK").unwrap();
        assert_eq!(after.lines().find(private), None);
        // The clock of the machine; `eligible_elapsed` keeps the time of each line.
        text.lines()
            .map(|line| match (line.find("Instant {"), line.find('}')) {
                (Some(a), Some(b)) => format!("{}{}", &line[..a], &line[b + 1..]),
                _ => line.to_owned(),
            })
            .collect::<Vec<_>>()
    };
    for ending in ["none", "maximum", "drag", "hide"] {
        let sessions: Vec<_> = std::thread::scope(|scope| {
            let hands = ["short", "gone", "long", "steady"];
            let started = hands.map(|hand| scope.spawn(move || run(ending, hand)));
            started.map(|session| session.join().unwrap()).into()
        });
        if std::env::var_os("OI050_SHOW").is_some() {
            println!("{ending}\n{}", sessions[2].join("\n"));
        }
        for other in &sessions[1..] {
            assert_eq!(&sessions[0], other, "{ending}");
        }
    }
}

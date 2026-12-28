//! Several ways to carry her: which one a pickup chooses, and what every frame
//! says about it afterwards. All frames pass the check of a synthetic backend.
use super::*;
use crate::brain::Brain;
use crate::conformance_tests::{check_held, two_carries};
use crate::direct::{
    Airborne, Capabilities, Facing, Landing, PerformanceTransitions, Physical, Pose, Selection,
    Throw,
};
use crate::draw;
use crate::intentional::{ActionOrigin, Admission, AdmitOutcome, Command, Intentional};

const EDGE: u32 = 380;
const FULL: u32 = 1_000_000;
fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn caps(pet: u64) -> Capabilities {
    let transitions = PerformanceTransitions::default();
    Capabilities {
        held: two_carries().into(),
        pet: Some(ms(pet)),
        transitions: true,
        physical: Physical {
            airborne: Some(Airborne {
                transitions,
                throw: Throw {
                    gravity: 3600,
                    launch_strength: 3000,
                },
            }),
            land: Some(Landing {
                duration: ms(400),
                transitions,
            }),
        },
        ..Capabilities::IDLE
    }
}

/// How the last carry ended, or did not.
#[derive(Clone, Copy, Debug, PartialEq)]
enum After {
    Nothing,
    Release,
    /// A pet performance of this length starts after so many release frames.
    Pet(u64, usize),
    /// Thrown the way she faces, which blends, or the other way, which cuts.
    Throw,
    ThrowTurned,
}

struct Carried {
    replay: Replay,
    caps: Capabilities,
    /// Time of the last frame.
    drawn: u64,
    /// Time of the inputs that follow it.
    t: u64,
    period: u64,
    pointer: Point,
    shown: Selection,
}

impl Carried {
    fn new(facing: Facing, period: u64, pet: u64) -> Self {
        let shown = Selection {
            facing,
            ..Default::default()
        };
        let area = [0, 0, 6000, 900];
        let mut replay = Replay::new(caps(pet), shown, EDGE, area, [2700, 300], true).unwrap();
        replay.intent = replay.intent.with_transitions(ms(250));
        replay.set_period(ms(period));
        let caps = caps(pet);
        Self {
            replay,
            caps,
            drawn: 0,
            t: 0,
            period,
            pointer: Point::new(2800, 400),
            shown,
        }
    }
    fn input(&mut self, kind: &str) {
        let p = [self.pointer.x, self.pointer.y];
        self.replay.input(ms(self.t), kind, p).unwrap();
    }
    fn frame(&mut self) -> Selection {
        self.t += self.period;
        self.drawn = self.t;
        self.shown = self.replay.frame(ms(self.t)).unwrap().0;
        check_held(&self.caps, &self.shown);
        if self.period > 100 {
            assert_eq!(self.shown.response.samples, [[0; 2]; 8]);
            assert_eq!(self.shown.response.envelope, 0);
        }
        self.shown
    }
    /// The next frame, sampled for a presenter that refuses it.
    fn refused(&mut self) -> Selection {
        let t = self.t + self.period;
        let (t, dt) = (ms(t), ms(t - self.drawn));
        let r = &mut self.replay;
        r.fly(t).unwrap();
        let s = stage(&mut r.intent, r.drag, r.size, r.period, t, dt, t).unwrap();
        check_held(&self.caps, &s);
        s
    }
    /// Without a step the last frame is repeated, whatever happened since.
    fn redraw(&mut self) {
        assert_eq!(self.replay.frame(ms(self.drawn)).unwrap().0, self.shown);
    }
    /// Press and drag past the threshold, without any new frame.
    fn grab(&mut self, held: HeldHandle) {
        self.pointer = self.replay.origin + (100, 100);
        self.input("press");
        self.redraw();
        self.replay.hold_next(held).unwrap();
        self.pointer = self.pointer + (12, 0);
        self.input("grab");
    }
    /// The whole pickup: until its first frame she shows the last one and keeps
    /// the press offset. That frame is a cut to the start, at rest.
    fn pickup(&mut self, held: &HeldPerformance) {
        self.grab(held.handle);
        for _ in 0..2 {
            self.redraw();
            let next = self.refused();
            assert_eq!(next.pose, Pose::Held(held.handle));
            assert!(!self.replay.intent.attached());
            self.replay.advance(ms(self.t));
            assert_eq!(self.replay.origin, self.pointer + (-100, -100));
        }
        let facing = self.replay.intent.facing();
        let expected = Selection {
            id: self.replay.intent.sample(ms(self.t + 1), ms(1)).unwrap().id,
            pose: Pose::Held(held.handle),
            facing,
            pin: Some(HeldPin {
                held: held.handle,
                strength: FULL,
            }),
            response: Response {
                envelope: if self.period > 100 { 0 } else { FULL },
                samples: [[0; 2]; 8],
            },
            ..Default::default()
        };
        assert_eq!(self.frame(), expected);
        let [x, y] = held.pins[usize::from(facing == Facing::Right)];
        assert_eq!(self.replay.origin, self.pointer + (-x, -y));
    }
    /// Move her about, then hold still long enough for a gentle release.
    fn swing(&mut self, held: &HeldPerformance) {
        for i in 0..6 {
            self.pointer = self.pointer + (if i < 3 { 9 } else { -9 }, 4);
            self.input("move");
            let s = self.frame();
            assert_eq!((s.pose, s.transition), (Pose::Held(held.handle), None));
            if i > 0 && self.period <= 100 {
                for (spring, sample) in held.springs.iter().zip(s.response.samples) {
                    assert_eq!(spring.is_some(), sample != [0; 2], "{i} {s:?}");
                }
            }
        }
        for _ in 0..(300 / self.period + 1) {
            self.frame();
        }
    }
    fn throw(&mut self, turned: bool) {
        let left = self.replay.intent.facing() == Facing::Left;
        let dx = if left == turned { 8 } else { -8 };
        for _ in 0..20 {
            self.t += 4;
            self.pointer = self.pointer + (dx, -6);
            self.input("move");
        }
        self.input("release");
        assert!(self.replay.flight.is_some());
    }
    fn pet(&mut self) {
        let host = Admission {
            origin: self.replay.origin,
            bounds: self.replay.bounds,
            ground: false,
            paused: false,
            ready: true,
        };
        let none = &mut intentional::no_reactions;
        let outcome = (self.replay.intent).admit(Command::Pet, ActionOrigin::Popup, host, none);
        assert!(matches!(outcome, Ok(AdmitOutcome::Accepted(_))));
    }
    fn end(&mut self, after: After) {
        match after {
            After::Nothing => {}
            After::Release | After::Pet(..) => self.input("release"),
            After::Throw | After::ThrowTurned => self.throw(after == After::ThrowTurned),
        }
    }
    /// The first `frames` frames after `end`, with the pet if it is due.
    fn play(&mut self, after: After, frames: usize) -> Vec<Selection> {
        (0..frames)
            .map(|i| {
                if matches!(after, After::Pet(_, at) if at == i) {
                    self.pet();
                    self.redraw();
                }
                let refused = self.refused();
                let shown = self.frame();
                assert_eq!(refused, shown, "a retry repeats the frame");
                shown
            })
            .collect()
    }
}

/// Whether the pose or its blend still draws a Held performance.
fn draws_held(s: &Selection) -> bool {
    let named = |pose| matches!(pose, Pose::Held(_));
    named(s.pose)
        || s.transition.is_some_and(|t| {
            named(t.base.pose) || t.stages.iter().flatten().any(|stage| named(stage.to.pose))
        })
}

fn every_case(mut case: impl FnMut(Facing, u64, &HeldPerformance, &HeldPerformance)) {
    let [a, b] = two_carries();
    for facing in [Facing::Left, Facing::Right] {
        for period in [16, 66, 250] {
            for (old, new) in [(&a, &b), (&b, &a), (&a, &a)] {
                case(facing, period, old, new);
            }
        }
    }
}

fn carried(facing: Facing, period: u64, pet: u64, held: &HeldPerformance) -> Carried {
    let mut c = Carried::new(facing, period, pet);
    c.frame();
    c.pickup(held);
    c.swing(held);
    c
}

#[test]
fn a_release_keeps_its_own_pin_for_250_ms_whatever_the_pose_does() {
    let mut pin_alone = 0;
    let mut blend_alone = 0;
    every_case(|facing, period, old, _| {
        let late = (220 / period) as usize;
        for after in [
            After::Release,
            After::Throw,
            After::Pet(80, 1),
            After::Pet(1000, 1),
            After::Pet(1000, late.max(1)),
        ] {
            let pet = if let After::Pet(ms, _) = after {
                ms
            } else {
                1000
            };
            let mut c = carried(facing, period, pet, old);
            c.end(after);
            c.redraw();
            let frames = c.play(after, (600 / period) as usize + 1);
            for (i, s) in frames.iter().enumerate() {
                let t = (i as u64 * period) as f64 / 250.0;
                let a = 1.0 - t * t * (3.0 - 2.0 * t);
                let expected = (t < 1.0).then(|| HeldPin {
                    held: old.handle,
                    strength: (a * a * 1e6).round() as u32,
                });
                assert_eq!(s.pin, expected, "{after:?} {i}");
                pin_alone += usize::from(s.pin.is_some() && !draws_held(s));
                blend_alone += usize::from(s.pin.is_none() && draws_held(s));
            }
            // The first frame still draws all of Held.
            let base = frames[0].transition.expect("a blend").base;
            assert_eq!(base.pose, Pose::Held(old.handle));
            if after == After::Release {
                assert!(frames.last().unwrap().transition.is_none());
            }
        }
    });
    // Both directions in which the pose and the pin part ways were covered.
    assert!(
        pin_alone > 0 && blend_alone > 0,
        "{pin_alone} {blend_alone}"
    );
}

#[test]
fn every_regrab_is_a_clean_cut_to_the_new_performance() {
    every_case(|facing, period, old, new| {
        for after in [
            After::Nothing,
            After::Release,
            After::Pet(80, 1),
            After::Pet(1000, (220 / period) as usize),
            After::Throw,
            After::ThrowTurned,
        ] {
            let pet = if let After::Pet(ms, _) = after {
                ms
            } else {
                1000
            };
            // After::Nothing: the first pickup of all, which `carried` makes.
            let frames = if after == After::Nothing { 0..1 } else { 0..20 };
            for frames in frames {
                let mut c = carried(facing, period, pet, old);
                c.end(after);
                c.play(after, frames);
                if after != After::Nothing {
                    c.pickup(new);
                    c.swing(new);
                }
            }
        }
    });
}

#[test]
fn a_release_before_the_first_frame_discards_the_choice() {
    every_case(|facing, period, old, new| {
        for frames in [0, 1, 5] {
            for thrown in [false, true] {
                let mut c = carried(facing, period, 1000, old);
                c.end(After::Release);
                c.play(After::Release, frames);
                c.grab(new.handle);
                c.redraw();
                c.refused();
                let pose = if thrown {
                    c.throw(false);
                    Pose::Airborne
                } else {
                    // Rest first, so that the short drag is no throw.
                    c.t += 400;
                    c.input("release");
                    Pose::Idle
                };
                c.redraw();
                let s = c.frame();
                assert_eq!((s.pose, s.transition, s.pin), (pose, None, None));
                assert!(!c.replay.intent.grip_active());
            }
        }
    });
}

#[test]
fn an_interruption_ends_the_release_with_a_cut() {
    every_case(|facing, period, old, new| {
        for frames in [0, 1, 5] {
            for cancel in [false, true] {
                let mut c = carried(facing, period, 1000, old);
                c.end(After::Release);
                c.play(After::Release, frames);
                if cancel {
                    c.input("cancel");
                } else if c.replay.intent.grip_active() {
                    c.replay.intent.interrupt("hidden").unwrap();
                } else {
                    continue;
                }
                c.redraw();
                let s = c.frame();
                assert_eq!((s.pose, s.transition, s.pin), (Pose::Idle, None, None));
                c.pickup(new);
            }
        }
    });
}

#[test]
fn one_frame_longer_than_the_release_shows_its_start_and_then_nothing_of_it() {
    let [a, _] = two_carries();
    let mut c = carried(Facing::Left, 16, 1000, &a);
    c.end(After::Release);
    c.t += 900;
    let first = c.frame();
    assert_eq!(first.pin.unwrap().strength, FULL);
    c.t += 900;
    let second = c.frame();
    assert_eq!((second.pin, second.transition), (None, None));
}

/// The choice and the pickup, as every owner of both joins them.
struct Carrier {
    brain: Brain,
    intent: Intentional,
}
impl Carrier {
    fn pick_up(&mut self) -> Option<(HeldHandle, [i32; 2])> {
        let held = self.brain.carry(self.intent.carries())?;
        Some((held, self.intent.acquire(held).unwrap()))
    }
    /// The reaction and the Held state.
    fn seeds(&self) -> [u64; 2] {
        [self.intent.reaction_state(), self.brain.held_state()]
    }
}

fn carrier(held: Vec<HeldPerformance>, seed: u64) -> Carrier {
    let transitions = !held.is_empty();
    let caps = Capabilities {
        held,
        transitions,
        ..Capabilities::IDLE
    };
    caps.validate().unwrap();
    let mut brain = Brain::default();
    brain.seed_held(seed);
    Carrier {
        brain,
        intent: Intentional::new(None, ms(16), caps, seed),
    }
}

#[test]
fn only_a_choice_uses_a_random_number_and_never_a_reaction_number() {
    for seed in [0, 1, 7, u64::MAX] {
        let mut none = carrier(vec![], seed);
        let before = none.seeds();
        assert_eq!(none.pick_up(), None);
        assert_eq!(none.seeds(), before);
        let [a, b] = two_carries();
        let mut one = carrier(vec![b], seed);
        for _ in 0..5 {
            assert_eq!(one.pick_up(), Some((b.handle, b.pins[0])));
        }
        assert_eq!(one.seeds(), before);

        let mut two = carrier(vec![a, b], seed);
        let [reactions, mut state] = two.seeds();
        for _ in 0..50 {
            let expected = [a, b][(draw::next(&mut state) % 2) as usize];
            let chosen = two.pick_up();
            assert_eq!(chosen, Some((expected.handle, expected.pins[0])));
            assert_eq!(two.seeds(), [reactions, state]);
        }
    }
}

#[test]
fn a_replay_fixes_one_pickup_without_a_draw_and_chooses_the_next() {
    let [a, b] = two_carries();
    let mut c = Carried::new(Facing::Left, 16, 1000);
    let mut grab = |fixed: Option<HeldHandle>| {
        c.frame();
        if let Some(held) = fixed {
            c.replay.hold_next(held).unwrap();
        }
        let before = c.replay.brain.held_state();
        c.input("grab");
        assert_eq!(c.replay.next, None);
        let Pose::Held(held) = c.frame().pose else {
            panic!("not carried")
        };
        c.input("release");
        (held, before, c.replay.brain.held_state())
    };
    let mut state = draw::mix(u64::from_be_bytes(*b"HeldDraw"));
    let mut drawn = std::collections::BTreeSet::new();
    for _ in 0..12 {
        for fixed in [a, b, a] {
            assert_eq!(grab(Some(fixed.handle)), (fixed.handle, state, state));
        }
        let before = state;
        let chosen = [a, b][(draw::next(&mut state) % 2) as usize].handle;
        assert_eq!(grab(None), (chosen, before, state));
        drawn.insert(chosen.0);
    }
    assert_eq!(drawn.len(), 2);
}

#[test]
fn an_undeclared_performance_is_refused_before_anything_changes() {
    let [a, b] = two_carries();
    for declared in [vec![], vec![a], vec![a, b]] {
        let caps = Capabilities {
            transitions: true,
            held: declared,
            pet: Some(ms(1000)),
            ..Capabilities::IDLE
        };
        let mut intent = Intentional::new(None, ms(16), caps, 0).with_transitions(ms(250));
        let host = Admission {
            origin: Point::new(0, 0),
            bounds: Bounds::new(0, 9, 0, 9),
            ground: false,
            paused: false,
            ready: true,
        };
        let none = &mut intentional::no_reactions;
        let pet = intent.admit(Command::Pet, ActionOrigin::Popup, host, none);
        assert!(matches!(pet, Ok(AdmitOutcome::Accepted(_))));
        let shown = intent.sample(ms(16), ms(16)).unwrap();
        intent.returned(shown, ms(16), Instant::now()).unwrap();
        let next = intent.sample(ms(32), ms(16)).unwrap();
        assert_eq!(next.pose, Pose::Pet);
        for foreign in [HeldHandle(0), HeldHandle(11), HeldHandle(u32::MAX)] {
            assert!(intent.acquire(foreign).is_err());
            assert!(!intent.grip_active());
            assert_eq!(intent.sample(ms(32), ms(16)).unwrap(), next);
            // The petting has not ended, so nothing else may start.
            assert_eq!(intent.pet_terminal(), None);
            let refused = intent.validate(Command::Pet, ActionOrigin::Popup, host);
            assert_eq!(refused, Err(intentional::Rejection::Busy));
        }
    }
}

#[test]
fn equal_seeds_repeat_the_sequence_and_the_weights_hold() {
    let [mut a, b] = two_carries();
    let sequence = |held: Vec<HeldPerformance>, seed, n| {
        let mut two = carrier(held, seed);
        let next = |_| two.pick_up().unwrap().0 .0;
        (0..n).map(next).collect::<Vec<_>>()
    };
    let first = |seed| sequence(vec![a, b], seed, 12);
    assert_eq!(first(0), first(0));
    assert_ne!(first(0), first(1));
    for seed in [0, 1] {
        let both = first(seed);
        assert!(both.contains(&20) && both.contains(&10), "{both:?}");
    }
    a.weight = 3;
    let long = sequence(vec![a, b], 0, 40_000);
    let share = long.iter().filter(|&&h| h == 20).count();
    assert!((29_500..30_500).contains(&share), "{share} of 40000");
}

#[test]
fn the_two_random_streams_never_coincide() {
    let domain = u64::from_be_bytes(*b"HeldDraw");
    for seed in [0, 1, 7, u64::MAX, domain, 0x9e37_79b9_7f4a_7c15] {
        let [mut reactions, mut held] = carrier(vec![], seed).seeds();
        assert_eq!(reactions, seed);
        assert_ne!(reactions, held);
        let numbers = |state: &mut u64| -> std::collections::BTreeSet<u64> {
            (0..2000).map(|_| draw::next(state)).collect()
        };
        assert!(numbers(&mut reactions).is_disjoint(&numbers(&mut held)));
    }
}

/// A runtime that has not prepared a character yet, and every replay.
#[test]
fn an_unseeded_brain_has_the_held_stream_of_seed_zero() {
    let mut seeded = Brain::default();
    seeded.seed_held(0);
    let unseeded = Brain::default().held_state();
    assert_eq!(unseeded, seeded.held_state());
    assert_ne!(unseeded, 0);
}

/// Preparing a character needs a live connection, so pin its source instead.
#[test]
fn the_held_stream_is_seeded_with_the_reactions_of_the_same_character() {
    let source = include_str!("../runtime_presentation.rs");
    let (_, prepare) = source.split_once("let reaction_seed = ").unwrap();
    let (prepare, _) = prepare.split_once("state.prepared(").unwrap();
    let (before, after) = prepare
        .split_once("self.brain.seed_held(reaction_seed);")
        .unwrap();
    assert!(before.contains(".rotate_left(17);"));
    assert!(after.contains("Intentional::new(") && after.contains("reaction_seed,"));
}

#[test]
fn a_bad_performance_is_refused_at_launch_wherever_it_stands() {
    let good = caps(1000);
    good.validate().unwrap();
    let refused = |edit: &dyn Fn(&mut Capabilities)| {
        let mut caps = good.clone();
        edit(&mut caps);
        caps.validate().unwrap_err().to_string()
    };
    let spring = |hz, damping| {
        Some(Spring {
            hz,
            damping,
            vertical: false,
        })
    };
    assert!(refused(&|c| c.held[1].handle = c.held[0].handle).contains("Repeated"));
    for weight in [0, 1001, u32::MAX] {
        assert!(refused(&|c| c.held[1].weight = weight).contains("weight"));
    }
    for bad in [
        spring(0.4, 0.5),
        spring(6.1, 0.5),
        spring(2., 0.2),
        spring(2., 1.1),
        spring(f64::NAN, 0.5),
    ] {
        assert!(refused(&|c| c.held[1].springs[7] = bad).contains("spring"));
    }
    assert!(refused(&|c| c.transitions = false).contains("transitions"));
    assert!(refused(&|c| c.held.clear()).contains("Airborne requires Held"));
    // The number of performances has no bound of its own.
    let mut many = good.clone();
    many.held = (0..5000)
        .map(|i| HeldPerformance {
            handle: HeldHandle(i),
            weight: 1000,
            ..good.held[0]
        })
        .collect();
    many.validate().unwrap();

    let size = Size::new(EDGE, EDGE);
    good.validate_pins(size).unwrap();
    for pin in [[0, 9], [9, 0], [-1, 9], [379, 9], [9, 379], [i32::MAX, 9]] {
        for facing in 0..2 {
            let mut caps = good.clone();
            caps.held[1].pins[facing] = pin;
            assert!(caps.validate_pins(size).is_err(), "{pin:?}");
            let area = [0, 0, 1800, 900];
            let replay = Replay::new(caps, Selection::default(), EDGE, area, [0, 0], true);
            assert!(replay.is_err(), "{pin:?}");
        }
    }
}

#[test]
fn a_replay_refuses_an_unknown_performance_and_forgets_a_cancelled_one() {
    let mut c = Carried::new(Facing::Left, 16, 1000);
    assert!(c.replay.hold_next(HeldHandle(0)).is_err());
    assert!(c.replay.hold_next(HeldHandle(1)).is_err());
    c.replay.hold_next(HeldHandle(10)).unwrap();
    c.input("cancel");
    assert_eq!(c.replay.next, None);
}

#[test]
fn no_action_is_admitted_while_she_is_carried() {
    let [a, _] = two_carries();
    let mut c = Carried::new(Facing::Left, 16, 1000);
    c.frame();
    c.grab(a.handle);
    for _ in 0..2 {
        let host = Admission {
            origin: c.replay.origin,
            bounds: c.replay.bounds,
            ground: false,
            paused: false,
            ready: true,
        };
        for origin in [ActionOrigin::Popup, ActionOrigin::Developer] {
            let refused = c.replay.intent.validate(Command::Pet, origin, host);
            assert_eq!(refused, Err(intentional::Rejection::Busy));
        }
        assert_eq!(c.frame().pose, Pose::Held(a.handle));
    }
}

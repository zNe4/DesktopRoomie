//! Petting by place: the region of the first stroke chooses, and nothing after
//! it chooses again until she has left the Pet. Synthetic input only.
use super::*;
use crate::diagnostics::Fault;
use crate::direct::{
    ReactionEffect, ReactionHandle, ReactionOrigin, ReactionPerformance, ReactionPosture,
    ReactionRule, ReactionTrigger, RegionHandle, RegionSet, TouchRegion,
};

const LEFT: f64 = 32.0;
const RIGHT: f64 = 78.0;
/// Two regions beside each other. Beyond them she is touched elsewhere.
const ENDS: [i32; 2] = [55, 101];

fn by(region: Option<u8>, handle: u32, sustain: Option<Sustain>) -> ReactionRule {
    ReactionRule {
        trigger: ReactionTrigger::Pet,
        posture: None,
        ground: None,
        origin: None,
        region: region.map(|region| RegionSet {
            named: if region < 32 { 1 << region } else { 0 },
            elsewhere: region >= 32,
        }),
        weight: 1,
        cooldown: ms(0),
        effect: ReactionEffect::Performance(ReactionPerformance {
            handle: ReactionHandle(handle),
            duration: ms(if sustain.is_some() { 11_500 } else { 900 }),
            channels: Default::default(),
            transitions: Default::default(),
            sustain,
        }),
    }
}

fn scene(rules: Vec<ReactionRule>) -> Scene {
    let table = ReactionTable::new(rules, None, true, 2).unwrap();
    let mut s = Scene::with(table, ENDS.to_vec());
    s.wait(100);
    s
}

/// Left and right each have a petting that lasts, elsewhere has one that does
/// not, and her menu has its own.
fn everywhere() -> Vec<ReactionRule> {
    vec![
        by(Some(0), 1, Some(CROWN)),
        by(Some(1), 2, Some(CROWN)),
        by(Some(32), 3, None),
        ReactionRule {
            origin: Some(ReactionOrigin::Popup),
            ..by(None, 4, None)
        },
    ]
}

impl Scene {
    fn playing(&self) -> Option<u32> {
        match self.shown.pose {
            direct::Pose::Reaction(handle) => Some(handle.0),
            _ => None,
        }
    }
    fn asked(&self) -> usize {
        self.p.asked.borrow().len()
    }
    fn stroke_points(&self) -> usize {
        self.r.pet_stroke.as_ref().unwrap().points()
    }
    /// Strokes around `middle` until a stroke is recognized, without frames.
    fn until_recognized(&mut self, middle: f64) {
        for k in 0..700 {
            self.t += 8;
            let phase = f64::from(k) * 0.008 / 0.5 * std::f64::consts::TAU;
            self.motion((middle - 16.0 * phase.cos()).round() as i32, 0);
            if self.r.pending_pet.is_some() {
                return;
            }
        }
        panic!("no stroke");
    }
    /// She walks, and a step is on its way.
    fn walking(&mut self) {
        admit(
            &mut self.r,
            &self.w,
            Command::Walk(Point::new(160, 100)),
            ActionOrigin::Routine,
        );
        self.turn();
        let now = self.now();
        assert!(self
            .r
            .service_directed_step_with(&mut self.w, || now + PERIOD, record_request)
            .unwrap());
    }
}

#[test]
fn the_place_of_the_first_stroke_chooses_and_crossing_never_does() {
    for (middle, other, expected, period) in [
        (LEFT, RIGHT, 1, 0.6),
        (RIGHT, LEFT, 2, 0.6),
        // Slow strokes, recognized by the slow rule.
        (LEFT, RIGHT, 1, 2.4),
        (RIGHT, LEFT, 2, 2.4),
    ] {
        let mut s = scene(everywhere());
        s.rub_at(middle, 16.0, period, if period < 1.0 { 1500 } else { 5000 });
        assert_eq!(
            (s.playing(), s.hold()),
            (Some(expected), Some(Hold::Looping))
        );
        assert_eq!(s.p.slow.borrow()[..], [period > 1.0]);
        // One question, about the middle of the stroke.
        let asked = s.p.asked.borrow().clone();
        assert_eq!(asked.len(), 1);
        assert!((f64::from(asked[0][0]) - middle).abs() <= 2.0 && asked[0][1] == 60);
        // Over the border and beyond, for long.
        for _ in 0..4 {
            s.rub_at(other, 16.0, period, 2500);
            s.rub(1.2, 2500);
            assert_eq!((s.playing(), s.asked()), (Some(expected), 1));
            assert_eq!((s.hold(), s.stroke_points()), (Some(Hold::Looping), 0));
        }

        // The hand comes back during the exit, on the other region: she goes on
        // with the same performance, and nobody asks where.
        s.wait(1600);
        assert_eq!(s.hold(), Some(Hold::Leaving));
        s.rub_at(other, 16.0, 0.6, 600);
        assert_eq!(
            (s.hold(), s.playing()),
            (Some(Hold::Looping), Some(expected))
        );
        assert_eq!((s.asked(), s.stroke_points()), (1, 0));

        // After the exit it is a new interaction, which chooses anew.
        s.wait(6000);
        assert_eq!((s.hold(), s.playing(), s.forgotten()), (None, None, true));
        s.rub_at(other, 16.0, 0.6, 1500);
        assert_eq!((s.playing(), s.asked()), (Some(3 - expected), 2));
    }
}

#[test]
fn petting_that_does_not_last_chooses_by_place_too() {
    // Nothing here lasts: left and right play once.
    let mut s = scene(vec![by(Some(0), 1, None), by(Some(1), 2, None)]);
    let intent = s.r.intent.as_ref().unwrap();
    assert!(!intent.sustains() && intent.pets_by_place() && s.r.follows_hand());
    s.rub_at(LEFT, 16.0, 0.6, 1000);
    assert_eq!((s.playing(), s.asked(), s.hold()), (Some(1), 1, None));
    // It goes on over the other region, to its end.
    s.rub_at(RIGHT, 16.0, 0.6, 500);
    assert_eq!((s.playing(), s.asked(), s.stroke_points()), (Some(1), 1, 0));
    s.wait(3000);
    assert!(s.playing().is_none() && s.forgotten());
    s.rub_at(RIGHT, 16.0, 0.6, 1000);
    assert_eq!((s.playing(), s.asked()), (Some(2), 2));

    // An unfinished stroke is gone after 0.8 s, or 0.25 s outside her, without
    // any further event.
    s.wait(4000);
    for leaves in [false, true] {
        s.motion(40, 0);
        assert_eq!(s.stroke_points(), 2);
        if leaves {
            s.cross(false);
            assert_eq!(s.stroke_points(), 0);
        }
        s.wait(if leaves { 240 } else { 790 });
        assert!(!s.forgotten());
        s.wait(32);
        assert!(s.forgotten(), "leaves {leaves}");
    }
    // The owner loop wakes for it.
    let source = include_str!("../lib.rs");
    assert_eq!(source.matches("|| runtime.follows_hand())").count(), 1);
}

#[test]
fn elsewhere_her_menu_and_places_without_an_answer() {
    let mut s = scene(everywhere());
    s.rub_at(118.0, 16.0, 0.6, 1000);
    assert_eq!((s.playing(), s.asked()), (Some(3), 1));
    s.wait(4000);
    // Her menu names no place, so it is not asked for and no such rule answers.
    let (now, before) = (s.now(), s.asked());
    let menu =
        s.r.admit_popup_action(&s.w, BOUNDS, false, interaction::MenuItem::Pet, Some(&s.p));
    assert!(matches!(menu, Ok(Some(AdmitOutcome::Accepted(_)))));
    s.turn();
    assert_eq!(
        (s.playing(), s.asked(), now < s.now()),
        (Some(4), before, true)
    );

    // Nothing answers the right side: refused, with the usual pause, and
    // nothing is kept. The left side still answers.
    let mut s = scene(vec![by(Some(0), 1, Some(CROWN))]);
    s.rub_at(RIGHT, 16.0, 0.5, 900);
    let asked = s.asked();
    assert!(asked == 1 && s.playing().is_none() && s.stroke_points() == 0);
    s.rub_at(RIGHT, 16.0, 0.5, 400);
    assert_eq!((s.asked(), s.playing()), (1, None));
    s.wait(1000);
    s.rub_at(LEFT, 16.0, 0.5, 1000);
    assert_eq!((s.asked(), s.playing()), (2, Some(1)));

    // A slow stroke where only a quick one is accepted: the place decides which
    // rules there are, and none of them takes it.
    let quick = Sustain {
        slow_strokes: false,
        ..CROWN
    };
    let mut s = scene(vec![
        by(Some(0), 1, Some(quick)),
        by(Some(1), 2, Some(CROWN)),
    ]);
    s.rub_at(LEFT, 16.0, 2.4, 6000);
    assert!(s.asked() >= 1 && s.playing().is_none());
    s.wait(1000);
    s.rub_at(RIGHT, 16.0, 2.4, 6000);
    assert_eq!(s.playing(), Some(2));
}

#[test]
fn a_waiting_stroke_keeps_the_place_it_had_and_loses_it_with_the_request() {
    let mut s = scene(everywhere());
    s.walking();
    s.until_recognized(LEFT);
    let region = TouchRegion::Region(RegionHandle(0));
    assert!(s.r.pending_pet.is_some_and(|(_, place)| place == region));
    assert_eq!((s.asked(), s.stroke_points()), (1, 0));
    // By now another region is there. The question was already answered.
    s.p.ends = vec![0, 200];
    let (requested, now) = (s.w.requested_origin(), s.now());
    assert_eq!(notify(&mut s.r, &mut s.w, requested, now), None);
    assert!((s.r)
        .service_pending_pet(&s.w, BOUNDS, false, now, Some(&s.p))
        .unwrap());
    s.turn();
    assert_eq!((s.playing(), s.asked()), (Some(1), 1));
    assert!(s.r.pending_pet.is_none());

    type End = fn(&mut Scene);
    let ends: [(&str, End); 7] = [
        ("reset", |s| s.r.reset_pet_stroke()),
        ("hand forgotten", |s| s.r.forget_hand()),
        ("press", |s| {
            let (time, now) = (1000 + s.t as u32, s.now());
            left_press(&mut s.r, &mut s.w, time, now);
        }),
        ("hidden", |s| {
            (s.r)
                .fence_visibility_input_with(&mut s.w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                .unwrap()
        }),
        ("display off", |s| s.r.leave_view()),
        ("another grab", |s| s.cross_as(false, NotifyMode::GRAB)),
        ("refused, since the hand left", |s| {
            s.cross(false);
            let (requested, now) = (s.w.requested_origin(), s.now());
            assert_eq!(notify(&mut s.r, &mut s.w, requested, now), None);
            assert!(!(s.r)
                .service_pending_pet(&s.w, BOUNDS, false, now, Some(&s.p))
                .unwrap());
        }),
    ];
    for (name, end) in ends {
        let mut s = scene(everywhere());
        s.walking();
        s.until_recognized(LEFT);
        end(&mut s);
        assert!(s.r.pending_pet.is_none(), "{name}");
        assert_eq!((s.stroke_points(), s.asked()), (0, 1), "{name}");
    }
}

#[test]
fn seated_petting_chooses_by_place() {
    let seated = |rule: ReactionRule| ReactionRule {
        posture: Some(ReactionPosture::Sitting),
        ..rule
    };
    // Fast and slow strokes, at 60 and at 15 pictures a second.
    for (period, frame) in [(0.6, 16), (2.4, 16), (0.6, 64), (2.4, 64)] {
        let mut s = scene(vec![
            ReactionRule {
                posture: Some(ReactionPosture::Standing),
                ..by(Some(1), 2, None)
            },
            seated(by(Some(0), 5, Some(CROWN))),
            seated(by(Some(1), 6, Some(CROWN))),
        ]);
        s.frame = frame;
        admit(&mut s.r, &s.w, Command::Sit, ActionOrigin::Developer);
        s.wait(400);
        assert_eq!(s.shown.pose, direct::Pose::Sitting);
        for (middle, expected) in [(LEFT, 5), (RIGHT, 6)] {
            s.rub_at(middle, 16.0, period, 5000);
            assert_eq!(
                (s.playing(), s.hold()),
                (Some(expected), Some(Hold::Looping)),
                "{period} s, {frame} ms"
            );
            s.wait(8000);
            assert_eq!(s.shown.pose, direct::Pose::Sitting);
        }
        assert_eq!(s.asked(), 2);
    }
}

#[test]
fn a_faulty_answer_to_a_stroke_ends_the_run_with_a_fixed_class() {
    let mut s = scene(everywhere());
    // The presenter answers a third region, which it never declared.
    s.p.ends = vec![0, 0, 200];
    let origin = s.w.confirmed_origin();
    let mut failed = None;
    for (k, x) in [20, 60, 20, 60].into_iter().enumerate() {
        let event = MotionNotifyEvent {
            response_type: 6,
            event: s.w.window,
            root: 1,
            same_screen: true,
            time: 2000 + 40 * k as u32,
            event_x: x,
            event_y: 60,
            root_x: origin.x as i16 + x,
            root_y: origin.y as i16 + 60,
            ..Default::default()
        };
        let now = s.now();
        failed = (s.r)
            .stroke_motion(&s.w, BOUNDS, false, &event, 1, now, Some(&s.p))
            .err();
    }
    let error = failed.expect("an error");
    assert_eq!(Fault::of(&*error), Fault::PresenterRegionContract);
    assert!(s.stroke_points() == 0 && s.r.pending_pet.is_none());
}

/// The contact, its times, the exit and the answer to the hand are the same
/// whether or not the place chose the performance: frame by frame.
#[test]
fn a_place_changes_nothing_but_the_choice() {
    let lasting = Sustain {
        response: Some(RESPONSE),
        max: Some(ms(9_000)),
        ..CROWN
    };
    let play = |rules: Vec<ReactionRule>| {
        let mut s = scene(rules);
        let mut seen = Vec::new();
        let mut script = |s: &mut Scene, step: &dyn Fn(&mut Scene)| {
            step(s);
            seen.push((s.t, format!("{:?}", s.shown.phase), s.hold(), s.shown.touch));
        };
        for k in 0..2600_u32 {
            let phase = f64::from(k) * 0.016 / 0.9 * std::f64::consts::TAU;
            // Strokes, a rest, strokes elsewhere, off her, back, and all again.
            script(&mut s, &|s| {
                match k % 1300 {
                    0..=199 => s.motion((LEFT - 16.0 * phase.cos()).round() as i32, 0),
                    300..=399 => s.motion((RIGHT - 16.0 * phase.cos()).round() as i32, 0),
                    400 => s.cross(false),
                    470..=520 => s.motion((RIGHT - 16.0 * phase.cos()).round() as i32, 0),
                    521..=1100 if k > 1300 => s.motion((56.0 - 21.0 * phase.sin()) as i32, 0),
                    _ => {}
                }
                s.turn();
            });
        }
        let slow = s.p.slow.borrow().clone();
        (seen, slow, s.asked())
    };
    let (plain, first, never) = play(vec![by(None, 1, Some(lasting))]);
    let (placed, second, asked) = play(vec![
        by(Some(0), 1, Some(lasting)),
        by(Some(1), 1, Some(lasting)),
    ]);
    assert_eq!((never, asked, &first), (0, first.len(), &second));
    assert!(asked >= 2 && plain.iter().any(|f| f.2 == Some(Hold::Spent)));
    for (a, b) in plain.iter().zip(&placed) {
        assert_eq!(a, b);
    }
}

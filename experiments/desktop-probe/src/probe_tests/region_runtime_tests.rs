//! The place of a press: when it is asked for, what answers it and where it ends.
use super::*;
use crate::diagnostics::Fault;
use crate::intentional::AdmitOutcome;
use x11rb::protocol::xproto::GrabStatus;

const CHEEK: TouchRegion = TouchRegion::Region(RegionHandle(1));

/// She stands there, shown.
fn standing(answer: TouchRegion) -> Run {
    let mut s = Run::new(answer);
    s.turns(3);
    s
}

fn held(s: &Run) -> Option<TouchRegion> {
    s.rig.r.left_click.map(|click| click.region)
}

fn drawn(s: &Run) -> Pose {
    s.rig.r.intent.as_ref().unwrap().planned_pose()
}

#[test]
fn a_backend_without_bones_chooses_by_the_first_of_its_regions() {
    // The first box covers a part of the second one.
    let boxes = vec![[60, 60, 80, 80], [70, 70, 95, 95]];
    for (at, expected) in [
        ((65, 65), Some(1)),
        // In both of them.
        ((75, 75), Some(1)),
        ((79, 79), Some(1)),
        ((80, 80), Some(2)),
        ((94, 94), Some(2)),
        // In neither. No rule is for elsewhere.
        ((95, 95), None),
        ((20, 90), None),
    ] {
        let mut s = standing(TouchRegion::Unavailable);
        s.place.boxes = boxes.clone();
        let outcome = s.tap_at(at, 100);
        // The one question is about the pixel of the press.
        assert_eq!(
            (s.place.asked.get(), s.place.pixel.get()),
            (1, [at.0, at.1])
        );
        match expected {
            Some(handle) => {
                assert!(matches!(outcome, Some(AdmitOutcome::Accepted(_))), "{at:?}");
                assert_eq!(drawn(&s), Pose::Reaction(ReactionHandle(handle)));
            }
            None => assert!(matches!(outcome, Some(AdmitOutcome::Rejected(_))), "{at:?}"),
        }
        assert_eq!(held(&s), None);
    }
    crate::clock::set(None);
}

#[test]
fn it_is_asked_once_and_only_for_a_left_press_that_can_become_a_poke() {
    let mut s = standing(CHEEK);
    s.press(3);
    assert_eq!((s.place.asked.get(), held(&s)), (0, None));

    // The press only stops a walk.
    let mut s = standing(CHEEK);
    let host = s.rig.r.settled_semantic_admission(&s.rig.w, BOUNDS, false);
    let walk = intentional::Command::Walk(START + (200, 0));
    let origin = intentional::ActionOrigin::Routine;
    let intent = s.rig.r.intent.as_mut().unwrap();
    let walking = intent.admit(walk, origin, host, &mut crate::intentional::no_reactions);
    assert!(matches!(walking, Ok(AdmitOutcome::Accepted(_))));
    s.frame(s.rig.now() + ms(32));
    s.press(1);
    assert_eq!(s.place.asked.get(), 0);
    let click = s.rig.r.left_click.unwrap();
    assert!(click.interrupted_action && click.region == TouchRegion::Unavailable);

    // Nothing is asked before the grab is granted, or for another character.
    for (status, by_place, asked) in [
        (GrabStatus::ALREADY_GRABBED, true, 0),
        (GrabStatus::SUCCESS, false, 0),
        (GrabStatus::SUCCESS, true, 1),
    ] {
        let mut s = standing(CHEEK);
        if !by_place {
            let caps = Capabilities {
                regions: REGIONS,
                ..caps(FLYING)
            };
            caps.validate().unwrap();
            s.rig.r.intent = Some(intentional::Intentional::new(Some(60.0), PERIOD, caps, 0));
        }
        let event = s.rig.event(1);
        let (now, place) = (s.rig.now(), &s.place);
        let grab = |_: &ManagedProbeWindow, _| {
            assert_eq!(place.asked.get(), 0);
            Ok((status, 1))
        };
        let origin = |_: &ProbeRuntime, w: &ManagedProbeWindow| Ok(w.confirmed_origin());
        (s.rig.r)
            .body_press_with(
                &mut s.rig.w,
                &event,
                1,
                false,
                || now,
                origin,
                grab,
                Some(place),
            )
            .unwrap();
        assert_eq!(s.place.asked.get(), asked);
        let region = (status == GrabStatus::SUCCESS).then_some(match by_place {
            true => CHEEK,
            false => TouchRegion::Unavailable,
        });
        assert_eq!(held(&s), region);
    }
    crate::clock::set(None);
}

/// One way in which a press ends.
type End = fn(&mut Run);

#[test]
fn every_way_a_press_ends_discards_its_place_by_itself() {
    let ends: [(&str, End); 9] = [
        ("release", |s| {
            let time = s.rig.time as u32 + 90;
            (s.rig.r)
                .release_click(&s.rig.w, BOUNDS, false, time, Some(&s.place))
                .unwrap();
        }),
        ("late release", |s| {
            let time = s.rig.time as u32 + 900;
            (s.rig.r)
                .release_click(&s.rig.w, BOUNDS, false, time, Some(&s.place))
                .unwrap();
        }),
        ("drag", |s| {
            s.rig.motion(s.rig.pointer + (12, 0));
            assert!(s.rig.r.interaction.is_dragging());
        }),
        ("cancelled, as at shutdown", |s| s.rig.cancel()),
        ("release while she is unavailable", |s| {
            s.rig.r.body = BodyAvailability::Unavailable;
            let time = s.rig.time as u32 + 5;
            (s.rig.r)
                .cancel_interrupted_left_release_with(&mut s.rig.w, time, |p| {
                    p.release_with(|| Ok(())).map(|_| ())
                })
                .unwrap();
        }),
        ("unavailable", |s| s.rig.r.unavailable(false)),
        ("destroyed", |s| s.rig.r.unavailable(true)),
        ("input fence, as when hidden", |s| {
            s.rig
                .r
                .fence_visibility_input_with(&mut s.rig.w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                .unwrap();
        }),
        ("next press", |s| {
            s.rig.r.interaction.cancel(x11rb::CURRENT_TIME);
            s.rig.r.pointer.release_with(|| Ok(())).unwrap();
            s.press(3);
        }),
    ];
    for (name, end) in ends {
        let mut s = standing(CHEEK);
        s.press(1);
        assert_eq!(held(&s), Some(CHEEK), "{name}");
        end(&mut s);
        assert_eq!(held(&s), None, "{name}");
    }

    // The two arms of the native loop that only release the grab.
    let source = include_str!("../lib.rs");
    for arm in [
        "ReleaseGrabAndMoveWindow { time, target }",
        "ReleaseGrab { time }",
    ] {
        let arm = format!("HostAction::{arm} => {{\n");
        let (_, body) = source.split_once(&arm).expect("one arm");
        assert!(body.trim_start().starts_with("runtime.forget_click();"));
    }
    crate::clock::set(None);
}

#[test]
fn the_safety_net_discards_a_place_that_no_path_did() {
    let source = include_str!("../lib.rs");
    assert_eq!(source.matches("runtime.expire_click();").count(), 1);
    let mut s = standing(CHEEK);
    s.press(1);
    // Held for long: it stays until the press ends.
    s.rig.time += 5_000;
    s.rig.r.expire_click();
    assert_eq!(held(&s), Some(CHEEK));
    s.rig.r.interaction.cancel(x11rb::CURRENT_TIME);
    assert_eq!(held(&s), Some(CHEEK));
    s.rig.r.expire_click();
    assert_eq!(held(&s), None);
    crate::clock::set(None);
}

#[test]
fn a_faulty_answer_ends_the_run_with_a_fixed_class() {
    struct Panics;
    impl direct::Presenter for Panics {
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
            unreachable!()
        }
        fn region_at(&self, pixel: [i32; 2]) -> TouchRegion {
            panic!("no region at {pixel:?}")
        }
    }
    let error = direct::ask_region(&Panics, [7, 7], 2).unwrap_err();
    assert_eq!(Fault::of(&*error), Fault::PresenterPanic);
    for (handle, regions, valid) in [(1, 2, true), (2, 2, false), (0, 0, false), (255, 32, false)] {
        let mut s = standing(TouchRegion::Region(RegionHandle(handle)));
        s.place.boxes.clear();
        match direct::ask_region(&s.place, [7, 7], regions) {
            Ok(region) => assert!(valid && region == s.place.answer),
            Err(error) => {
                assert!(!valid);
                assert_eq!(Fault::of(&*error), Fault::PresenterRegionContract);
                assert!(!error.to_string().contains(&handle.to_string()));
            }
        }
    }
    // In the press itself nothing is kept, and the run ends.
    let mut s = standing(TouchRegion::Region(RegionHandle(REGIONS)));
    let (event, now) = (s.rig.event(1), s.rig.now());
    let pressed = s.rig.r.body_press_with(
        &mut s.rig.w,
        &event,
        1,
        false,
        || now,
        |_, w| Ok(w.confirmed_origin()),
        |_, _| Ok((GrabStatus::SUCCESS, 1)),
        Some(&s.place),
    );
    assert!(pressed.is_err() && held(&s).is_none());
}

#[test]
fn printing_a_place_tells_nothing() {
    let mut seen = std::collections::BTreeSet::new();
    for region in ANSWERS {
        let click = runtime_input::LeftClick {
            press_time: 5,
            interrupted_action: false,
            region,
        };
        let ctx = direct::ReactionContext {
            posture: direct::ReactionPosture::Standing,
            facing: Facing::Left,
            ground: true,
            origin: ReactionOrigin::Click,
            channels: ChannelMask::NONE,
            slow_stroke: false,
            region,
        };
        seen.insert(format!("{region:?} {click:?} {ctx:?} {click:#?}"));
    }
    assert_eq!(seen.len(), 1);
    assert!(seen.first().unwrap().starts_with("<redacted> "));
    assert_eq!(format!("{:?}", RegionHandle(3)), "<redacted>");
}

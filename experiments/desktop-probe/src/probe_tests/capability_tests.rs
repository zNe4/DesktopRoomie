//! OI-043: characters that lack walking, sitting, petting or the animations
//! between standing and sitting.
use super::*;
use crate::interaction::MenuItem;
use crate::overlay::{OverlayHandle, OverlayTiming, ResolvedOverlay, ResolvedOverlays};

const PERIOD: Duration = Duration::from_millis(20);
/// As long as the built-in animations, and longer than any blend.
const POSTURE: Duration = Duration::from_millis(667);
/// Over before a blend from the pose before it is.
const REACTION: Duration = Duration::from_millis(120);
/// Still playing after that blend. Only `Pet` gets this one.
const LONG_REACTION: Duration = Duration::from_millis(700);
const CUT: PerformanceTransitions = PerformanceTransitions {
    entry_ms: Some(0),
    exit_ms: None,
};
/// Reactions report the posture they were resolved for in their handle.
const SEATED: Pose = Pose::Reaction(ReactionHandle(7));

const fn sits(sit_down: bool, stand_up: bool) -> Option<PostureDurations> {
    Some(PostureDurations {
        sit_down: if sit_down { Some(POSTURE) } else { None },
        stand_up: if stand_up { Some(POSTURE) } else { None },
    })
}

const FULL: Capabilities = Capabilities {
    held: Vec::new(),
    walk_edges_per_second: Some(0.5),
    posture: sits(true, true),
    pet: Some(REACTION),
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
    pose_transitions: crate::direct::PoseTransitions::NONE,
    pose_channels: crate::direct::PoseChannels::NONE,
    physical: crate::direct::Physical::NONE,
    attention: None,
    regions: 0,
    poke_regions: false,
    pet_regions: false,
};
fn direct() -> Capabilities {
    Capabilities {
        posture: sits(false, false),
        ..FULL
    }
}
fn idle_only() -> Capabilities {
    Capabilities {
        walk_edges_per_second: None,
        posture: None,
        pet: None,
        ..FULL
    }
}
/// Every reaction flag a character who sits can declare.
fn reacts() -> Capabilities {
    Capabilities {
        reactions: true,
        idle_cue_standing: true,
        idle_cue_sitting: true,
        seated_pet: true,
        standing_pet: true,
        stroke_pet: true,
        sustained_pet: false,
        slow_stroke_standing: false,
        slow_stroke_sitting: false,
        ..FULL
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn react(trigger: ReactionTrigger, ctx: ReactionContext) -> ReactionResolution {
    ReactionResolution::Resolved(ResolvedReaction {
        handle: ReactionHandle(if ctx.posture == ReactionPosture::Sitting {
            7
        } else {
            1
        }),
        rule_id: None,
        duration: if trigger == ReactionTrigger::Pet {
            LONG_REACTION
        } else {
            REACTION
        },
        cooldown: Duration::ZERO,
        channels: ChannelMask::NONE,
        transitions: PerformanceTransitions::default(),
        sustain: None,
    })
}

struct Rig {
    intent: Intentional,
    now: Duration,
}

impl Rig {
    fn new(caps: Capabilities, blend: Duration) -> Self {
        caps.validate().unwrap();
        let mut rig = Self {
            intent: Intentional::new(caps.walk_edges_per_second.map(|_| 100.), PERIOD, caps, 0)
                .with_transitions(blend),
            now: Duration::ZERO,
        };
        rig.frame(PERIOD);
        rig
    }

    fn admit(&mut self, command: Command) -> AdmitOutcome {
        let host = Admission {
            origin: Point::new(0, 0),
            bounds: ValidOriginBounds::new(-900, 900, -900, 900),
            ground: false,
            paused: false,
            ready: true,
        };
        self.intent
            .admit(
                command,
                ActionOrigin::Developer,
                host,
                &mut |trigger, ctx, _, _| Ok(react(trigger, ctx)),
            )
            .unwrap()
    }

    fn accept(&mut self, command: Command) {
        let outcome = self.admit(command);
        assert!(matches!(outcome, AdmitOutcome::Accepted(_)), "{outcome:?}");
    }

    fn frame(&mut self, delta: Duration) -> Selection {
        self.now += delta;
        let shown = self.intent.sample(self.now, delta).unwrap();
        self.intent
            .returned(shown, self.now, Instant::now())
            .unwrap();
        shown
    }

    /// Frames until the current action and its blends are over.
    fn settle(&mut self) -> Selection {
        for _ in 0..200 {
            let shown = self.frame(PERIOD);
            if self.intent.active.is_none() && shown.transition.is_none() {
                return shown;
            }
        }
        panic!("did not settle")
    }

    /// Movement may start, so the frame on screen must not be a seated one.
    fn moves(&mut self) -> bool {
        self.intent.deadline().is_some()
    }
}

/// Read from the frame alone, not from the host's own flag.
fn seated(shown: Selection) -> bool {
    let sitting = |pose| pose == Pose::Sitting || pose == SEATED;
    sitting(shown.pose)
        || shown.transition.is_some_and(|t| {
            sitting(t.base.pose) || t.stages.iter().flatten().any(|s| sitting(s.to.pose))
        })
}

#[test]
fn each_transition_animation_is_independently_optional() {
    for (down, up) in [(false, false), (true, false), (false, true), (true, true)] {
        for blend in [0, 250, 500].map(ms) {
            let caps = Capabilities {
                posture: sits(down, up),
                ..FULL
            };
            let mut rig = Rig::new(caps, blend);
            for (command, animated, through, last, from, to) in [
                (
                    Command::Sit,
                    down,
                    Pose::SitDown,
                    Pose::Sitting,
                    Posture::Standing,
                    Posture::Sitting,
                ),
                (
                    Command::Stand,
                    up,
                    Pose::StandUp,
                    Pose::Idle,
                    Posture::Sitting,
                    Posture::Standing,
                ),
            ] {
                rig.accept(command);
                // Nothing counts before a frame has been shown.
                assert_eq!(rig.intent.posture, from);
                let first = rig.frame(PERIOD);
                assert_eq!(first.pose, if animated { through } else { last });
                assert_eq!(first.transition.is_some(), !blend.is_zero());
                assert_eq!(rig.intent.posture, if animated { from } else { to });
                assert_eq!(rig.intent.active.is_some(), animated);
                assert_eq!(rig.settle().pose, last);
                assert_eq!(rig.intent.posture, to);
            }
        }
    }
}

#[test]
fn a_direct_change_that_no_frame_has_shown_can_be_withdrawn() {
    for (command, posture) in [
        (Command::Sit, Posture::Standing),
        (Command::Stand, Posture::Sitting),
        (Command::Walk(Point::new(-90, 0)), Posture::Sitting),
    ] {
        let mut rig = Rig::new(direct(), ms(250));
        if posture == Posture::Sitting {
            rig.accept(Command::Sit);
            rig.settle();
        }
        rig.accept(command);
        rig.intent.interrupt("press").unwrap();
        assert_eq!(rig.settle().pose, posture.pose());
        assert_eq!(rig.intent.posture, posture);
        assert!(!rig.moves());
    }
}

/// From a visible seated pose to a walk, at 50 and at 4 FPS.
fn walk_from_seat(mut prepare: impl FnMut(&mut Rig), posture: Option<PostureDurations>) {
    for blend in [0, 250, 500].map(ms) {
        for delta in [PERIOD, ms(250)] {
            for target in [-90, 90] {
                let mut rig = Rig::new(
                    Capabilities {
                        posture,
                        ..reacts()
                    },
                    blend,
                );
                rig.accept(Command::Sit);
                rig.settle();
                prepare(&mut rig);
                rig.accept(Command::Walk(Point::new(target, 0)));
                let mut stood = rig.intent.posture == Posture::Standing;
                for _ in 0..80 {
                    // A refused frame commits nothing.
                    rig.intent.sample(rig.now + delta, delta).unwrap();
                    assert!(!rig.moves() || !seated(rig.intent.submitted));
                    let shown = rig.frame(delta);
                    stood |= shown.pose == Pose::Idle;
                    assert!(!rig.moves() || !seated(shown), "slides while seated");
                }
                assert!(stood && rig.moves());
                assert_eq!(rig.intent.submitted.pose, Pose::Walk);
            }
        }
    }
}

#[test]
fn a_walk_never_starts_while_a_seated_frame_is_visible() {
    for posture in [sits(false, false), sits(true, false)] {
        walk_from_seat(|_| {}, posture);
        walk_from_seat(
            |rig| {
                rig.accept(Command::Stand);
                rig.frame(PERIOD);
            },
            posture,
        );
        // The last frame of a seated reaction, under a Sitting that has not
        // begun to blend in. That blend leaves no Sitting in the expression.
        // A seated reaction shown alone, and then interrupted.
        walk_from_seat(
            |rig| {
                rig.accept(Command::Pet);
                rig.frame(PERIOD);
                assert_eq!(rig.frame(ms(600)).transition, None);
                assert!(rig.intent.shows_seated);
                rig.intent.interrupt("press").unwrap();
                rig.frame(PERIOD);
            },
            posture,
        );
        for reaction in [Command::Poke, Command::Pet] {
            walk_from_seat(
                |rig| {
                    rig.accept(reaction);
                    while rig.intent.active.is_some() {
                        rig.frame(PERIOD);
                    }
                },
                posture,
            );
        }
    }
}

#[test]
fn what_a_walk_from_a_direct_stand_shows() {
    let seat = |caps, blend| {
        let mut rig = Rig::new(caps, blend);
        rig.accept(Command::Sit);
        rig.settle();
        rig.accept(Command::Walk(Point::new(-90, 0)));
        rig
    };
    // With a blend, one frame that is still all Sitting, then a cut to Walk.
    let mut rig = seat(direct(), ms(250));
    let first = rig.frame(PERIOD);
    assert_eq!(first.pose, Pose::Idle);
    assert_eq!(
        first.transition.unwrap().zero_weight_source(),
        Some(Pose::Sitting)
    );
    let second = rig.frame(PERIOD);
    assert_eq!((second.pose, second.transition), (Pose::Walk, None));

    // Where Sitting to Idle cuts, one frame of Idle, which then blends.
    let mut cut = direct();
    cut.pose_transitions.idle = CUT;
    let mut rig = seat(cut, ms(250));
    let first = rig.frame(PERIOD);
    assert_eq!((first.pose, first.transition), (Pose::Idle, None));
    let second = rig.frame(PERIOD);
    assert_eq!(second.pose, Pose::Walk);
    assert_eq!(
        second.transition.unwrap().zero_weight_source(),
        Some(Pose::Idle)
    );
}

#[test]
fn random_sessions_never_slide_seated_and_full_characters_never_need_the_cut() {
    let mut state = 1u64;
    let mut random = |n: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % n
    };
    let (mut cuts, mut walks) = (0, 0);
    for session in 0..600 {
        let (down, up) = (session & 1 == 0, session & 2 == 0);
        let caps = Capabilities {
            posture: sits(down, up),
            ..reacts()
        };
        let blend = ms([0, 250, 500][random(3) as usize]);
        let mut rig = Rig::new(caps, blend);
        for _ in 0..60 {
            match random(14) {
                0..=2 => drop(rig.admit(Command::Sit)),
                3 | 4 => drop(rig.admit(Command::Stand)),
                5 => drop(rig.admit(Command::Poke)),
                6 => drop(rig.admit(Command::Pet)),
                7 => drop(rig.admit(Command::Stop)),
                8 => rig.intent.interrupt("press").unwrap(),
                n => {
                    let x = if n % 2 == 0 { 90 } else { -90 };
                    let _ = rig.admit(Command::Walk(Point::new(x, 0)));
                }
            }
            for _ in 0..random(6) {
                let shown = rig.frame(ms([20, 20, 60, 250, 700][random(5) as usize]));
                assert!(
                    !rig.moves() || !seated(shown),
                    "session {session}: {shown:?}"
                );
                walks += u32::from(rig.moves());
                if rig.intent.planned.pose == Pose::Walk && rig.intent.shows_seated {
                    assert!(!up, "session {session}: StandUp ends every seated frame");
                    cuts += 1;
                }
            }
        }
    }
    assert!(cuts > 100 && walks > 1000, "{cuts} {walks}");
}

#[test]
fn overlays_play_on_through_direct_changes() {
    let all = ChannelMask(1);
    let mut caps = Capabilities {
        posture: sits(false, false),
        overlay_channels: 1,
        ..reacts()
    };
    for mask in [
        &mut caps.pose_channels.idle,
        &mut caps.pose_channels.walk,
        &mut caps.pose_channels.sitting,
    ] {
        *mask = all;
    }
    let mut rig = Rig::new(caps, ms(250));
    let mut overlays = [None; MAX_OVERLAY_CHANNELS];
    overlays[0] = Some(ResolvedOverlay {
        handle: OverlayHandle(0),
        channel: 0,
        timing: OverlayTiming::Full { duration: ms(600) },
    });
    let answer = ResolvedOverlays {
        rule_id: ReactionRuleId(0),
        cooldown: Duration::ZERO,
        overlays,
    };
    rig.intent
        .express(Command::Pet, ActionOrigin::Popup, &answer, Instant::now())
        .unwrap();
    for (command, posture) in [
        (Command::Sit, Posture::Sitting),
        (Command::Stand, Posture::Standing),
        (Command::Sit, Posture::Sitting),
        (Command::Walk(Point::new(-90, 0)), Posture::Standing),
    ] {
        rig.accept(command);
        let elapsed = rig.frame(PERIOD).overlays[0].expect("overlay").elapsed;
        assert_eq!(rig.intent.posture, posture);
        let next = rig.frame(PERIOD).overlays[0].expect("overlay").elapsed;
        assert_eq!(next, elapsed + PERIOD);
    }
    assert_eq!(rig.frame(ms(700)).overlays[0], None);
}

#[test]
fn idle_only_character() {
    let mut rig = Rig::new(idle_only(), ms(250));
    assert_eq!(rig.intent.menu_items(), [None, None]);
    assert!(!idle_only().strokes());
    let seed = rig.intent.reaction_seed;
    for command in [
        Command::Walk(Point::new(9, 0)),
        Command::Sit,
        Command::Stand,
        Command::Pet,
        Command::Poke,
    ] {
        assert_eq!(
            rig.admit(command),
            AdmitOutcome::Rejected(Rejection::Unsupported)
        );
    }
    assert_eq!(rig.intent.reaction_seed, seed);
    // Turning, falling, hiding and being interrupted are universal.
    rig.accept(Command::Turn(Facing::Right));
    assert_eq!(rig.frame(PERIOD).facing, Facing::Right);
    for reason in ["hidden", "ground fall"] {
        rig.intent.reset_standing(reason).unwrap();
        assert_eq!(rig.frame(PERIOD).pose, Pose::Idle);
    }
    rig.intent.interrupt("press").unwrap();
    assert!(rig.intent.routine_ready());
    assert_eq!(rig.intent.routine_choices(), (true, false));
}

#[test]
fn capabilities_that_contradict_a_missing_ability_are_refused() {
    let valid = |caps: &Capabilities| caps.validate().is_ok();
    assert!(valid(&reacts()) && valid(&idle_only()) && valid(&direct()));
    let standing = Capabilities {
        posture: None,
        idle_cue_sitting: false,
        seated_pet: false,
        ..reacts()
    };
    assert!(valid(&standing));
    for caps in [
        Capabilities {
            idle_cue_sitting: true,
            ..standing.clone()
        },
        Capabilities {
            seated_pet: true,
            ..standing.clone()
        },
        Capabilities {
            stroke_pet: true,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            ..FULL
        },
        Capabilities {
            posture: Some(PostureDurations {
                sit_down: None,
                stand_up: Some(Duration::ZERO),
            }),
            ..FULL
        },
    ] {
        assert!(!valid(&caps), "{caps:?}");
    }
    // The user's multiplier is checked whether or not she walks.
    assert_eq!(idle_only().speed(380, 1.0, PERIOD).unwrap(), None);
    for multiplier in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(idle_only().speed(380, multiplier, PERIOD).is_err());
    }
}

#[test]
fn petting_follows_the_rules_or_else_the_pose() {
    let menu = |caps: Capabilities| Rig::new(caps, Duration::ZERO).intent.menu_items()[0];
    // (reactions, pet pose, standing popup rule, stroke rule)
    for (reactions, pose, popup, stroke) in [
        (false, false, false, false),
        (false, true, false, false),
        (true, false, false, false),
        (true, false, true, false),
        (true, false, false, true),
        (true, true, true, true),
        (true, true, false, false),
    ] {
        let caps = Capabilities {
            pet: pose.then_some(REACTION),
            reactions,
            standing_pet: popup,
            stroke_pet: stroke,
            ..idle_only()
        };
        let expected = if reactions { popup } else { pose };
        assert_eq!(
            menu(caps.clone()),
            expected.then_some(MenuItem::Pet),
            "{caps:?}"
        );
        assert_eq!(caps.strokes(), if reactions { stroke } else { pose });
    }
}

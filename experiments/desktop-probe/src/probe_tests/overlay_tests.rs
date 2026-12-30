//! Host overlay lifecycle: activation identity, release, clears and retries.
use super::*;
use crate::overlay::{OverlayHandle, OverlaySample, OverlayTiming, ResolvedOverlay, MAX_OVERLAYS};

const PERIOD: Duration = Duration::from_millis(20);
/// Faded, eligible everywhere but in the pet performance.
const GAZE: usize = 0;
/// Full, eligible while standing still and while seated.
const EYES: usize = 1;
const BOTH: ChannelMask = ChannelMask(0b11);
const ONLY_GAZE: ChannelMask = ChannelMask(0b01);
const FINITE: Duration = Duration::from_millis(400);
const CAPS: Capabilities = Capabilities {
    held: Vec::new(),
    walk_edges_per_second: Some(0.5),
    posture: Some(PostureDurations {
        sit_down: Some(FINITE),
        stand_up: Some(FINITE),
    }),
    pet: Some(FINITE),
    reactions: true,
    idle_cue_standing: true,
    idle_cue_sitting: true,
    seated_pet: true,
    standing_pet: true,
    stroke_pet: true,
    sustained_pet: false,
    slow_stroke_standing: false,
    slow_stroke_sitting: false,
    transitions: true,
    overlay_channels: 2,
    pose_transitions: crate::direct::PoseTransitions::NONE,
    pose_channels: PoseChannels {
        idle: BOTH,
        walk: ONLY_GAZE,
        sit_down: ONLY_GAZE,
        sitting: BOTH,
        stand_up: ONLY_GAZE,
        pet: ChannelMask::NONE,
    },
    physical: crate::direct::Physical::NONE,
    attention: None,
    regions: 0,
    poke_regions: false,
    pet_regions: false,
};
const LEFT: Command = Command::Walk(Point::new(-90, 0));

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn host() -> Admission {
    Admission {
        origin: Point::new(0, 0),
        bounds: ValidOriginBounds::new(-100, 100, -100, 100),
        ground: false,
        paused: false,
        ready: true,
    }
}

/// 500 ms with a 100 ms fade in and a 200 ms fade out.
fn gaze(handle: u32) -> ResolvedOverlay {
    ResolvedOverlay {
        handle: OverlayHandle(handle),
        channel: GAZE as u8,
        timing: OverlayTiming::Faded {
            duration: ms(500),
            fade_in: ms(100),
            fade_out: ms(200),
        },
    }
}

fn eyes(handle: u32) -> ResolvedOverlay {
    ResolvedOverlay {
        handle: OverlayHandle(handle),
        channel: EYES as u8,
        timing: OverlayTiming::Full { duration: ms(300) },
    }
}

fn resolved(overlays: &[ResolvedOverlay]) -> ResolvedOverlays {
    let mut list = [None; MAX_OVERLAY_CHANNELS];
    for (slot, overlay) in list.iter_mut().zip(overlays) {
        *slot = Some(*overlay);
    }
    ResolvedOverlays {
        rule_id: ReactionRuleId(0),
        cooldown: Duration::ZERO,
        overlays: list,
    }
}

struct Rig {
    intent: Intentional,
    now: Duration,
}

impl Rig {
    fn new() -> Self {
        let mut rig = Self {
            intent: Intentional::new(Some(100.0), PERIOD, CAPS, 0).with_transitions(ms(150)),
            now: Duration::ZERO,
        };
        rig.frame(PERIOD);
        rig
    }

    fn resolve(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        answer: ReactionResolution,
    ) -> Result<AdmitOutcome, HostError> {
        self.intent
            .admit(command, origin, host(), &mut |_: ReactionTrigger,
                                                  _: ReactionContext,
                                                  _: u64,
                                                  _: &dyn Fn(
                ReactionRuleId,
            )
                -> bool| {
                Ok(answer)
            })
    }

    fn start(&mut self, overlays: &[ResolvedOverlay]) -> u64 {
        let answer = ReactionResolution::Overlays(resolved(overlays));
        match self.resolve(Command::Poke, ActionOrigin::Click, answer) {
            Ok(AdmitOutcome::Expressed(id)) => id,
            other => panic!("{other:?}"),
        }
    }

    /// Play a 400 ms reaction that allows `channels`.
    fn react(&mut self, channels: ChannelMask) {
        let outcome = self.resolve(
            Command::Poke,
            ActionOrigin::Click,
            ReactionResolution::Resolved(ResolvedReaction {
                handle: ReactionHandle(1),
                rule_id: None,
                duration: FINITE,
                cooldown: Duration::ZERO,
                channels,
                transitions: Default::default(),
                sustain: None,
            }),
        );
        assert!(matches!(outcome, Ok(AdmitOutcome::Accepted(_))));
    }

    fn admit(&mut self, command: Command) {
        let outcome = self
            .intent
            .admit(command, ActionOrigin::Developer, host(), &mut no_reactions)
            .unwrap();
        assert!(matches!(outcome, AdmitOutcome::Accepted(_)), "{outcome:?}");
    }

    fn peek(&self, delta: Duration) -> Selection {
        self.intent.sample(self.now + delta, delta).unwrap()
    }

    fn give(&mut self, selection: Selection) {
        self.intent
            .returned(selection, self.now, Instant::now())
            .unwrap();
    }

    fn frame(&mut self, delta: Duration) -> Selection {
        let selection = self.peek(delta);
        self.now += delta;
        self.give(selection);
        selection
    }

    fn occupied(&self) -> u8 {
        self.intent.overlays.occupied().0
    }
}

fn elapsed(selection: Selection, channel: usize) -> Option<Duration> {
    selection.overlays[channel].map(|overlay| overlay.elapsed)
}

fn released(selection: Selection) -> Option<Duration> {
    selection.overlays[GAZE].expect("a gaze overlay").released
}

#[test]
fn a_faded_overlay_eases_in_and_out_and_a_release_continues_from_its_strength() {
    let full = OverlayTiming::Full { duration: ms(300) };
    assert_eq!(full.weight(Duration::ZERO, None), 1.0);
    let timing = OverlayTiming::Faded {
        duration: ms(1000),
        fade_in: ms(200),
        fade_out: ms(400),
    };
    for (elapsed, released, expected) in [
        (0, None, 0.0),
        (50, None, 0.15625),
        (100, None, 0.5),
        (200, None, 1.0),
        (600, None, 1.0),
        (700, None, 0.84375),
        (800, None, 0.5),
        (1000, None, 0.0),
        // Released halfway up, it falls from there.
        (100, Some(100), 0.5),
        (300, Some(100), 0.25),
        (500, Some(100), 0.0),
        // A release at the natural one changes nothing.
        (800, Some(600), 0.5),
    ] {
        let weight = timing.weight(ms(elapsed), released.map(ms));
        assert!(
            (weight - expected).abs() < 1e-6,
            "{elapsed} {released:?}: {weight}"
        );
    }
}

#[test]
fn clocks_start_at_the_first_returned_frame_and_channels_free_after_the_end() {
    let mut rig = Rig::new();
    let before = rig.peek(Duration::ZERO);
    let id = rig.start(&[gaze(4), eyes(7)]);
    assert_eq!(rig.occupied(), 0b11);
    // A retained redraw repeats the submitted frame; refused frames wait.
    assert_eq!(rig.peek(Duration::ZERO), before);
    for _ in 0..3 {
        rig.now += ms(250);
        assert_eq!(elapsed(rig.peek(PERIOD), GAZE), Some(Duration::ZERO));
    }
    let first = rig.frame(PERIOD);
    assert_eq!(
        first.overlays[GAZE],
        Some(OverlaySample {
            id,
            handle: OverlayHandle(4),
            elapsed: Duration::ZERO,
            released: None,
        })
    );
    assert_eq!(first.overlays[EYES].unwrap().handle, OverlayHandle(7));
    assert!(first.overlays[2..].iter().all(Option::is_none));
    // Time passes through skipped frames, and only returned ones are kept.
    let next = rig.frame(ms(299));
    assert_eq!(elapsed(next, EYES), Some(ms(299)));
    assert_eq!(rig.peek(Duration::ZERO), next);
    let cut = rig.peek(ms(1));
    assert_eq!(
        (elapsed(cut, EYES), elapsed(cut, GAZE)),
        (None, Some(ms(300)))
    );
    // The channel stays taken until the frame without the overlay returns.
    assert_eq!(rig.occupied(), 0b11);
    rig.frame(ms(1));
    assert_eq!(rig.occupied(), 0b01);
    assert_eq!(elapsed(rig.frame(ms(199)), GAZE), Some(ms(499)));
    assert_eq!(elapsed(rig.frame(ms(1)), GAZE), None);
    assert_eq!(rig.occupied(), 0);
}

#[test]
fn expressing_leaves_every_body_fact_untouched() {
    let mut plain = Rig::new();
    let mut rig = Rig::new();
    for rig in [&mut plain, &mut rig] {
        rig.admit(LEFT);
        rig.frame(PERIOD);
        rig.frame(PERIOD);
    }
    let walk = rig.intent.active.as_ref().unwrap().id;
    rig.start(&[gaze(0)]);
    assert!(rig.intent.walking());
    assert_eq!(rig.intent.active.as_ref().unwrap().id, walk);
    assert_eq!(rig.intent.planned, plain.intent.planned);
    for delta in [20, 60, 100, 5, 300] {
        let (with, without) = (rig.frame(ms(delta)), plain.frame(ms(delta)));
        assert!(with.overlays[GAZE].is_some());
        assert_eq!(
            Selection {
                overlays: OverlaySamples::default(),
                ..with
            },
            without
        );
        assert_eq!(rig.intent.transition, plain.intent.transition);
    }
    assert_eq!(rig.intent.posture, Posture::Standing);
    assert_eq!(rig.intent.pet_terminal(), None);
}

#[test]
fn clear_never_rewrites_the_submitted_frame_and_late_returns_revive_nothing() {
    let mut rig = Rig::new();
    let old = rig.start(&[gaze(0), eyes(1)]);
    rig.frame(PERIOD);
    let shown = rig.frame(ms(40));
    let in_flight = rig.peek(PERIOD);
    rig.intent.clear_overlays();
    assert_eq!(rig.occupied(), 0);
    // The presenter refuses a retained frame that differs from its last one.
    assert_eq!(rig.peek(Duration::ZERO), shown);
    assert_eq!(rig.peek(PERIOD).overlays, OverlaySamples::default());
    // A newer overlay is neither started nor freed by the older frame.
    let new = rig.start(&[gaze(0)]);
    assert!(new > old);
    rig.now += PERIOD;
    rig.give(in_flight);
    assert_eq!(rig.peek(Duration::ZERO), in_flight);
    let waiting = rig.peek(ms(900)).overlays[GAZE].unwrap();
    assert_eq!((waiting.id, waiting.elapsed), (new, Duration::ZERO));
    // Nor by a frame sent before it was admitted.
    rig.now += ms(900);
    rig.give(Selection {
        overlays: OverlaySamples::default(),
        ..in_flight
    });
    assert_eq!(rig.occupied(), 0b01);
    assert_eq!(elapsed(rig.frame(PERIOD), GAZE), Some(Duration::ZERO));
}

#[test]
fn suppression_releases_faded_overlays_once_and_drops_the_rest() {
    // (shown before the performance, expected release)
    for (shown, expected) in [
        (None, None),
        (Some(0), None),
        (Some(40), Some(40)),
        (Some(250), Some(250)),
        (Some(300), Some(300)),
        // Already fading out: exactly the curve that is playing.
        (Some(430), Some(300)),
    ] {
        let mut rig = Rig::new();
        rig.start(&[gaze(0), eyes(1)]);
        if let Some(shown) = shown {
            rig.frame(PERIOD);
            if shown > 0 {
                rig.frame(ms(shown));
            }
        }
        rig.react(ChannelMask::NONE);
        let next = rig.peek(ms(1));
        assert_eq!(elapsed(next, EYES), None, "{shown:?}");
        assert_eq!(rig.occupied(), u8::from(expected.is_some()), "{shown:?}");
        let Some(expected) = expected.map(ms) else {
            assert_eq!(elapsed(next, GAZE), None);
            continue;
        };
        assert_eq!(released(next), Some(expected));
        // Cancelling before its first frame does not take the release back.
        rig.intent.interrupt("press").unwrap();
        assert_eq!(released(rig.peek(ms(1))), Some(expected));
        // Nor does a second refused performance move it.
        rig.frame(ms(10));
        rig.react(ChannelMask::NONE);
        assert_eq!(released(rig.peek(ms(1))), Some(expected));
        let shown = ms(shown.unwrap() + 10);
        let left = expected + ms(200) - shown;
        assert!(rig.peek(left - ms(1)).overlays[GAZE].is_some());
        assert_eq!(rig.frame(left).overlays[GAZE], None);
        assert_eq!(rig.occupied(), 0);
    }
}

#[test]
fn allowed_poses_and_transitions_carry_overlays_and_the_back_view_ends_them() {
    let mut rig = Rig::new();
    rig.start(&[gaze(0), eyes(1)]);
    rig.frame(PERIOD);
    rig.react(BOTH);
    rig.intent.interrupt("menu").unwrap();
    rig.frame(ms(10));
    rig.react(BOTH);
    let blended = rig.frame(ms(40));
    assert!(blended.transition.is_some());
    assert_eq!(elapsed(blended, EYES), Some(ms(50)));
    // Completion back to Idle keeps both; a turn mirrors them with the body.
    rig.intent.interrupt("layout").unwrap();
    rig.frame(PERIOD);
    rig.admit(Command::Turn(Facing::Right));
    let turned = rig.frame(PERIOD);
    assert_eq!((turned.facing, released(turned)), (Facing::Right, None));
    assert_eq!(elapsed(turned, EYES), Some(ms(90)));
    // Walking allows only gaze.
    rig.admit(Command::Walk(Point::new(90, 0)));
    let walking = rig.frame(PERIOD);
    assert_eq!(
        (elapsed(walking, EYES), elapsed(walking, GAZE)),
        (None, Some(ms(110)))
    );
    rig.admit(Command::Walk(Point::new(0, -90)));
    let back = rig.frame(PERIOD);
    assert_eq!(
        (back.view, back.overlays),
        (View::Back, OverlaySamples::default())
    );
    assert_eq!((rig.occupied(), rig.intent.available_channels().0), (0, 0));
    // A physical reset clears too, and Idle offers every channel again.
    rig.intent.reset_standing("drag").unwrap();
    rig.frame(PERIOD);
    rig.start(&[gaze(0)]);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.intent.reset_standing("ground fall").unwrap();
    assert_eq!(rig.frame(PERIOD).overlays, OverlaySamples::default());
    assert_eq!(rig.intent.available_channels(), BOTH);
}

#[test]
fn natural_successors_apply_their_own_mask_after_recording_the_frame() {
    let mut rig = Rig::new();
    rig.admit(Command::Sit);
    rig.frame(PERIOD);
    rig.frame(ms(60));
    let answer = ReactionResolution::Overlays(resolved(&[gaze(0)]));
    // Sitting down is busy, so this overlay is started directly.
    let ReactionResolution::Overlays(overlays) = answer else {
        unreachable!()
    };
    assert_eq!(rig.intent.available_channels(), ONLY_GAZE);
    rig.intent.overlays.start(99, &overlays);
    rig.frame(PERIOD);
    let end = rig.frame(FINITE);
    assert_eq!((end.pose, end.phase), (Pose::SitDown, FINITE));
    let seated = rig.frame(PERIOD);
    assert_eq!((seated.pose, released(seated)), (Pose::Sitting, None));
    assert_eq!(elapsed(seated, GAZE), Some(ms(420)));

    // A completed reaction's successor sees the frame that completed it.
    let mut rig = Rig::new();
    rig.react(ONLY_GAZE);
    rig.frame(PERIOD);
    rig.intent.overlays.start(100, &resolved(&[gaze(0)]));
    rig.intent.capabilities.pose_channels.idle = ChannelMask::NONE;
    rig.frame(ms(150));
    rig.frame(ms(250));
    assert_eq!(released(rig.peek(ms(1))), Some(ms(250)));
}

#[test]
fn busy_channels_refuse_without_cooldown_and_the_mask_reports_them() {
    let mut rig = Rig::new();
    rig.start(&[gaze(0)]);
    let seen = std::cell::Cell::new(None);
    for (command, origin, quiet) in [
        (Command::Poke, ActionOrigin::Click, false),
        (Command::IdleCue, ActionOrigin::Routine, true),
    ] {
        let outcome = rig
            .intent
            .admit(command, origin, host(), &mut |_: ReactionTrigger,
                                                  ctx: ReactionContext,
                                                  _: u64,
                                                  _: &dyn Fn(
                ReactionRuleId,
            )
                -> bool| {
                seen.set(Some(ctx.channels));
                Ok(ReactionResolution::Busy)
            })
            .unwrap();
        assert_eq!(seen.take(), Some(ChannelMask(0b10)));
        if quiet {
            assert!(matches!(outcome, AdmitOutcome::NoOp(_)));
        } else {
            assert_eq!(outcome, AdmitOutcome::Rejected(Rejection::Busy));
        }
    }
    assert!(rig.intent.cooldowns.is_empty() && rig.intent.routine_ready());
}

#[test]
fn strokes_and_routine_cues_account_for_overlays() {
    let mut rig = Rig::new();
    let mut answer = resolved(&[gaze(0)]);
    answer.cooldown = Duration::from_secs(5);
    let cue = rig.resolve(
        Command::IdleCue,
        ActionOrigin::Routine,
        ReactionResolution::Overlays(answer),
    );
    assert!(matches!(cue, Ok(AdmitOutcome::Expressed(_))));
    assert!(rig.intent.take_routine_terminal().is_none() && rig.intent.routine_ready());
    assert_eq!(rig.intent.cooldowns.len(), 1);
    assert_eq!(rig.intent.pet_terminal(), None);
    // Clearing refunds nothing.
    rig.intent.clear_overlays();
    assert_eq!(rig.intent.cooldowns.len(), 1);
    answer.rule_id = ReactionRuleId(1);
    let stroke = rig.resolve(
        Command::Pet,
        ActionOrigin::Stroke,
        ReactionResolution::Overlays(answer),
    );
    assert!(matches!(stroke, Ok(AdmitOutcome::Expressed(_))));
    assert!(rig.intent.pet_terminal().is_some());
}

#[test]
fn invalid_resolutions_change_nothing() {
    let timing = |overlay: ResolvedOverlay, timing| ResolvedOverlay { timing, ..overlay };
    let faded = |duration, fade_in, fade_out| {
        timing(
            gaze(0),
            OverlayTiming::Faded {
                duration,
                fade_in,
                fade_out,
            },
        )
    };
    let full = |duration| timing(eyes(0), OverlayTiming::Full { duration });
    let nano = Duration::from_nanos(1);
    let mut refused = vec![
        resolved(&[]),
        resolved(&[gaze(MAX_OVERLAYS)]),
        resolved(&[gaze(0), gaze(1)]),
        resolved(&[ResolvedOverlay {
            channel: 2,
            ..gaze(0)
        }]),
        resolved(&[ResolvedOverlay {
            channel: 255,
            ..gaze(0)
        }]),
        resolved(&[gaze(0), full(Duration::ZERO)]),
        ResolvedOverlays {
            rule_id: ReactionRuleId(MAX_REACTION_RULES),
            ..resolved(&[gaze(0)])
        },
        ResolvedOverlays {
            rule_id: ReactionRuleId(9),
            ..resolved(&[gaze(0)])
        },
        ResolvedOverlays {
            cooldown: MAX_REACTION_COOLDOWN + nano,
            ..resolved(&[gaze(0)])
        },
    ];
    refused.extend(
        [
            full(ms(2001)),
            full(ms(5) + nano),
            faded(ms(500), ms(49), ms(100)),
            faded(ms(500), ms(100), ms(49)),
            faded(ms(5000), ms(1001), ms(100)),
            faded(ms(5000), ms(100), ms(1001)),
            faded(ms(199), ms(100), ms(100)),
            faded(ms(10_001), ms(100), ms(100)),
            faded(ms(500), ms(100) + nano, ms(100)),
        ]
        .map(|overlay| resolved(&[overlay])),
    );
    let mut rig = Rig::new();
    let now = Instant::now();
    rig.intent
        .cooldowns
        .insert(ReactionRuleId(9), now + Duration::from_secs(60));
    let facts = |rig: &Rig| {
        (
            rig.intent.overlays,
            rig.intent.planned,
            rig.intent.cooldowns.clone(),
            rig.intent.action_id,
        )
    };
    let before = facts(&rig);
    for answer in refused {
        let outcome = rig.resolve(
            Command::Poke,
            ActionOrigin::Click,
            ReactionResolution::Overlays(answer),
        );
        assert!(outcome.is_err(), "{answer:?}");
        assert_eq!(facts(&rig), before);
    }
    // Limits themselves are accepted.
    for overlay in [
        full(ms(1)),
        full(ms(2000)),
        faded(ms(100), ms(50), ms(50)),
        faded(ms(10_000), ms(1000), ms(1000)),
    ] {
        rig.start(&[overlay]);
        rig.intent.clear_overlays();
    }
    // An occupied or disallowed channel, and a performance mask that names an
    // undeclared channel, are presenter faults.
    rig.start(&[gaze(0)]);
    let occupied = facts(&rig);
    let again = ReactionResolution::Overlays(resolved(&[eyes(1), gaze(1)]));
    assert!(rig
        .resolve(Command::Poke, ActionOrigin::Click, again)
        .is_err());
    let wide = ReactionResolution::Resolved(ResolvedReaction {
        handle: ReactionHandle(0),
        rule_id: None,
        duration: FINITE,
        cooldown: Duration::ZERO,
        transitions: Default::default(),
        channels: ChannelMask(0b100),
        sustain: None,
    });
    assert!(rig
        .resolve(Command::Poke, ActionOrigin::Click, wide)
        .is_err());
    assert_eq!(facts(&rig), occupied);
}

#[test]
fn capabilities_bound_channels_and_a_reversed_clock_fails() {
    CAPS.validate().unwrap();
    let masks = PoseChannels {
        stand_up: ChannelMask(0b100),
        ..PoseChannels::NONE
    };
    for invalid in [
        Capabilities {
            overlay_channels: 9,
            ..CAPS
        },
        Capabilities {
            overlay_channels: 1,
            ..CAPS
        },
        Capabilities {
            pose_transitions: crate::direct::PoseTransitions::NONE,
            pose_channels: masks,
            ..CAPS
        },
        Capabilities {
            overlay_channels: 0,
            ..CAPS
        },
        Capabilities {
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            ..CAPS
        },
    ] {
        assert!(invalid.validate().is_err(), "{invalid:?}");
    }
    Capabilities {
        overlay_channels: 8,
        pose_transitions: crate::direct::PoseTransitions::NONE,
        pose_channels: PoseChannels {
            idle: ChannelMask(0xff),
            ..PoseChannels::NONE
        },
        ..CAPS
    }
    .validate()
    .unwrap();

    let mut overlays = Overlays::default();
    overlays.start(1, &resolved(&[gaze(0)]));
    let first = overlays.sample(ms(100)).unwrap();
    overlays.returned(&first, ms(100)).unwrap();
    let before = overlays;
    assert!(overlays.sample(ms(99)).is_err());
    assert!(overlays.returned(&first, ms(99)).is_err());
    assert_eq!(overlays, before);
}

/// Random admissions, clears, retries, late frames and interruptions against
/// the rules a presenter enforces on every positive frame.
#[test]
fn random_sequences_only_emit_frames_the_evaluator_accepts() {
    let mut state = 0x6c61_7965_u64;
    let mut next = |bound: u64| {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % bound
    };
    let (mut frames, mut releases, mut ended) = (0, 0, 0);
    for _ in 0..400 {
        let mut rig = Rig::new();
        let mut retired = std::collections::BTreeSet::new();
        for _ in 0..200 {
            let free = rig.intent.available_channels();
            match next(14) {
                0 | 1 if free.contains(GAZE) => drop(rig.resolve(
                    Command::Poke,
                    ActionOrigin::Click,
                    ReactionResolution::Overlays(resolved(&[gaze(0)])),
                )),
                2 if free.contains(EYES) => drop(rig.resolve(
                    Command::Poke,
                    ActionOrigin::Click,
                    ReactionResolution::Overlays(resolved(&[eyes(1)])),
                )),
                3 => drop(rig.intent.admit(
                    Command::Pet,
                    ActionOrigin::Popup,
                    host(),
                    &mut |_: ReactionTrigger,
                          _: ReactionContext,
                          _: u64,
                          _: &dyn Fn(ReactionRuleId) -> bool| {
                        Ok(ReactionResolution::Resolved(ResolvedReaction {
                            handle: ReactionHandle(1),
                            rule_id: None,
                            duration: FINITE,
                            cooldown: Duration::ZERO,
                            transitions: Default::default(),
                            channels: ChannelMask::NONE,
                            sustain: None,
                        }))
                    },
                )),
                4 => rig.intent.interrupt("press").unwrap(),
                5 => {
                    let command =
                        [LEFT, Command::Stop, Command::Sit, Command::Stand][next(4) as usize];
                    drop(rig.intent.admit(
                        command,
                        ActionOrigin::Developer,
                        host(),
                        &mut no_reactions,
                    ));
                }
                6 if next(6) == 0 => {
                    retired.extend((0..=rig.intent.action_id).rev().take(1));
                    for live in rig.peek(PERIOD).overlays.iter().flatten() {
                        retired.insert(live.id);
                    }
                    rig.intent.clear_overlays();
                }
                _ => {}
            }
            let delta = ms([0, 5, 16, 20, 45, 120, 250][next(7) as usize]);
            let submitted = rig.intent.submitted;
            let sample = rig.peek(delta);
            if delta.is_zero() {
                assert_eq!(sample, submitted);
                continue;
            }
            for overlay in sample.overlays.iter().flatten() {
                assert!(!retired.contains(&overlay.id));
            }
            if let Some(gaze) = sample.overlays[GAZE] {
                match gaze.released {
                    None => {
                        assert!(gaze.elapsed < ms(500));
                        assert!(rig.intent.planned_channels.contains(GAZE));
                    }
                    Some(at) => {
                        releases += 1;
                        assert!(!at.is_zero() && at <= ms(300));
                        assert!(at <= gaze.elapsed && gaze.elapsed < at + ms(200));
                    }
                }
            }
            if let Some(eyes) = sample.overlays[EYES] {
                assert!(eyes.elapsed < ms(300) && eyes.released.is_none());
                assert!(rig.intent.planned_channels.contains(EYES));
            }
            rig.now += delta;
            // One frame in five is refused after time has already passed.
            if next(5) != 0 {
                let before = rig.occupied();
                rig.give(sample);
                ended += u32::from(before & !rig.occupied() != 0);
                frames += 1;
            }
        }
        // Nothing can hold a channel for good.
        for _ in 0..4 {
            rig.frame(ms(600));
        }
        assert_eq!(rig.occupied(), 0);
    }
    assert!(frames > 40_000 && releases > 100 && ended > 1000);
}

#[test]
fn held_cuts_active_layers_and_never_resurrects_them() {
    let mut rig = Rig::new();
    rig.intent.capabilities.held = crate::held::one([[206, 137], [173, 137]]);
    rig.start(&[gaze(1), eyes(2)]);
    let before = rig.frame(PERIOD);
    assert!(before.overlays[GAZE].is_some() && before.overlays[EYES].is_some());
    rig.intent.acquire(crate::held::ONE).unwrap();
    assert_eq!(rig.peek(Duration::ZERO), before);
    let first = rig.frame(PERIOD);
    assert_eq!(first.pose, Pose::Held(crate::held::ONE));
    assert_eq!(first.transition, None);
    assert_eq!(rig.occupied(), 0);
    assert!(first.overlays.iter().all(Option::is_none));
    rig.intent.release_grip().unwrap();
    for _ in 0..15 {
        assert!(rig.frame(PERIOD).overlays.iter().all(Option::is_none));
    }
}
#[test]
fn promotion_cuts_a_running_reaction_even_with_pending_hard_cut() {
    let mut r = Rig::new();
    r.intent.capabilities.held = crate::held::one([[60, 50], [99, 50]]);
    r.react(BOTH);
    assert!(matches!(r.frame(PERIOD).pose, Pose::Reaction(_)));
    r.intent.reset_standing("prior interruption").unwrap();
    r.intent.acquire(crate::held::ONE).unwrap();
    let sel = r.frame(PERIOD);
    assert_eq!(sel.pose, Pose::Held(crate::held::ONE));
    assert_eq!(sel.pin_weight(), Some(1_000_000));
    assert_eq!(sel.transition, None);
}

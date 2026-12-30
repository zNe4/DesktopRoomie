//! Host transition reconstruction: timing, interruption, depth and hard cuts.
use super::*;
use crate::transition::{BlendStage, MAX_TRANSITION_LEAVES, MAX_TRANSITION_STAGES};

const PERIOD: Duration = Duration::from_millis(20);
const CONFIGURED: Duration = Duration::from_millis(150);
/// Longer than `CONFIGURED`, so only reactions shorten a blend below it.
const FINITE: Duration = Duration::from_millis(400);
const CAPS: Capabilities = Capabilities {
    held: Vec::new(),
    walk_edges_per_second: Some(0.5),
    posture: Some(PostureDurations {
        sit_down: Some(FINITE),
        stand_up: Some(FINITE),
    }),
    pet: Some(FINITE),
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
    pose_channels: PoseChannels::NONE,
    physical: crate::direct::Physical::NONE,
    attention: None,
    regions: 0,
    poke_regions: false,
    pet_regions: false,
};
fn react() -> Capabilities {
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
        ..CAPS
    }
}
/// Keeps the default pose's view and facing.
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

/// An intent plus its active pose clock.
struct Rig {
    intent: Intentional,
    now: Duration,
}

impl Rig {
    fn new(capabilities: Capabilities, duration: Duration) -> Self {
        Self {
            intent: Intentional::new(Some(100.0), PERIOD, capabilities, 0)
                .with_transitions(duration),
            now: Duration::ZERO,
        }
    }

    /// Enabled, with one returned Idle frame to blend from.
    fn started(capabilities: Capabilities) -> Self {
        let mut rig = Self::new(capabilities, CONFIGURED);
        assert_eq!(rig.frame(PERIOD).transition, None);
        rig
    }

    /// Advance and commit one positive frame.
    fn frame(&mut self, delta: Duration) -> Selection {
        self.now += delta;
        let selection = self.intent.sample(self.now, delta).unwrap();
        check(selection);
        self.intent
            .returned(selection, self.now, Instant::now())
            .unwrap();
        selection
    }

    /// The next frame without a returned receipt.
    fn peek(&self, delta: Duration) -> Selection {
        let selection = self.intent.sample(self.now + delta, delta).unwrap();
        check(selection);
        selection
    }

    fn try_admit(&mut self, command: Command, origin: ActionOrigin) -> AdmitOutcome {
        self.intent
            .admit(command, origin, host(), &mut no_reactions)
            .unwrap()
    }

    fn admit(&mut self, command: Command, origin: ActionOrigin) {
        let outcome = self.try_admit(command, origin);
        assert!(
            matches!(outcome, AdmitOutcome::Accepted(_)),
            "{command:?}: {outcome:?}"
        );
    }
}

/// Structural invariants of every emitted expression.
fn check(selection: Selection) {
    let Some(expression) = selection.transition else {
        return;
    };
    let count = usize::from(expression.stage_count);
    assert!((1..=MAX_TRANSITION_STAGES).contains(&count));
    for (index, stage) in expression.stages.iter().enumerate() {
        assert_eq!(stage.is_some(), index < count);
        if let Some(stage) = stage {
            assert!(
                stage.elapsed < stage.duration
                    && stage.duration <= crate::transition::MAX_TRANSITION_DURATION
            );
        }
    }
    let top = expression.stages[count - 1].unwrap();
    assert_eq!(
        (top.to.pose, top.to.phase),
        (selection.pose, selection.phase)
    );
}

fn stages(selection: Selection) -> Vec<BlendStage> {
    let expression = selection.transition.expect("a transition");
    expression.stages.into_iter().flatten().collect()
}

fn poses(selection: Selection) -> Vec<Pose> {
    let base = selection.transition.expect("a transition").base.pose;
    std::iter::once(base)
        .chain(stages(selection).iter().map(|stage| stage.to.pose))
        .collect()
}

fn top(selection: Selection) -> BlendStage {
    *stages(selection).last().unwrap()
}

/// A stand-in evaluator with one value per pose: the blended value and the
/// pose supplying discrete state.
fn evaluate(selection: Selection) -> (f64, Pose) {
    let value = |pose: Pose| match pose {
        Pose::Held(_) => 25.0,
        Pose::Idle => 0.0,
        Pose::Walk => 100.0,
        Pose::SitDown => 37.0,
        Pose::Sitting => -50.0,
        Pose::StandUp => 12.0,
        Pose::Pet => 71.0,
        Pose::Airborne => 140.0,
        Pose::Land => -80.0,
        Pose::Reaction(handle) => 200.0 + f64::from(handle.0),
    };
    let Some(expression) = selection.transition else {
        return (value(selection.pose), selection.pose);
    };
    expression.stages.iter().flatten().fold(
        (value(expression.base.pose), expression.base.pose),
        |(blended, discrete), stage| {
            let u = stage.elapsed.as_secs_f64() / stage.duration.as_secs_f64();
            let w = u * u * (3.0 - 2.0 * u);
            (
                blended + (value(stage.to.pose) - blended) * w,
                if stage.uses_to() {
                    stage.to.pose
                } else {
                    discrete
                },
            )
        },
    )
}

#[test]
fn first_committed_frame_has_zero_elapsed_for_any_delta_and_after_refusals() {
    let mut rig = Rig::started(CAPS);
    let origin = rig.now;
    rig.admit(LEFT, ActionOrigin::Developer);
    // Idle has played since pose time zero, so its phase is the pose time.
    // Refused presents advance pose time without charging the blend.
    for refusals in 1..=12_u32 {
        let selection = rig.peek(ms(15) * refusals);
        assert_eq!(poses(selection), [Pose::Idle, Pose::Walk]);
        assert_eq!(top(selection).elapsed, Duration::ZERO);
        assert_eq!(selection.phase, Duration::ZERO);
        // The outgoing pose keeps playing from its last committed phase.
        assert_eq!(
            selection.transition.unwrap().base.phase,
            origin + ms(15) * refusals
        );
    }
    let first = rig.frame(CONFIGURED * 2);
    assert_eq!(top(first).elapsed, Duration::ZERO);
    assert_eq!(top(first).duration, CONFIGURED);
    assert_eq!(evaluate(first).0, 0.0);
    let next = rig.frame(ms(50));
    assert_eq!((top(next).elapsed, next.phase), (ms(50), ms(50)));
    assert_eq!(next.transition.unwrap().base.phase, rig.now);
    // One nanosecond before the end still blends; the end itself does not.
    let last = rig.peek(ms(100) - Duration::from_nanos(1));
    assert!(last.transition.is_some());
    let done = rig.frame(ms(100));
    assert_eq!((done.transition, done.phase), (None, CONFIGURED));
    assert!(rig.intent.transition.is_none());
    assert_eq!(rig.frame(PERIOD).transition, None);
}

#[test]
fn zero_delta_repeats_the_submitted_expression() {
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    let held = rig.frame(PERIOD);
    assert!(held.transition.is_some());
    assert_eq!(rig.peek(Duration::ZERO), held);
    rig.admit(Command::Stop, ActionOrigin::Developer);
    assert_eq!(rig.peek(Duration::ZERO), held);
    assert_ne!(rig.peek(PERIOD), held);
}

#[test]
fn reversed_pose_clock_is_an_error() {
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    assert!(rig.intent.sample(PERIOD / 2, PERIOD).is_err());
}

#[test]
fn short_reaction_bounds_its_own_blend_and_keeps_one_resolution() {
    let handle = ReactionHandle(9);
    let duration = ms(80);
    let calls = std::cell::Cell::new(0);
    let mut rig = Rig::started(react());
    rig.intent
        .admit(
            Command::Poke,
            ActionOrigin::Click,
            host(),
            &mut |_: ReactionTrigger,
                  _: ReactionContext,
                  _: u64,
                  _: &dyn Fn(ReactionRuleId) -> bool| {
                calls.set(calls.get() + 1);
                Ok(ReactionResolution::Resolved(ResolvedReaction {
                    handle,
                    rule_id: None,
                    duration,
                    cooldown: Duration::ZERO,
                    transitions: Default::default(),
                    channels: ChannelMask::NONE,
                    sustain: None,
                }))
            },
        )
        .unwrap();
    let first = rig.frame(PERIOD);
    assert_eq!(poses(first), [Pose::Idle, Pose::Reaction(handle)]);
    assert_eq!(top(first).duration, duration);
    assert!(rig.frame(ms(40)).transition.is_some());
    let end = rig.frame(ms(40));
    assert_eq!((end.phase, end.transition), (duration, None));
    // Its completion blends out of the exact performance, held at its end
    // although the action that declared the duration has retired.
    let out = rig.frame(PERIOD);
    assert!(rig.intent.active.is_none());
    assert_eq!(poses(out), [Pose::Reaction(handle), Pose::Idle]);
    assert_eq!(out.transition.unwrap().base.phase, duration);
    assert_eq!(top(out).duration, CONFIGURED);
    assert_eq!(calls.get(), 1);
}

#[test]
fn interrupted_reaction_clamps_its_live_phase_to_the_resolved_duration() {
    let handle = ReactionHandle(3);
    let mut rig = Rig::started(react());
    rig.intent
        .admit(
            Command::IdleCue,
            ActionOrigin::Routine,
            host(),
            &mut |_: ReactionTrigger,
                  _: ReactionContext,
                  _: u64,
                  _: &dyn Fn(ReactionRuleId) -> bool| {
                Ok(ReactionResolution::Resolved(ResolvedReaction {
                    handle,
                    rule_id: None,
                    duration: ms(200),
                    cooldown: Duration::ZERO,
                    transitions: Default::default(),
                    channels: ChannelMask::NONE,
                    sustain: None,
                }))
            },
        )
        .unwrap();
    rig.frame(PERIOD);
    rig.frame(ms(160));
    rig.intent.interrupt("press").unwrap();
    assert_eq!(rig.peek(ms(30)).transition.unwrap().base.phase, ms(190));
    assert_eq!(rig.peek(ms(90)).transition.unwrap().base.phase, ms(200));
}

#[test]
fn uncommitted_targets_are_discarded_without_consuming_depth() {
    let mut rig = Rig::started(CAPS);
    rig.admit(Command::Pet, ActionOrigin::Developer);
    rig.intent.interrupt("press").unwrap();
    rig.admit(Command::Sit, ActionOrigin::Popup);
    assert_eq!(poses(rig.frame(PERIOD)), [Pose::Idle, Pose::SitDown]);
}

#[test]
fn seated_walk_drops_the_zero_elapsed_idle_and_keeps_reserve_depth() {
    let mut rig = Rig::started(CAPS);
    rig.admit(Command::Sit, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(FINITE);
    assert_eq!(rig.frame(PERIOD).pose, Pose::Sitting);
    rig.frame(CONFIGURED);
    rig.admit(LEFT, ActionOrigin::Developer);
    assert_eq!(poses(rig.frame(PERIOD)), [Pose::Sitting, Pose::StandUp]);
    let end = rig.frame(FINITE);
    assert_eq!((end.pose, end.transition), (Pose::StandUp, None));
    assert_eq!(poses(rig.frame(PERIOD)), [Pose::StandUp, Pose::Idle]);
    let gait = rig.frame(PERIOD);
    assert_eq!(poses(gait), [Pose::StandUp, Pose::Walk]);
    assert_eq!(gait.transition.unwrap().base.phase, FINITE);
    rig.frame(PERIOD);
    rig.intent.interrupt("press").unwrap();
    assert_eq!(
        poses(rig.frame(PERIOD)),
        [Pose::StandUp, Pose::Walk, Pose::Idle]
    );
}

#[test]
fn reachable_interruption_paths_fit_four_leaves() {
    // A: Walk, manual Sit, lifecycle interruption.
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.admit(Command::Sit, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.intent.interrupt("layer changed").unwrap();
    assert_eq!(
        poses(rig.frame(PERIOD)),
        [Pose::Idle, Pose::Walk, Pose::SitDown, Pose::Idle]
    );
    // C: Walk, Stop, immediate Pet.
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.admit(Command::Stop, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.admit(Command::Pet, ActionOrigin::Developer);
    assert_eq!(
        poses(rig.frame(PERIOD)),
        [Pose::Idle, Pose::Walk, Pose::Idle, Pose::Pet]
    );
}

#[test]
fn routine_cue_path_fits_four_leaves() {
    // B: IdleCue, manual Poke, lifecycle interruption.
    let mut rig = Rig::started(react());
    for (command, origin, handle) in [
        (Command::IdleCue, ActionOrigin::Routine, 1),
        (Command::Poke, ActionOrigin::Click, 2),
    ] {
        rig.intent
            .admit(command, origin, host(), &mut |_: ReactionTrigger,
                                                  _: ReactionContext,
                                                  _: u64,
                                                  _: &dyn Fn(
                ReactionRuleId,
            )
                -> bool| {
                Ok(ReactionResolution::Resolved(ResolvedReaction {
                    handle: ReactionHandle(handle),
                    rule_id: None,
                    duration: FINITE,
                    cooldown: Duration::ZERO,
                    transitions: Default::default(),
                    channels: ChannelMask::NONE,
                    sustain: None,
                }))
            })
            .unwrap();
        rig.frame(PERIOD);
        rig.frame(PERIOD);
    }
    rig.intent.interrupt("layer changed").unwrap();
    assert_eq!(
        poses(rig.frame(PERIOD)),
        [
            Pose::Idle,
            Pose::Reaction(ReactionHandle(1)),
            Pose::Reaction(ReactionHandle(2)),
            Pose::Idle
        ]
    );
}

#[test]
fn fifth_leaf_collapses_only_the_deepest_pair_then_converges() {
    // The first stage is frozen before, then after, its midpoint.
    for (held, survivor) in [(ms(74), Pose::Idle), (ms(75), Pose::Walk)] {
        let mut rig = Rig::started(CAPS);
        rig.admit(LEFT, ActionOrigin::Developer);
        rig.frame(PERIOD);
        rig.frame(held);
        rig.admit(Command::Stop, ActionOrigin::Developer);
        rig.frame(PERIOD);
        rig.frame(ms(100));
        rig.admit(Command::Pet, ActionOrigin::Developer);
        rig.frame(PERIOD);
        let full = rig.frame(ms(30));
        assert_eq!(poses(full).len(), MAX_TRANSITION_LEAVES);
        rig.intent.interrupt("layer changed").unwrap();
        let saturated = rig.frame(PERIOD);
        assert_eq!(
            poses(saturated),
            [survivor, Pose::Idle, Pose::Pet, Pose::Idle]
        );
        // The two newer stages shift left unchanged.
        assert_eq!(stages(saturated)[..2], stages(full)[1..]);
        assert_eq!(evaluate(saturated).1, evaluate(full).1);
        assert!(rig.frame(ms(149)).transition.is_some());
        let done = rig.frame(ms(1));
        assert_eq!((done.pose, done.transition), (Pose::Idle, None));
    }
}

#[test]
fn reselecting_the_same_pose_blends_but_an_unchanged_walk_does_not() {
    let mut rig = Rig::started(CAPS);
    rig.frame(ms(1300));
    rig.admit(Command::Pet, ActionOrigin::Developer);
    rig.intent.interrupt("press").unwrap();
    let idle = rig.frame(PERIOD);
    assert_eq!(poses(idle), [Pose::Idle, Pose::Idle]);
    assert_eq!(idle.phase, Duration::ZERO);
    assert_eq!(idle.transition.unwrap().base.phase, ms(1340));

    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    let before = rig.frame(CONFIGURED);
    assert_eq!(before.transition, None);
    rig.admit(Command::Walk(Point::new(-40, 0)), ActionOrigin::Developer);
    let after = rig.frame(PERIOD);
    assert_eq!((after.id, after.transition), (before.id, None));
    assert_eq!(after.phase, before.phase + PERIOD);
}

#[test]
fn startup_view_facing_and_physical_resets_are_hard_cuts() {
    // Nothing has been committed yet.
    let mut rig = Rig::new(CAPS, CONFIGURED);
    rig.admit(LEFT, ActionOrigin::Developer);
    assert_eq!(rig.frame(PERIOD).transition, None);

    let mut rig = Rig::started(CAPS);
    rig.admit(Command::Turn(Facing::Right), ActionOrigin::Developer);
    let turned = rig.frame(PERIOD);
    assert_eq!((turned.facing, turned.transition), (Facing::Right, None));

    let mut rig = Rig::started(CAPS);
    rig.admit(Command::Walk(Point::new(0, -90)), ActionOrigin::Developer);
    let back = rig.frame(PERIOD);
    assert_eq!((back.view, back.transition), (View::Back, None));
    rig.admit(Command::Stop, ActionOrigin::Developer);
    assert_eq!(rig.frame(PERIOD).transition, None);

    for reason in ["drag started", "drag released", "ground fall"] {
        let mut rig = Rig::started(CAPS);
        rig.admit(LEFT, ActionOrigin::Developer);
        rig.frame(PERIOD);
        rig.frame(PERIOD);
        rig.intent.reset_standing(reason).unwrap();
        let reset = rig.frame(PERIOD);
        assert_eq!((reset.pose, reset.transition), (Pose::Idle, None));
        // Depth restarts from the reset pose.
        rig.admit(LEFT, ActionOrigin::Developer);
        assert_eq!(poses(rig.frame(PERIOD)), [Pose::Idle, Pose::Walk]);
    }
}

#[test]
fn pending_reset_keeps_later_selections_cut_until_one_commits() {
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.intent.reset_standing("drag released").unwrap();
    // Walk is refused while the reset is pending; popup Sit is admitted.
    assert_eq!(
        rig.try_admit(LEFT, ActionOrigin::Developer),
        AdmitOutcome::Rejected(Rejection::Busy)
    );
    rig.admit(Command::Sit, ActionOrigin::Popup);
    for refusals in 1..4 {
        let pending = rig.peek(PERIOD * refusals);
        assert_eq!((pending.pose, pending.transition), (Pose::SitDown, None));
    }
    // A held zero-delta frame commits nothing and does not release the cut.
    rig.peek(Duration::ZERO);
    assert_eq!(rig.frame(PERIOD).transition, None);
    rig.intent.interrupt("layer changed").unwrap();
    assert_eq!(poses(rig.frame(PERIOD)), [Pose::SitDown, Pose::Idle]);
}

#[test]
fn drag_cuts_a_restoration_already_pending_from_the_same_press() {
    let mut rig = Rig::started(CAPS);
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    rig.frame(PERIOD);
    rig.intent.interrupt("body press").unwrap();
    let restoring = rig.peek(PERIOD);
    assert_eq!(poses(restoring), [Pose::Idle, Pose::Walk, Pose::Idle]);
    // No frame commits between press and drag, so the selection is reused.
    rig.intent.reset_standing("drag started").unwrap();
    let dragged = rig.frame(PERIOD);
    assert_eq!(dragged.id, restoring.id);
    assert_eq!((dragged.pose, dragged.transition), (Pose::Idle, None));
}

/// The exact frames of one scripted chain. An offline preview that mirrors this
/// reconstruction pins the same numbers, so both sides must change together.
#[test]
fn scripted_chain_has_exact_stages() {
    let leaf = |pose, phase| PoseLeaf {
        pose,
        phase: ms(phase),
    };
    let stage = |pose, elapsed| {
        Some(BlendStage {
            to: leaf(pose, elapsed),
            elapsed: ms(elapsed),
            duration: CONFIGURED,
        })
    };
    let mut rig = Rig::started(CAPS);
    // Walk 80 ms, Idle 30 ms, SitDown 40 ms, Idle 50 ms, all 150 ms blends.
    rig.admit(LEFT, ActionOrigin::Developer);
    rig.frame(PERIOD);
    let mut frames = vec![rig.frame(ms(80))];
    rig.admit(Command::Stop, ActionOrigin::Developer);
    rig.frame(PERIOD);
    frames.push(rig.frame(ms(30)));
    rig.admit(Command::Sit, ActionOrigin::Developer);
    rig.frame(PERIOD);
    frames.push(rig.frame(ms(40)));
    rig.intent.interrupt("layer changed").unwrap();
    rig.frame(PERIOD);
    frames.push(rig.frame(ms(50)));
    let (walk, idle) = (stage(Pose::Walk, 80), stage(Pose::Idle, 30));
    let (sit, last) = (stage(Pose::SitDown, 40), stage(Pose::Idle, 50));
    for (frame, (base, stages, stage_count)) in frames.into_iter().zip([
        (leaf(Pose::Idle, 120), [walk, None, None], 1),
        (leaf(Pose::Idle, 120), [walk, idle, None], 2),
        (leaf(Pose::Idle, 120), [walk, idle, sit], 3),
        (leaf(Pose::Walk, 80), [idle, sit, last], 3),
    ]) {
        assert_eq!(
            frame.transition,
            Some(TransitionExpr {
                base,
                stages,
                stage_count
            })
        );
    }
}

/// Deterministic command soup. Enabling transitions must not change any
/// semantic outcome, every blend must start exactly where the last committed
/// frame ended unless the depth bound was exceeded, and discrete state must be
/// continuous even then.
#[test]
fn transitions_never_change_semantics_and_start_from_the_committed_pose() {
    let next_value = |state: &mut u64, bound: u64| {
        *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % bound
    };
    let unsupported = Capabilities {
        transitions: false,
        ..CAPS
    };
    let mut declaration_seed = 0xd13_u64;
    let mut setting = || PerformanceTransitions {
        entry_ms: [None, Some(0), Some(1), Some(80), Some(250), Some(500)]
            [next_value(&mut declaration_seed, 6) as usize],
        exit_ms: [None, Some(0), Some(1), Some(80), Some(250), Some(500)]
            [next_value(&mut declaration_seed, 6) as usize],
    };
    let mut authored = Rig::new(
        Capabilities {
            pose_transitions: PoseTransitions {
                idle: setting(),
                walk: setting(),
                sit_down: setting(),
                sitting: setting(),
                stand_up: setting(),
                pet: setting(),
            },
            ..CAPS
        },
        CONFIGURED,
    );
    let mut state = 0x5eed_u64;
    let mut next = |bound| next_value(&mut state, bound);
    let mut on = Rig::new(CAPS, CONFIGURED);
    let mut controls = [
        Rig::new(CAPS, Duration::ZERO),
        Rig::new(unsupported, CONFIGURED),
    ];
    let (mut starts, mut saturated) = (0, 0);
    let mut last = Selection::default();
    for _ in 0..20_000 {
        let (command, origin) = match next(16) {
            0 => (Some(LEFT), ActionOrigin::Developer),
            1 => (Some(LEFT), ActionOrigin::Routine),
            2 => (
                Some(Command::Walk(Point::new(90, 0))),
                ActionOrigin::Developer,
            ),
            3 | 4 => (Some(Command::Stop), ActionOrigin::Developer),
            5 => (Some(Command::Sit), ActionOrigin::Popup),
            6 => (Some(Command::Stand), ActionOrigin::Popup),
            7 | 8 => (Some(Command::Pet), ActionOrigin::Popup),
            9 => (Some(Command::Turn(Facing::Left)), ActionOrigin::Developer),
            _ => (None, ActionOrigin::Developer),
        };
        let event = next(24);
        let delta = ms([0, 5, 20, 20, 30, 60, 130, 450][next(8) as usize]);
        let refused = next(6) == 0;
        let step = |rig: &mut Rig| {
            let outcome = command.map(|command| rig.try_admit(command, origin));
            match event {
                0 | 1 => rig.intent.interrupt("layer changed").unwrap(),
                2 => rig.intent.reset_standing("drag started").unwrap(),
                _ => {}
            }
            let reset = rig.intent.pending_hard_cut;
            rig.intent.take_routine_terminal();
            let selection = if refused || delta.is_zero() {
                let held = rig.peek(delta);
                rig.now += delta;
                held
            } else {
                rig.frame(delta)
            };
            (outcome, selection, reset)
        };
        let (outcome, selection, reset) = step(&mut on);
        let (declared_outcome, declared, declared_reset) = step(&mut authored);
        assert_eq!((declared_outcome, declared_reset), (outcome, reset));
        assert_eq!(
            Selection {
                transition: None,
                ..declared
            },
            Selection {
                transition: None,
                ..selection
            }
        );
        assert_eq!(
            (authored.intent.posture, authored.intent.restoring),
            (on.intent.posture, on.intent.restoring)
        );
        assert_eq!(authored.intent.cooldowns, on.intent.cooldowns);

        for control in &mut controls {
            let (other_outcome, other, _) = step(control);
            assert_eq!(other.transition, None);
            assert_eq!(other_outcome, outcome);
            assert_eq!(
                other,
                Selection {
                    transition: None,
                    ..selection
                }
            );
            assert_eq!(control.intent.posture, on.intent.posture);
            assert_eq!(control.intent.restoring, on.intent.restoring);
            assert_eq!(
                control.intent.active.as_ref().map(|active| active.id),
                on.intent.active.as_ref().map(|active| active.id)
            );
        }
        if reset && !delta.is_zero() {
            assert_eq!(selection.transition, None);
        }
        if let Some(stage) = selection.transition.map(|_| top(selection)) {
            if stage.elapsed.is_zero() && selection.id != last.id {
                starts += 1;
                let ((before, kept), (after, discrete)) = (evaluate(last), evaluate(selection));
                assert_eq!(kept, discrete);
                let full = last.transition.is_some_and(|expression| {
                    usize::from(expression.stage_count) == MAX_TRANSITION_STAGES
                        && !top(last).elapsed.is_zero()
                });
                saturated += usize::from(full);
                assert!(full || (before - after).abs() < 1e-9);
            }
        }
        if !refused && !delta.is_zero() {
            last = selection;
        }
    }
    assert!(starts > 500 && saturated > 10, "{starts} {saturated}");
}

#[test]
fn held_cuts_on_first_positive_return_and_blends_only_on_release() {
    for duration in [0, 150, 250, 500] {
        for view in [View::Front, View::Back] {
            for facing in [Facing::Left, Facing::Right] {
                for pose in [
                    Pose::Idle,
                    Pose::Walk,
                    Pose::Pet,
                    Pose::Sitting,
                    Pose::SitDown,
                    Pose::StandUp,
                ] {
                    let pins = [[206, 137], [173, 137]];
                    let mut r = Rig::new(
                        Capabilities {
                            held: crate::held::one(pins),
                            ..CAPS
                        },
                        ms(duration),
                    );
                    r.intent
                        .replay_source(Selection {
                            pose,
                            view,
                            facing,
                            phase: ms(277),
                            ..Default::default()
                        })
                        .unwrap();
                    let before = r.peek(Duration::ZERO);
                    assert_eq!(
                        r.intent.acquire(crate::held::ONE).unwrap(),
                        pins[usize::from(facing == Facing::Right)]
                    );
                    assert_eq!(r.peek(Duration::ZERO), before);
                    let candidate = r.peek(PERIOD);
                    assert_eq!(candidate.pose, Pose::Held(crate::held::ONE));
                    assert_eq!(candidate.facing, facing);
                    assert_eq!(candidate.view, View::Front);
                    assert_eq!(candidate.transition, None);
                    assert_eq!(candidate.pin_weight(), Some(1000000));
                    assert!(!r.intent.attached());
                    assert_eq!(r.frame(PERIOD), candidate);
                    assert!(r.intent.attached());
                    r.intent.release_grip().unwrap();
                    let first = r.frame(PERIOD);
                    assert!(first.transition.is_some());
                    assert_eq!(first.pin_weight(), Some(1000000));
                    assert_eq!(r.frame(ms(125)).pin_weight(), Some(250000));
                    r.intent.acquire(crate::held::ONE).unwrap();
                    assert!(!r.intent.attached());
                    let re = r.frame(PERIOD);
                    assert_eq!(re.pin_weight(), Some(1000000));
                    assert_eq!(re.pose, Pose::Held(crate::held::ONE));
                    assert_eq!(re.transition, None);
                    r.intent.release_grip().unwrap();
                    r.frame(PERIOD);
                    assert!(r.frame(ms(249)).transition.is_some());
                    let done = r.frame(ms(1));
                    assert_eq!(done.pin_weight(), None);
                    assert_eq!(done.transition, None);
                }
            }
        }
    }
    let mut none = Rig::started(CAPS).intent;
    assert_eq!(crate::brain::Brain::default().carry(none.carries()), None);
    assert!(none.acquire(crate::held::ONE).is_err());
}

#[test]
fn early_release_uses_press_offset_and_never_commits_held() {
    let caps = Capabilities {
        held: crate::held::one([[206, 137], [173, 137]]),
        ..CAPS
    };
    let mut replay = crate::held::Replay::new(
        caps,
        Selection::default(),
        380,
        [0, 0, 1800, 900],
        [300, 200],
        true,
    )
    .unwrap();
    replay.input(ms(1), "press", [320, 230]).unwrap();
    replay.input(ms(5), "grab", [335, 250]).unwrap();
    replay.input(ms(7), "release", [360, 275]).unwrap();
    let (sel, origin) = replay.frame(ms(250)).unwrap();
    assert_eq!(origin, [340, 245]);
    assert_eq!(sel.pose, Pose::Idle);
    assert_eq!(sel.pin_weight(), None);
}

#[test]
fn absent_grip_retains_ordinary_drag_offset_and_release() {
    for edge in [8, 378, 382, 1024] {
        let mut r = crate::ProbeRuntime::test_input_enabled();
        r.intent = Some(Rig::started(CAPS).intent);
        let b = ValidOriginBounds::new(0, 1600 - edge, 0, 1080 - edge);
        let p = Point::new(22, 24);
        let origin = Point::new(20, 20);
        r.interaction
            .handle_left_press_on_body(p, true, 100, origin);
        r.interaction.on_grab_acquired();
        let pointer = Point::new(200, 60);
        assert!(
            matches!(r.interaction.handle_motion(pointer,110,&b),crate::HostAction::MoveWindow{target} if target==Point::new(198,56))
        );
        assert!(!r.grip_motion(pointer, b, true).unwrap());
        let p = Point::new(1599, 1079);
        let action = r.interaction.handle_left_release_on_body(p, false, 120, &b);
        let crate::HostAction::ReleaseGrabAndMoveWindow { target, .. } = action else {
            panic!("missing release")
        };
        assert_eq!(
            r.release_target(p, target).unwrap(),
            Point::new(1600 - edge, 1080 - edge)
        );
        assert!(!r.carry.active());
    }
}

#[test]
fn authored_duration_matrix_obeys_precedence_and_finite_length() {
    let settings = [None, Some(0), Some(1), Some(80), Some(250), Some(500)];
    for exit_ms in settings {
        for entry_ms in settings {
            for global in [0, 150, 250, 500] {
                for finite in [40, 600] {
                    let caps = Capabilities {
                        pet: Some(ms(finite)),
                        pose_transitions: PoseTransitions {
                            idle: PerformanceTransitions {
                                entry_ms: None,
                                exit_ms,
                            },
                            pet: PerformanceTransitions {
                                entry_ms,
                                exit_ms: None,
                            },
                            ..PoseTransitions::NONE
                        },
                        ..CAPS
                    };
                    caps.validate().unwrap();
                    let mut rig = Rig::new(caps, ms(global));
                    rig.frame(PERIOD);
                    rig.admit(Command::Pet, ActionOrigin::Popup);
                    let frame = rig.frame(PERIOD);
                    let expected = if global == 0 || exit_ms == Some(0) || entry_ms == Some(0) {
                        0
                    } else {
                        match (exit_ms, entry_ms) {
                            (Some(exit), Some(entry)) => u64::from(exit.min(entry)),
                            (Some(only), None) | (None, Some(only)) => u64::from(only),
                            (None, None) => global,
                        }
                        .min(finite)
                    };
                    if expected == 0 {
                        assert_eq!((frame.pose, frame.transition), (Pose::Pet, None));
                    } else {
                        assert_eq!(top(frame).duration, ms(expected));
                        assert_eq!(top(frame).elapsed, Duration::ZERO);
                        assert_eq!(rig.frame(ms(expected)).transition, None);
                    }
                }
            }
        }
    }
}

#[test]
fn transit_idle_exit_only_applies_after_a_visible_idle_frame() {
    for (stand_exit, idle_entry, idle_exit, walk_entry, displayed_idle, expected) in [
        (None, None, Some(0), None, false, Some(250)),
        (None, Some(0), None, None, true, Some(250)),
        (Some(0), None, None, None, true, Some(250)),
        (Some(400), Some(0), Some(40), None, true, Some(40)),
        (None, None, Some(0), Some(0), false, None),
    ] {
        let caps = Capabilities {
            pose_transitions: PoseTransitions {
                idle: PerformanceTransitions {
                    entry_ms: idle_entry,
                    exit_ms: idle_exit,
                },
                stand_up: PerformanceTransitions {
                    entry_ms: None,
                    exit_ms: stand_exit,
                },
                walk: PerformanceTransitions {
                    entry_ms: walk_entry,
                    exit_ms: None,
                },
                ..PoseTransitions::NONE
            },
            ..CAPS
        };
        let mut rig = Rig::new(caps, ms(250));
        rig.frame(PERIOD);
        rig.admit(Command::Sit, ActionOrigin::Popup);
        rig.frame(PERIOD);
        rig.frame(FINITE);
        rig.frame(PERIOD);
        rig.frame(FINITE);
        rig.admit(LEFT, ActionOrigin::Developer);
        rig.frame(PERIOD);
        rig.frame(FINITE);
        let idle = rig.frame(PERIOD);
        assert_eq!(idle.pose, Pose::Idle);
        assert_eq!(idle.transition.is_none(), displayed_idle);
        let walk = rig.frame(PERIOD);
        assert_eq!(walk.pose, Pose::Walk);
        assert_eq!(
            walk.transition.map(|_| top(walk).duration),
            expected.map(ms)
        );
        if expected.is_some() {
            assert_eq!(
                walk.transition.unwrap().base.pose,
                if displayed_idle {
                    Pose::Idle
                } else {
                    Pose::StandUp
                }
            );
        }
    }
}

#[test]
fn host_rejects_out_of_range_durations_on_both_routes() {
    for transitions in [
        PerformanceTransitions {
            entry_ms: Some(501),
            exit_ms: None,
        },
        PerformanceTransitions {
            entry_ms: None,
            exit_ms: Some(u16::MAX),
        },
    ] {
        assert!(Capabilities {
            pose_transitions: PoseTransitions {
                idle: transitions,
                ..PoseTransitions::NONE
            },
            ..CAPS
        }
        .validate()
        .is_err());
        let mut rig = Rig::started(react());
        let result = rig.intent.admit(
            Command::Poke,
            ActionOrigin::Click,
            host(),
            &mut |_, _, _, _| {
                Ok(ReactionResolution::Resolved(ResolvedReaction {
                    handle: ReactionHandle(1),
                    rule_id: None,
                    duration: FINITE,
                    cooldown: Duration::ZERO,
                    channels: ChannelMask::NONE,
                    transitions,
                    sustain: None,
                }))
            },
        );
        assert!(result.is_err());
        assert_eq!(rig.frame(PERIOD).pose, Pose::Idle);
    }
}

#[test]
fn authored_short_blends_keep_the_first_outgoing_frame_at_each_rate() {
    for hz in [4, 15, 30, 60, 144] {
        let period = Duration::from_secs(1) / hz;
        for entry in [0, 1, period.as_millis() as u16, 80, 250] {
            let caps = Capabilities {
                pose_transitions: PoseTransitions {
                    pet: PerformanceTransitions {
                        entry_ms: Some(entry),
                        exit_ms: None,
                    },
                    ..PoseTransitions::NONE
                },
                ..CAPS
            };
            let mut rig = Rig::new(caps, ms(1));
            rig.frame(period);
            rig.admit(Command::Pet, ActionOrigin::Popup);
            let first = rig.frame(period);
            if entry == 0 {
                assert!(first.transition.is_none());
                continue;
            }
            assert_eq!(
                (top(first).elapsed, top(first).duration),
                (Duration::ZERO, ms(entry.into()))
            );
            let frames = (ms(entry.into()).as_nanos().div_ceil(period.as_nanos())) as usize;
            for n in 1..=frames {
                let sample = rig.frame(period);
                assert_eq!(
                    sample.transition.is_some(),
                    n < frames,
                    "{hz} Hz, {entry} ms, frame {n}"
                );
            }
        }
    }
}

#[test]
fn a_stage_eases_from_exactly_zero_to_exactly_one() {
    let weight = |elapsed, duration| {
        BlendStage {
            to: PoseLeaf {
                pose: Pose::Idle,
                phase: Duration::ZERO,
            },
            elapsed: Duration::from_millis(elapsed),
            duration: Duration::from_millis(duration),
        }
        .weight()
    };
    let expected = [0.0, 0.15625, 0.5, 0.84375, 1.0, 1.0];
    assert_eq!(
        [0, 50, 100, 150, 200, 250].map(|ms| weight(ms, 200)),
        expected
    );
    assert_eq!(weight(0, 0), 1.0);
}

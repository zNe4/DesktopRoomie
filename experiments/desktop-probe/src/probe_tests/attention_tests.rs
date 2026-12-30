use super::*;
use crate::direct::{
    HeldHandle, OverlayHandle, OverlayTiming, PerformanceTransitions, PoseTransitions,
    PostureDurations, ReactionCandidates, ReactionHandle, ResolvedOverlay, ResolvedOverlays,
    ResolvedReaction, MAX_OVERLAY_CHANNELS,
};
use crate::overlay::{ChannelMask, PoseChannels};

const EDGE: u32 = 380;
const FULL: u32 = ATTENTION_UNIT;

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn attention() -> AttentionCapabilities {
    AttentionCapabilities {
        engage_radius_edges: 2.5,
        disengage_radius_edges: 3.0,
        response_radius_edges: 0.8,
        engage_delay_ms: 150,
        engage_fade_ms: 300,
        disengage_fade_ms: 600,
        still_timeout_ms: 2500,
        motion_threshold_edges: 0.02,
        fatigue: None,
        eyes: Some(AttentionChannelConfig {
            intensity: FULL,
            smooth_ms: 90,
        }),
        head: Some(AttentionChannelConfig {
            intensity: 800_000,
            smooth_ms: 260,
        }),
        poses: AttentionPoses {
            idle: Some(PoseAttention {
                origin: [500_000, 500_000],
                eyes_scale: FULL,
                head_scale: FULL,
            }),
            sitting: Some(PoseAttention {
                origin: [600_000, 550_000],
                eyes_scale: 500_000,
                head_scale: 0,
            }),
        },
    }
}

fn caps(attention: AttentionCapabilities) -> Capabilities {
    Capabilities {
        held: crate::held::one([[190, 40], [189, 40]]),
        walk_edges_per_second: Some(0.5),
        posture: Some(PostureDurations {
            sit_down: None,
            stand_up: None,
        }),
        pet: Some(ms(1000)),
        transitions: true,
        attention: Some(attention),
        ..Capabilities::IDLE
    }
}

/// A replay with its clock and a cursor that can keep moving.
struct Rig {
    r: AttentionReplay,
    t: u64,
    step: u64,
    at: [i32; 2],
    /// Moves the cursor by this much back and forth on every frame.
    wiggle: i32,
}

impl Rig {
    fn with(caps: Capabilities, source: Pose, step: u64) -> Self {
        let source = Selection {
            pose: source,
            ..Default::default()
        };
        Self {
            r: AttentionReplay::new(caps, source, EDGE, ms(250)).unwrap(),
            t: 0,
            step,
            at: [-200, 190],
            wiggle: 0,
        }
    }
    fn new(attention: AttentionCapabilities, step: u64) -> Self {
        Self::with(caps(attention), Pose::Idle, step)
    }
    fn frame(&mut self) -> Selection {
        self.t += self.step;
        self.at[0] += self.wiggle;
        self.wiggle = -self.wiggle;
        self.r.cursor(Some(self.at));
        self.r.frame(ms(self.t)).unwrap()
    }
    fn run(&mut self, time: u64) -> Selection {
        let mut last = Selection::default();
        for _ in 0..time.div_ceil(self.step) {
            last = self.frame();
        }
        last
    }
    /// Fully engaged with a cursor that never rests.
    fn engaged(mut self) -> Self {
        self.wiggle = 10;
        let s = self.run(2000);
        assert_eq!(self.r.phase(), "engaged");
        assert_eq!(s.attention.unwrap().eyes.ownership, FULL);
        self
    }
    fn act(&mut self, action: AttentionAction) {
        let none: &ReplayResolver<'_> = &|_, _, _, _| Ok(ReactionResolution::NoMatch);
        assert!(self.r.act(action, none).unwrap(), "{action:?}");
    }
}

fn eyes(s: &Selection) -> AttentionChannel {
    s.attention.map_or_else(Default::default, |a| a.eyes)
}

#[test]
fn the_look_points_to_the_cursor_in_both_facings_and_never_leaves_the_unit_disk() {
    // Straight at a cursor: one frame that notices, engages and has no lag.
    let look = |origin: Point, cursor: Point, facing| {
        let caps = attention();
        let scene = Scene {
            origin,
            size: Size::new(EDGE, 200),
            gate: Gate::Open,
            cursor: None,
        };
        let mut state = Snapshot {
            phase: Phase::Noticing {
                since: Duration::ZERO,
            },
            anchor: Some(cursor),
            ..Default::default()
        };
        let far = AttentionCapabilities {
            disengage_radius_edges: f64::INFINITY,
            ..caps
        };
        let at = CursorSample::Available(cursor);
        state.sense(&far, &scene, at, [0.25, 0.5], facing, [ms(500), ms(16)]);
        assert!(matches!(state.phase, Phase::Engaged { .. }));
        assert_eq!(state.looks[0], state.looks[1]);
        state.progress = 1.0;
        let mix = Mix::leaf(&caps, Pose::Idle);
        let sample = state.project(&far, &mix).unwrap().eyes;
        let (x, y) = (i64::from(sample.x), i64::from(sample.y));
        assert!(x * x + y * y <= 1_000_000_000_000, "{x} {y}");
        state.looks[0]
    };
    let (left, right) = (Facing::Left, Facing::Right);
    // The origin is 95 px from the side she faces, on either side.
    let o = Point::new(-1000, 300);
    let [x, y] = look(o, Point::new(-1000 + 95 - 160, 400), left);
    let whole = (0.8f64 * 0.8 + 0.8 * 0.8).sqrt();
    assert!((x - 0.8 / whole).abs() < 1e-12 && y.abs() < 1e-12);
    let mirrored = look(o, Point::new(-1000 + 285 + 160, 400), right);
    assert!((mirrored[0] - x).abs() < 1e-12);
    // Behind her, and above.
    assert!(look(o, Point::new(-1000 + 95 + 160, 400), left)[0] < 0.0);
    assert!(look(o, Point::new(-1000 + 285 - 160, 400), right)[0] < 0.0);
    assert!(look(o, Point::new(-905, 0), left)[1] > 0.0);
    // The same place on another monitor is the same look.
    let near = look(Point::new(0, 0), Point::new(500, 77), left);
    assert_eq!(
        near,
        look(Point::new(-1920, 30), Point::new(-1420, 107), left)
    );
    let ends = [i32::from(i16::MIN), -1, 0, 7, i32::from(i16::MAX)];
    for ox in ends {
        for cx in ends {
            for cy in ends {
                for facing in [left, right] {
                    let [x, y] = look(Point::new(ox, -ox), Point::new(cx, cy), facing);
                    assert!(x.is_finite() && y.is_finite() && x.hypot(y) <= 1.0 + 1e-15);
                }
            }
        }
    }
    // Truncation keeps even exact boundary points inside.
    for i in 0..10_000 {
        let a = f64::from(i) * 0.000_628;
        let state = Snapshot {
            progress: 1.0,
            looks: [[a.cos(), a.sin()]; 2],
            ..Default::default()
        };
        let mix = Mix::leaf(&attention(), Pose::Idle);
        let s = state.project(&attention(), &mix).unwrap();
        for c in [s.eyes, s.head] {
            let (x, y) = (i64::from(c.x), i64::from(c.y));
            assert!(x * x + y * y <= 1_000_000_000_000);
        }
    }
}

#[test]
fn following_and_fading_do_not_depend_on_the_frame_rate() {
    let caps = attention();
    let start = Snapshot {
        looks: [[0.9, 0.1]; 2],
        ..Default::default()
    };
    let target = [-0.7, 0.6];
    let mut whole = start;
    whole.follow(&caps, target, ms(250));
    for part in [1, 2, 5, 10, 50, 125] {
        let mut s = start;
        for _ in 0..250 / part {
            s.follow(&caps, target, ms(part));
        }
        assert!((s.progress - whole.progress).abs() < 1e-12);
        for (a, b) in s.looks.iter().flatten().zip(whole.looks.iter().flatten()) {
            assert!((a - b).abs() < 1e-12, "{part} ms");
        }
    }
    // A sudden reversal never overshoots, at 4 to 144 frames per second.
    for step in [250.0, 66.7, 16.7, 6.94] {
        let mut s = Snapshot {
            looks: [[1.0, 0.0]; 2],
            ..Default::default()
        };
        let mut before = 1.0;
        for _ in 0..200 {
            s.follow(&caps, [-1.0, 0.0], Duration::from_secs_f64(step / 1e3));
            let x = s.looks[1][0];
            assert!((-1.0..=before).contains(&x));
            before = x;
        }
    }
    // The whole behavior, sampled at the same moments from 4 to 200 Hz.
    let ends: Vec<_> = [5, 10, 25, 50, 125, 250]
        .into_iter()
        .map(|step| {
            let mut rig = Rig::new(
                AttentionCapabilities {
                    engage_delay_ms: 250,
                    ..attention()
                },
                step,
            );
            rig.run(1000);
            rig.at = [100, 0];
            rig.run(2000);
            eyes(&rig.frame())
        })
        .collect();
    for end in &ends {
        assert_eq!(end.ownership, FULL);
        assert!((end.x - ends[0].x).abs() < 2 && (end.y - ends[0].y).abs() < 2);
    }
}

#[test]
fn a_parked_cursor_a_sweep_and_jitter_leave_her_calm() {
    let mut rig = Rig::new(attention(), 16);
    assert!(rig.run(5000).attention.is_none(), "parked before launch");
    assert_eq!(rig.r.phase(), "idle");
    // Below the threshold of 7.6 px, also when it adds up to nothing.
    rig.wiggle = 7;
    assert!(rig.run(3000).attention.is_none());
    // Across her range in less than the delay.
    rig.wiggle = 0;
    rig.at = [-3000, 190];
    rig.run(200);
    for x in [-700, 0, 700, 3000] {
        rig.at[0] = x;
        assert!(rig.run(32).attention.is_none());
    }
    assert!(rig.run(1000).attention.is_none());
    assert_eq!(rig.r.phase(), "idle");
}

#[test]
fn she_notices_follows_and_loses_interest_in_a_resting_cursor() {
    let mut rig = Rig::new(attention(), 10);
    rig.run(500);
    rig.at = [-300, 190];
    let mut seen = vec![];
    let moved = rig.t + 10;
    for _ in 0..500 {
        let s = rig.frame();
        seen.push((rig.t - moved, eyes(&s), rig.r.phase()));
    }
    let first = seen.iter().find(|(_, e, _)| e.ownership > 0).unwrap().0;
    assert_eq!(first, 160, "the delay, then one frame of the fade");
    // The look is on the cursor from the first visible frame: no hook.
    let engaged: Vec<_> = seen.iter().filter(|s| s.1.ownership > 0).collect();
    let spread =
        engaged.iter().map(|s| s.1.x).max().unwrap() - engaged.iter().map(|s| s.1.x).min().unwrap();
    assert!(engaged[0].1.x > 700_000 && spread <= 1);
    assert_eq!(seen.iter().find(|s| s.1.ownership == FULL).unwrap().0, 450);
    // Stillness, then the fade, then nothing until it moves again.
    let away = seen.iter().find(|s| s.2 == "disengaging").unwrap().0;
    assert_eq!(away, 2500);
    let gone = seen.iter().find(|s| s.0 > away && s.1.ownership == 0);
    assert_eq!(gone.unwrap().0, 3090);
    assert!(rig.run(5000).attention.is_none());
    rig.at[0] += 20;
    rig.run(300);
    assert_eq!(rig.r.phase(), "engaged");
}

#[test]
fn leaving_her_range_has_hysteresis_and_can_be_reversed_in_the_middle() {
    let mut rig = Rig::new(attention(), 10).engaged();
    // Between the two distances she keeps looking, but would not start.
    rig.at = [190 - 1040, 190];
    rig.run(1000);
    assert_eq!(rig.r.phase(), "engaged");
    let mut fresh = Rig::new(attention(), 10);
    fresh.at = rig.at;
    fresh.wiggle = 10;
    assert!(fresh.run(2000).attention.is_none());
    rig.at = [190 - 1200, 190];
    let mut last = eyes(&rig.frame());
    assert_eq!(rig.r.phase(), "disengaging");
    let held = last.x;
    for _ in 0..25 {
        let now = eyes(&rig.frame());
        assert!(
            now.ownership < last.ownership && now.x == held,
            "the look is held"
        );
        last = now;
    }
    rig.at = [-200, 190];
    for _ in 0..40 {
        let now = eyes(&rig.frame());
        let change = i64::from(now.ownership) - i64::from(last.ownership);
        assert!((0..60_000).contains(&change), "{change}");
        last = now;
    }
    assert_eq!((rig.r.phase(), last.ownership), ("engaged", FULL));
}

#[test]
fn an_unavailable_cursor_is_let_go_smoothly_and_its_return_is_only_a_reference() {
    let mut rig = Rig::new(attention(), 10).engaged();
    let mut last = FULL;
    for i in 0..70 {
        rig.t += 10;
        rig.r.cursor(None);
        let now = eyes(&rig.r.frame(ms(rig.t)).unwrap()).ownership;
        assert!(now <= last && last - now < 30_000);
        assert_eq!(now == 0, i >= 59, "{i}");
        last = now;
    }
    rig.wiggle = 0;
    rig.at = [90, 100];
    assert!(rig.run(1000).attention.is_none());
    rig.at = [70, 100];
    rig.run(200);
    assert_eq!(rig.r.phase(), "engaged");
    // While she only notices it, nothing shows at all.
    let mut rig = Rig::new(attention(), 10);
    rig.run(100);
    rig.at[0] += 50;
    rig.run(50);
    assert_eq!(rig.r.phase(), "noticing");
    rig.r.cursor(None);
    assert!(rig.r.frame(ms(rig.t + 10)).unwrap().attention.is_none());
    assert_eq!(rig.r.phase(), "idle");
}

#[test]
fn fatigue_ends_even_an_uninterrupted_look_and_the_rest_is_kept() {
    let tired = AttentionCapabilities {
        fatigue: Some(AttentionFatigue {
            max_engage_ms: 3000,
            rest_cooldown_ms: 2000,
        }),
        ..attention()
    };
    let mut rig = Rig::new(tired, 10);
    rig.wiggle = 10;
    let mut phases: Vec<(&str, u64)> = vec![];
    for _ in 0..1200 {
        rig.frame();
        match phases.last_mut() {
            Some((phase, frames)) if *phase == rig.r.phase() => *frames += 1,
            _ => phases.push((rig.r.phase(), 1)),
        }
    }
    let long: Vec<_> = phases.iter().filter(|p| p.1 > 20).collect();
    assert!(long.len() >= 4, "{phases:?}");
    for pair in long.windows(2).take(3) {
        assert_ne!(pair[0].0, pair[1].0);
    }
    assert!(phases.contains(&("engaged", 300)) && phases.contains(&("resting", 200)));
    // Without it she follows for as long as it moves.
    let mut rig = Rig::new(attention(), 10).engaged();
    rig.run(20_000);
    assert_eq!(rig.r.phase(), "engaged");
}

/// Ownership of the eyes after every frame of `script`, from a full look:
/// interruptions by time since the first one.
fn interrupted(script: &[(u64, AttentionAction)], step: u64) -> (Vec<u32>, u64) {
    let mut rig = Rig::new(attention(), step).engaged();
    let samples = rig.r.samples();
    let mut trace = vec![FULL];
    let mut script = script.iter().peekable();
    let start = rig.t;
    while rig.t - start < 1500 {
        while script
            .next_if(|(at, _)| rig.t - start >= *at)
            .map(|(_, a)| rig.act(*a))
            .is_some()
        {}
        trace.push(eyes(&rig.frame()).ownership);
    }
    (trace, rig.r.samples() - samples)
}

#[test]
fn interrupted_blends_never_drop_her_look() {
    use AttentionAction::{Pet, Stop, Walk};
    // A plain 250 ms blend changes by at most this much in one frame.
    let plain = |step: u64| {
        (0..250u64.div_ceil(step))
            .map(|k| {
                let at = |k: u64| smoothstep((k * step) as f64 / 250.0);
                at(k + 1) - at(k)
            })
            .fold(0.0, f64::max)
    };
    for step in [7, 16, 66] {
        for script in [
            vec![(0, Walk), (50, Stop)],
            vec![(0, Walk), (100, Stop)],
            vec![(0, Walk), (150, Stop)],
            vec![(0, Walk), (100, Pet)],
            vec![(0, Walk), (80, Stop), (160, Walk)],
        ] {
            let (trace, _) = interrupted(&script, step);
            let worst = trace
                .windows(2)
                .map(|w| f64::from(w[0].abs_diff(w[1])) / 1e6)
                .fold(0.0, f64::max);
            assert!(worst < plain(step) * 1.35, "{step} ms {script:?}: {worst}");
        }
    }
    // The fourth interruption replaces the oldest pair by one of its poses. The
    // body steps in that frame, and her look steps with it, once.
    let (trace, _) = interrupted(&[(0, Walk), (80, Stop), (160, Walk), (240, Stop)], 7);
    let steps: Vec<_> = trace
        .windows(2)
        .enumerate()
        .filter(|(_, w)| f64::from(w[0].abs_diff(w[1])) / 1e6 > plain(7) * 1.35)
        .map(|(i, _)| i as u64 * 7)
        .collect();
    assert!(
        steps.len() == 1 && (240..=254).contains(&steps[0]),
        "{steps:?}"
    );
    // A blend back to Idle in the middle keeps the look instead of cutting it,
    // and asks for no cursor until it is over.
    let mut rig = Rig::new(attention(), 10).engaged();
    rig.act(Walk);
    rig.run(110);
    let before = eyes(&rig.r.frame(ms(rig.t)).unwrap());
    let samples = rig.r.samples();
    rig.act(Stop);
    let mut last = before.ownership;
    for _ in 0..25 {
        let s = rig.frame();
        assert!(s.transition.is_some());
        let now = eyes(&s);
        assert!(now.ownership > 0 && now.x == before.x);
        assert!(last.abs_diff(now.ownership) < 80_000);
        last = now.ownership;
    }
    assert_eq!(rig.r.samples(), samples);
    // The first unblended frame has no sample yet, and holds.
    let s = rig.frame();
    assert!(s.transition.is_none());
    assert_eq!(rig.r.samples(), samples);
    assert_eq!(rig.r.phase(), "disengaging");
    assert!(last.abs_diff(eyes(&s).ownership) < 80_000);
    rig.run(700);
    assert_eq!(rig.r.phase(), "engaged");
}

#[test]
fn a_blend_from_elsewhere_stays_authored_until_it_is_over() {
    let mut rig = Rig::with(caps(attention()), Pose::Pet, 10);
    rig.wiggle = 20;
    let mut blended = 0;
    let mut waited = 0;
    loop {
        let s = rig.frame();
        if s.pose == Pose::Idle && s.transition.is_none() {
            break;
        }
        blended += u32::from(s.pose == Pose::Idle);
        waited += 1;
        assert!(s.attention.is_none() && waited < 200);
    }
    assert!(blended > 20);
    assert_eq!(rig.r.samples(), 0);
    rig.run(400);
    assert_eq!(rig.r.phase(), "engaged");
}

#[test]
fn between_two_allowed_poses_each_channel_has_its_own_share() {
    let mut rig = Rig::new(attention(), 10).engaged();
    let before = rig.r.samples();
    rig.act(AttentionAction::Sit);
    let mut last = rig.frame();
    let mut frames = 1;
    while last.transition.is_some() {
        let s = last.attention.unwrap();
        // The eyes keep the whole takeover while their range halves.
        assert_eq!(s.eyes.ownership, FULL);
        assert!((500_000..=FULL).contains(&s.eyes.amplitude));
        // The head is given back by its share, at its own unchanged range.
        assert_eq!(s.head.amplitude, 800_000);
        let next = rig.frame();
        let after = next.attention.unwrap();
        assert!(after.eyes.amplitude <= s.eyes.amplitude);
        assert!(after.head.ownership <= s.head.ownership);
        assert!(s.head.ownership - after.head.ownership < 80_000);
        last = next;
        frames += 1;
    }
    let s = last.attention.unwrap();
    assert_eq!((s.eyes.ownership, s.eyes.amplitude), (FULL, 500_000));
    assert_eq!(s.head, AttentionChannel::default());
    assert_eq!(last.pose, Pose::Sitting);
    assert!(
        rig.r.samples() - before >= frames - 1,
        "she never stopped following"
    );
}

#[test]
fn intensity_limits_how_far_she_looks_and_never_brings_authored_motion_back() {
    let mut rig = Rig::new(attention(), 10);
    rig.wiggle = 10;
    let mut fading = 0;
    while rig.t < 2000 {
        let Some(s) = rig.frame().attention else {
            continue;
        };
        // The eyes at full intensity and the head at 0.8 take over alike.
        assert_eq!(s.head.ownership, s.eyes.ownership);
        assert_eq!((s.eyes.amplitude, s.head.amplitude), (FULL, 800_000));
        fading += u32::from(s.head.ownership < FULL);
    }
    assert!(fading > 20);
    assert_eq!(rig.frame().attention.unwrap().head.ownership, FULL);
}

#[test]
fn every_cut_and_every_foreign_state_ends_it_at_once() {
    use AttentionAction::Turn;
    let mut rig = Rig::new(attention(), 10).engaged();
    rig.act(Turn(Facing::Right));
    let s = rig.frame();
    assert!(s.attention.is_none() && s.facing == Facing::Right);
    assert_eq!(rig.r.phase(), "idle");
    rig.run(400);
    // Followed again, now on the other side of her.
    assert!(eyes(&rig.frame()).x < 0);

    let mut rig = Rig::new(attention(), 10).engaged();
    rig.r.intent.reset_standing("test").unwrap();
    assert!(rig.frame().attention.is_none());

    let mut rig = Rig::new(attention(), 10).engaged();
    rig.r.intent.acquire(crate::held::ONE).unwrap();
    for _ in 0..5 {
        assert!(!rig.r.intent.senses_cursor());
        assert!(rig.frame().attention.is_none());
    }
    rig.r.intent.release_grip().unwrap();
    let mut release = 0;
    while rig.r.intent.grip_active() {
        assert!(rig.frame().attention.is_none());
        release += 1;
    }
    assert!(release > 20);

    // Sitting to Walk is a cut because she would slide.
    let mut c = caps(attention());
    c.posture = Some(PostureDurations {
        sit_down: None,
        stand_up: None,
    });
    let mut rig = Rig::with(c, Pose::Sitting, 10);
    rig.wiggle = 20;
    rig.run(1000);
    assert_eq!(rig.r.phase(), "engaged");
    rig.r.hide();
    assert!(rig.frame().attention.is_none());

    // Every selection that attention can never accompany.
    let mut rig = Rig::new(attention(), 10).engaged();
    let base = rig.frame();
    let held = HeldHandle(20);
    let pin = Some(crate::direct::HeldPin { held, strength: 1 });
    let off = |s: Selection, gate, rig: &mut Rig| {
        let scene = Scene {
            gate,
            cursor: Some(CursorSample::Available(Point::new(-200, 190))),
            ..rig.r.scene
        };
        let times = [ms(rig.t + 10), ms(10)];
        let state = &mut rig.r.intent.attention;
        let sample = state.stage(&attention(), &s, false, times, &scene);
        let progress = state.pending.unwrap().progress;
        (sample.unwrap().is_none(), progress == 0.0)
    };
    assert_eq!(off(base, Gate::Open, &mut rig), (false, false));
    assert_eq!(off(base, Gate::Closed, &mut rig), (false, false));
    assert_eq!(off(base, Gate::Cut, &mut rig), (true, true));
    let view = View::Back;
    for s in [
        Selection { view, ..base },
        Selection { pin, ..base },
        Selection {
            pose: Pose::Held(held),
            ..base
        },
        Selection {
            pose: Pose::Airborne,
            ..base
        },
        Selection {
            pose: Pose::Land,
            ..base
        },
        Selection {
            pose: Pose::Walk,
            ..base
        },
    ] {
        assert_eq!(off(s, Gate::Open, &mut rig), (true, true), "{s:?}");
    }
    // A blend into Land would still have a share of Idle.
    let leaf = |pose| crate::direct::PoseLeaf {
        pose,
        phase: ms(10),
    };
    let stage = crate::direct::BlendStage {
        to: leaf(Pose::Land),
        elapsed: ms(10),
        duration: ms(250),
    };
    let land = Selection {
        pose: Pose::Land,
        transition: Some(crate::direct::TransitionExpr::new(leaf(Pose::Idle), stage)),
        ..base
    };
    assert_eq!(off(land, Gate::Open, &mut rig), (true, true));
}

#[test]
fn a_menu_lets_her_look_away_without_a_query() {
    let mut rig = Rig::new(attention(), 10).engaged();
    let samples = rig.r.samples();
    rig.r.menu(true);
    let first = eyes(&rig.frame());
    assert!(first.ownership > 900_000);
    rig.run(700);
    assert!(rig.frame().attention.is_none());
    assert_eq!(rig.r.samples(), samples);
    rig.r.menu(false);
    rig.run(600);
    assert_eq!(rig.r.phase(), "engaged");
}

#[test]
fn a_refused_frame_leaves_nothing_behind_even_if_she_is_replaced_before_the_retry() {
    let engaged = || Rig::new(attention(), 10).engaged();
    // The runtime's own steps, without the return that a refusal withholds.
    let attempt = |rig: &mut Rig, time: u64, delta: u64| {
        let scene = Scene {
            cursor: Some(CursorSample::Available(Point::new(500, 900))),
            ..rig.r.scene
        };
        let intent = &mut rig.r.intent;
        let s = intent.sample(ms(time), ms(delta)).unwrap();
        intent.attend(s, ms(time), ms(delta), &scene).unwrap()
    };
    let mut rig = engaged();
    let t = rig.t + 10;
    let once = attempt(&mut rig, t, 10);
    for _ in 0..5 {
        assert!(attempt(&mut rig, t, 10) == once);
    }
    rig.r.intent.returned(once, ms(t), Instant::now()).unwrap();
    // One step of 60 ms, not one of 60 after others that nobody saw.
    let mut other = engaged();
    let retried = attempt(&mut other, t, 10);
    assert!(retried == once);
    let later = attempt(&mut other, t + 50, 60);
    let direct = attempt(&mut engaged(), t + 50, 60);
    assert!(later == direct);

    // A redraw of the old frame that returns meanwhile does not count for it.
    let mut other = engaged();
    let shown = ms(other.t);
    attempt(&mut other, t, 10);
    other.r.intent.attention.commit(shown);
    assert!(attempt(&mut other, t, 10) == once);

    // Replaced at the same pose time: nothing of the glance may survive, in the
    // retry or in the frame after it.
    type Replace = fn(&mut Rig);
    let cases: [(&str, Replace); 4] = [
        ("Turn", |rig| rig.act(AttentionAction::Turn(Facing::Right))),
        ("Held", |rig| {
            rig.r.intent.acquire(crate::held::ONE).unwrap();
        }),
        ("Back", |rig| {
            // Up the screen, so that she walks away from the viewer.
            let host = Admission {
                origin: Point::new(0, 0),
                bounds: ValidOriginBounds::new(-900, 900, -900, 900),
                ground: false,
                paused: false,
                ready: true,
            };
            let up = Command::Walk(Point::new(0, -500));
            let by = ActionOrigin::Developer;
            let none = &mut crate::intentional::no_reactions;
            rig.r.intent.admit(up, by, host, none).unwrap();
        }),
        ("reset", |rig| rig.r.intent.reset_standing("test").unwrap()),
    ];
    for (name, replace) in cases {
        let mut rig = engaged();
        let t = rig.t + 10;
        assert!(attempt(&mut rig, t, 10).attention.is_some());
        replace(&mut rig);
        let retry = attempt(&mut rig, t, 10);
        assert!(retry.attention.is_none(), "{name}");
        rig.r.intent.returned(retry, ms(t), Instant::now()).unwrap();
        assert!(rig.r.intent.attention.committed.progress == 0.0, "{name}");
        let next = attempt(&mut rig, t + 10, 10);
        assert!(next.attention.is_none(), "{name}: a glance came back");
    }
    // A blend instead of a cut keeps it.
    let mut rig = engaged();
    let t = rig.t + 10;
    attempt(&mut rig, t, 10);
    rig.act(AttentionAction::Walk);
    assert!(eyes(&attempt(&mut rig, t, 10)).ownership > 900_000);
}

#[test]
fn a_repeated_frame_is_identical_and_time_never_runs_back() {
    let mut rig = Rig::new(attention(), 10).engaged();
    let shown = rig.frame();
    let samples = rig.r.samples();
    rig.r.cursor(Some([500, 700]));
    assert!(rig.r.frame(ms(rig.t)).unwrap() == shown);
    assert_eq!(rig.r.samples(), samples);
    // Even when she has been hidden since, as overlays do.
    rig.r.hide();
    assert!(rig.r.frame(ms(rig.t)).unwrap() == shown);
    assert!(rig.frame().attention.is_none());
    let scene = rig.r.scene;
    let s = rig.r.intent.sample(ms(rig.t), ms(10)).unwrap();
    let back = rig.r.intent.attend(s, ms(rig.t - 10), ms(10), &scene);
    assert!(back.unwrap_err().to_string().contains("regressed"));
}

#[test]
fn an_overlay_does_not_change_the_look_under_it() {
    let glow = ResolvedOverlay {
        handle: OverlayHandle(0),
        channel: 0,
        timing: OverlayTiming::Faded {
            duration: ms(600),
            fade_in: ms(100),
            fade_out: ms(100),
        },
    };
    let mut overlays = [None; MAX_OVERLAY_CHANNELS];
    overlays[0] = Some(glow);
    let mut c = caps(attention());
    c.reactions = true;
    c.idle_cue_standing = true;
    c.overlay_channels = 1;
    c.pose_channels = PoseChannels {
        idle: ChannelMask(1),
        ..PoseChannels::NONE
    };
    let mut plain = Rig::with(c.clone(), Pose::Idle, 10).engaged();
    let mut layered = Rig::with(c, Pose::Idle, 10).engaged();
    let resolve: &ReplayResolver<'_> = &|_, _, _, _| {
        Ok(ReactionResolution::Overlays(ResolvedOverlays {
            rule_id: ReactionRuleId(0),
            cooldown: Duration::ZERO,
            overlays,
        }))
    };
    assert!(layered.r.act(AttentionAction::IdleCue, resolve).unwrap());
    let mut covered = 0;
    for _ in 0..90 {
        let (a, b) = (plain.frame(), layered.frame());
        assert!(a.attention == b.attention);
        covered += usize::from(b.overlays[0].is_some());
    }
    assert!((55..=65).contains(&covered), "{covered}");
}

#[test]
fn a_cut_reaction_without_blends_starts_from_nothing_again() {
    let mut c = caps(attention());
    c.reactions = true;
    c.pose_transitions = PoseTransitions {
        idle: PerformanceTransitions {
            entry_ms: Some(0),
            exit_ms: None,
        },
        ..PoseTransitions::NONE
    };
    let resolve: &ReplayResolver<'_> = &|_, _, _, _| {
        Ok(ReactionResolution::Resolved(ResolvedReaction {
            handle: ReactionHandle(4),
            rule_id: None,
            duration: ms(200),
            cooldown: Duration::ZERO,
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions {
                entry_ms: Some(0),
                exit_ms: Some(0),
            },
            sustain: None,
        }))
    };
    let mut rig = Rig::with(c, Pose::Idle, 10).engaged();
    assert!(rig.r.act(AttentionAction::Poke, resolve).unwrap());
    let s = rig.frame();
    assert!(s.attention.is_none() && s.pose == Pose::Reaction(ReactionHandle(4)));
    while rig.frame().pose != Pose::Idle {}
    assert_eq!(rig.r.phase(), "idle");
}

#[test]
fn nothing_that_reaches_a_log_mentions_the_cursor_or_her_attention() {
    let quiet = Selection {
        id: 7,
        ..Default::default()
    };
    let channel = AttentionChannel {
        x: 612_345,
        y: -423_456,
        ownership: 734_567,
        amplitude: 845_678,
    };
    let sample = AttentionSample {
        eyes: channel,
        head: channel,
    };
    let looking = Selection {
        attention: Some(sample),
        ..quiet
    };
    assert_ne!(looking, quiet);
    assert_eq!(format!("{looking:?}"), format!("{quiet:?}"));
    assert_eq!(format!("{looking:#?}"), format!("{quiet:#?}"));
    assert!(!format!("{looking:?}").to_lowercase().contains("attention"));
    // As the derived text was before there was attention.
    assert!(format!("{quiet:?}").starts_with("Selection { response: Response { envelope: 0,"));
    assert!(format!("{quiet:?}").ends_with(
        "pin: None, id: 7, pose: Idle, facing: Left, view: Front, phase: 0ns, transition: None, \
         overlays: [None, None, None, None, None, None, None, None] }"
    ));
    let at = CursorSample::Available(Point::new(1357, 2468));
    let all = format!("{channel:?} {sample:?} {:?} {at:?}", Some(sample));
    assert!(!all.chars().any(|c| c.is_ascii_digit()), "{all}");
    assert_eq!(
        format!("{at:?}"),
        format!("{:?}", CursorSample::Unavailable)
    );
}

#[test]
fn undeclared_attention_is_free_and_never_asks() {
    let mut intent = Intentional::new(None, ms(10), Capabilities::IDLE, 0);
    let scene = Scene {
        origin: Point::new(0, 0),
        size: Size::new(EDGE, EDGE),
        gate: Gate::Open,
        cursor: Some(CursorSample::Available(Point::new(5, 5))),
    };
    for i in 1..200 {
        assert!(!intent.senses_cursor());
        let s = intent.sample(ms(i * 10), ms(10)).unwrap();
        let same = intent.attend(s, ms(i * 10), ms(10), &scene).unwrap();
        assert!(same == s && s.attention.is_none());
        intent.returned(s, ms(i * 10), Instant::now()).unwrap();
        assert!(intent.attention.pending.is_none());
    }
    let refused = AttentionReplay::new(Capabilities::IDLE, Selection::default(), EDGE, ms(0));
    assert!(refused.is_err());
    // The table that declares reactions leaves the declaration alone.
    let mut c = caps(attention());
    let table = crate::direct::ReactionTable::new(vec![], None, true, 0);
    if let Ok(table) = table {
        table.declare(&mut c);
        assert_eq!(c.attention, Some(attention()));
    }
    let _: Option<ReactionCandidates> = None;
}

#[test]
fn every_invalid_declaration_is_refused() {
    let good = attention();
    let refused = |what: &str, change: &dyn Fn(&mut Capabilities, &mut AttentionCapabilities)| {
        let mut a = good;
        let mut c = caps(good);
        change(&mut c, &mut a);
        c.attention = Some(a);
        let error = c.validate().expect_err(what).to_string();
        assert!(error.starts_with("Invalid attention"), "{what}: {error}");
    };
    caps(good).validate().unwrap();
    for (what, field, values) in [
        ("engage", 0, [0.24, 3.01, f64::NAN]),
        ("disengage", 1, [2.49, 16.1, f64::INFINITY]),
        ("response", 2, [0.24, 4.1, f64::NAN]),
        ("threshold", 3, [0.004, 0.26, f64::NAN]),
    ] {
        for value in values {
            refused(what, &|_, a| {
                *[
                    &mut a.engage_radius_edges,
                    &mut a.disengage_radius_edges,
                    &mut a.response_radius_edges,
                    &mut a.motion_threshold_edges,
                ][field] = value
            });
        }
    }
    refused("engage", &|_, a| {
        (a.engage_radius_edges, a.disengage_radius_edges) = (12.1, 13.0)
    });
    refused("delay", &|_, a| a.engage_delay_ms = 2001);
    refused("fade in", &|_, a| a.engage_fade_ms = 49);
    refused("fade in", &|_, a| a.engage_fade_ms = 2001);
    refused("fade out", &|_, a| a.disengage_fade_ms = 49);
    refused("fade out", &|_, a| a.disengage_fade_ms = 3001);
    refused("still", &|_, a| a.still_timeout_ms = 499);
    refused("still", &|_, a| a.still_timeout_ms = 30_001);
    for (max_engage_ms, rest_cooldown_ms) in
        [(999, 2000), (60_001, 2000), (2000, 999), (2000, 60_001)]
    {
        refused("fatigue", &|_, a| {
            a.fatigue = Some(AttentionFatigue {
                max_engage_ms,
                rest_cooldown_ms,
            })
        });
    }
    refused("no channel", &|_, a| (a.eyes, a.head) = (None, None));
    for (intensity, smooth_ms) in [(0, 90), (FULL + 1, 90), (FULL, 19), (FULL, 2001)] {
        let bad = Some(AttentionChannelConfig {
            intensity,
            smooth_ms,
        });
        refused("eyes", &|_, a| a.eyes = bad);
        refused("head", &|_, a| a.head = bad);
    }
    refused("no pose", &|_, a| a.poses = AttentionPoses::default());
    refused("sitting without posture", &|c, _| c.posture = None);
    for origin in [[0, 5], [5, 0], [FULL, 5], [5, FULL]] {
        refused("origin", &|_, a| {
            a.poses.idle.as_mut().unwrap().origin = origin
        });
    }
    refused("eyes scale", &|_, a| {
        a.poses.idle.as_mut().unwrap().eyes_scale = FULL + 1
    });
    refused("head scale", &|_, a| {
        a.poses.idle.as_mut().unwrap().head_scale = FULL + 1
    });
    refused("scale of an absent channel", &|_, a| a.head = None);
    refused("both scales zero", &|_, a| {
        let idle = a.poses.idle.as_mut().unwrap();
        (idle.eyes_scale, idle.head_scale) = (0, 0)
    });
    refused("a channel that no pose uses", &|_, a| {
        a.poses.idle.as_mut().unwrap().head_scale = 0
    });
}

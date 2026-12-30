//! OI-046: a complete synthetic presenter over the host's own capability check,
//! admission, clock, selection, submission check and click region. Only the X
//! server and its turn are absent. It draws a box and knows no asset format, so
//! nothing here is evidence that a backend renders correctly.
use super::*;
// By name too: a test feature adds another `Capture` to the crate root.
use crate::attention::{AttentionAction, AttentionReplay, CursorSample, Gate, Scene};
use crate::brain::Brain;
use crate::direct::{Capture, *};
use crate::geometry::{Point, ValidOriginBounds};
use crate::intentional::{ActionOrigin, Admission, AdmitOutcome, Command, Intentional, Rejection};
use crate::presentation::ClientExtent;
use crate::touch::Hand;

const EDGE: u32 = 380;
const PERIOD: Duration = Duration::from_millis(16);
fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

/// The declared overlay, and its handle.
const GLOW: OverlayTiming = OverlayTiming::Faded {
    duration: Duration::from_millis(400),
    fade_in: Duration::from_millis(100),
    fade_out: Duration::from_millis(100),
};
const GLOW_HANDLE: OverlayHandle = OverlayHandle(0);
/// Performances, by handle.
const PET: ReactionHandle = ReactionHandle(1);
const POKED: ReactionHandle = ReactionHandle(2);

/// Two ways to carry her that share nothing: not the pins, not a spring, and
/// not a handle that could pass for a position in the list.
pub(crate) fn two_carries() -> [HeldPerformance; 2] {
    let springs = |from: usize, hz| {
        std::array::from_fn(|i| {
            (from..from + 2)
                .contains(&i)
                .then_some(crate::held::Spring {
                    hz,
                    damping: 0.5,
                    vertical: i % 2 == 1,
                })
        })
    };
    [
        HeldPerformance {
            handle: HeldHandle(20),
            weight: 1,
            pins: [[190, 40], [189, 40]],
            springs: springs(0, 2.0),
        },
        HeldPerformance {
            handle: HeldHandle(10),
            weight: 1,
            pins: [[120, 60], [259, 60]],
            springs: springs(4, 3.0),
        },
    ]
}

/// What the host promises about being held, and a backend may refuse: all of a
/// frame names one declared performance, `Held` has its whole pin, and motion
/// needs a pin and only moves that performance's springs. Returns its handle.
pub(crate) fn check_held(caps: &Capabilities, s: &Selection) -> Option<HeldHandle> {
    let blend = s.transition.iter().flat_map(|t| {
        std::iter::once(t.base.pose).chain(t.stages.iter().flatten().map(|stage| stage.to.pose))
    });
    let named = std::iter::once(s.pose)
        .chain(blend)
        .filter_map(|pose| match pose {
            Pose::Held(held) => Some(held),
            _ => None,
        })
        .chain(s.pin.map(|pin| pin.held));
    let mut held = None;
    for name in named {
        assert_eq!(*held.get_or_insert(name), name, "two performances: {s:?}");
    }
    if let Pose::Held(held) = s.pose {
        let strength = 1_000_000;
        assert_eq!(s.pin, Some(HeldPin { held, strength }), "{s:?}");
    }
    let declared = held.map(|held| {
        let find = |h: &&HeldPerformance| h.handle == held;
        caps.held.iter().find(find).expect("a declared performance")
    });
    if let Some(pin) = s.pin {
        assert!(pin.strength <= 1_000_000 && s.view == View::Front);
        let springs = declared.unwrap().springs;
        for (spring, sample) in springs.iter().zip(s.response.samples) {
            assert!(spring.is_some() || sample == [0; 2], "{s:?}");
        }
    } else {
        assert_eq!(s.response, crate::held::Response::default());
    }
    held
}

/// What the host promises about attention, and a backend may refuse: only for a
/// character that declares it, in the front view without a pin, with an active
/// channel, and with every inactive channel all zero.
fn check_attention(caps: &Capabilities, s: &Selection) {
    let Some(sample) = s.attention else { return };
    let declared = caps.attention.expect("declared attention");
    assert!(s.view == View::Front && s.pin.is_none(), "{s:?}");
    assert_ne!(sample, AttentionSample::default());
    for (channel, config) in [(sample.eyes, declared.eyes), (sample.head, declared.head)] {
        let active = channel.ownership > 0 && channel.amplitude > 0;
        assert!(active || channel == AttentionChannel::default());
        assert!(!active || config.is_some());
        assert!(channel.ownership.max(channel.amplitude) <= ATTENTION_UNIT);
        let (x, y) = (i64::from(channel.x), i64::from(channel.y));
        assert!(x * x + y * y <= i64::from(ATTENTION_UNIT).pow(2));
    }
}

/// What the host promises about the hand: only for a performance that declares a
/// response and is in the pose or its blend, in the front view without a pin,
/// never without strength, and together with attention no stronger than one.
fn check_touch(table: Option<&ReactionTable>, s: &Selection) {
    let Some(sample) = s.touch else { return };
    assert!(s.view == View::Front && s.pin.is_none(), "{s:?}");
    assert_eq!((sample.handle, table.is_some()), (PET, true));
    let blend = (s.transition.iter()).flat_map(|t| {
        std::iter::once(t.base.pose).chain(t.stages.iter().flatten().map(|stage| stage.to.pose))
    });
    let mut poses = std::iter::once(s.pose).chain(blend);
    assert!(poses.any(|pose| pose == Pose::Reaction(sample.handle)));
    for [x, y] in [sample.place, sample.motion].map(|v| v.map(i64::from)) {
        assert!(x * x + y * y <= i64::from(TOUCH_UNIT).pow(2));
    }
    let looks = s.attention.map_or(0, |a| a.head.ownership);
    assert!(sample.strength > 0 && sample.strength + looks <= TOUCH_UNIT + 1);
}

/// The unit direction of a channel in the frame of the body, `z` toward the
/// viewer, at its amplitude.
fn direction(channel: AttentionChannel) -> [f64; 3] {
    let [x, y] =
        [channel.x, channel.y].map(|v| f64::from(v) / 1e6 * f64::from(channel.amplitude) / 1e6);
    [x, y, (1.0 - x * x - y * y).max(0.0).sqrt()]
}

/// A backend with a head that turns and eyes in it: the head first, then the
/// eyes by what is left. Returns the angles of the head, of the eyes inside the
/// head, and of the resulting gaze, each as yaw and pitch from the authored
/// zero.
fn turn_head_and_eyes(sample: AttentionSample) -> [[f64; 2]; 3] {
    let angles = |c: AttentionChannel| {
        let [x, y, z] = direction(c);
        [x.atan2(z), y.asin()].map(|a| a * f64::from(c.ownership) / 1e6)
    };
    let (head, gaze) = (angles(sample.head), angles(sample.eyes));
    // Without a gaze of its own the eyes stay centered in the head.
    let inside = match sample.eyes.ownership {
        0 => [0.0; 2],
        _ => [gaze[0] - head[0], gaze[1] - head[1]],
    };
    [head, inside, [head[0] + inside[0], head[1] + inside[1]]]
}

struct Synthetic {
    caps: Capabilities,
    table: Option<ReactionTable>,
    intended: Option<Capture>,
    previous: Option<Capture>,
    pending: Option<Capture>,
    /// Every newly drawn selection, with the strengths of its blend and glow.
    shown: Vec<(Selection, [f32; 2])>,
    fault: Option<Fault>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    /// Returns the previous capture instead of the one it was given.
    StaleCapture,
    /// Ignores the request for an alpha sample.
    NoSample,
    /// Submits a sample that nobody asked for.
    UnaskedSample,
    /// Returns nothing for a step, as if it repeated a frame.
    NoSubmission,
    /// Answers with the sample of another frame.
    StaleAlpha,
    /// Samples the canvas at full instead of half size.
    FullSizeAlpha,
    Panics,
}

impl Synthetic {
    fn new(mut caps: Capabilities, table: Option<ReactionTable>) -> Self {
        if let Some(table) = &table {
            table.declare(&mut caps);
        }
        Self {
            caps,
            table,
            intended: None,
            previous: None,
            pending: None,
            shown: vec![],
            fault: None,
        }
    }
    fn declared(&self, pose: Pose) -> bool {
        let c = &self.caps;
        match pose {
            Pose::Idle => true,
            Pose::Held(held) => c.held.iter().any(|h| h.handle == held),
            Pose::Walk => c.walk_edges_per_second.is_some(),
            Pose::Sitting => c.posture.is_some(),
            Pose::SitDown => c.posture.is_some_and(|p| p.sit_down.is_some()),
            Pose::StandUp => c.posture.is_some_and(|p| p.stand_up.is_some()),
            // Its table answers `Pet`, by rule or with the bound performance.
            Pose::Pet => c.pet.is_some() && !c.reactions,
            Pose::Airborne => c.physical.airborne.is_some(),
            Pose::Land => c.physical.land.is_some(),
            Pose::Reaction(handle) => c.reactions && [PET, POKED].contains(&handle),
        }
    }
    /// The host's half of the contract, refused strictly. Returns the strengths
    /// a renderer would apply, from the shared curves alone.
    fn check(&self, s: &Selection) -> [f32; 2] {
        assert!(self.declared(s.pose), "undeclared {s:?}");
        assert!(s.view == View::Front || s.pose == Pose::Walk, "{s:?}");
        if let Some(t) = &s.transition {
            let stages = &t.stages[..usize::from(t.stage_count)];
            assert!(self.declared(t.base.pose));
            for stage in stages {
                let stage = stage.expect("dense stages");
                assert!(self.declared(stage.to.pose) && stage.elapsed < stage.duration);
            }
            let top = stages.last().unwrap().unwrap().to;
            assert_eq!((top.pose, top.phase), (s.pose, s.phase));
        }
        check_held(&self.caps, s);
        check_attention(&self.caps, s);
        check_touch(self.table.as_ref(), s);
        for (channel, o) in s.overlays.iter().enumerate() {
            assert!(o.is_none() || channel < usize::from(self.caps.overlay_channels));
            assert!(o.is_none_or(|o| o.handle == GLOW_HANDLE && s.view == View::Front));
        }
        let top = |t: TransitionExpr| t.stages[usize::from(t.stage_count) - 1].unwrap();
        let blend = s.transition.map_or(1.0, |t| top(t).weight());
        let glow = s.overlays[0].map_or(0.0, |o| GLOW.weight(o.elapsed, o.released));
        assert!((0.0..=1.0).contains(&blend) && (0.0..=1.0).contains(&glow));
        [blend, glow]
    }
}

impl Presenter for Synthetic {
    fn capabilities(&self) -> Option<Capabilities> {
        Some(self.caps.clone())
    }
    fn prepare(&mut self, _: NativeTarget<'_>, capture: Capture) -> Result<(), HostError> {
        (self.intended, self.pending) = (Some(capture), Some(capture));
        Ok(())
    }
    fn poll_alpha(&mut self) -> Result<Option<AlphaSample>, HostError> {
        let mut capture = self.pending.take().expect("one pending sample");
        // She stands on the side of the canvas she faces.
        let right = capture.selection().expect("semantic").facing == Facing::Right;
        if self.fault == Some(Fault::StaleAlpha) {
            capture = self.previous.expect("a frame before this one");
        }
        let half = match self.fault {
            Some(Fault::FullSizeAlpha) => EDGE,
            _ => EDGE / 2,
        };
        let bytes = (0..half * half)
            .map(|i| {
                if (i % half >= half / 2) == right {
                    255
                } else {
                    0
                }
            })
            .collect();
        Ok(Some(AlphaSample {
            capture,
            extent: [half; 2],
            stride: half as usize,
            bytes,
        }))
    }
    fn present(&mut self, step: Option<RenderStep>) -> Result<Present, HostError> {
        let Some(step) = step else {
            return Ok(Present::Returned(None));
        };
        let old = self.intended.unwrap();
        assert!(step.pose.follows(old, step.delta));
        let selection = step.pose.selection().expect("semantic");
        if step.delta.is_zero() {
            assert_eq!(
                Some(selection),
                old.selection(),
                "a resample keeps the selection"
            );
        } else {
            let strengths = self.check(&selection);
            self.shown.push((selection, strengths));
        }
        self.previous = Some(old);
        // All it may keep of a frame.
        self.intended = Some(step.pose.retained());
        if step.sample {
            assert!(
                self.pending.replace(step.pose.retained()).is_none(),
                "one sample slot"
            );
        }
        let mut submission = Submission {
            pose: step.pose,
            alpha_submitted_at: step.sample.then(Instant::now),
        };
        match self.fault {
            Some(Fault::StaleCapture) => submission.pose = old,
            Some(Fault::NoSample) => submission.alpha_submitted_at = None,
            Some(Fault::UnaskedSample) => submission.alpha_submitted_at = Some(Instant::now()),
            Some(Fault::NoSubmission) => return Ok(Present::Returned(None)),
            Some(Fault::Panics) => panic!("synthetic fault"),
            Some(Fault::StaleAlpha | Fault::FullSizeAlpha) | None => {}
        }
        Ok(Present::Returned(Some(submission)))
    }
    fn shutdown(&mut self) -> Result<(), HostError> {
        Ok(())
    }
    fn resolve_reaction(
        &self,
        trigger: ReactionTrigger,
        ctx: ReactionContext,
        seed: u64,
        cooling: &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, HostError> {
        Ok(self
            .table
            .as_ref()
            .map_or(ReactionResolution::NoMatch, |t| {
                t.resolve(trigger, ctx, seed, cooling)
            }))
    }
}

struct Seam {
    p: Synthetic,
    body: DirectBody,
    intent: Intentional,
    brain: Brain,
    elapsed: Duration,
    cursor: Option<[i32; 2]>,
    hand: Hand,
}
impl Seam {
    fn start(mut p: Synthetic) -> Result<Self, HostError> {
        let extent = ClientExtent::new(Size::new(EDGE, EDGE)).unwrap();
        let now = Instant::now();
        let mut body = DirectBody::new(extent, 1, Settings::default(), now);
        let capture = body.initial_capture().with_selection(Selection::default());
        let target = NativeTarget {
            display: ":0",
            screen: 0,
            root: 1,
            window: 2,
            depth: 32,
            visual: 3,
            extent,
        };
        p.prepare(target, capture)?;
        let caps = p.capabilities().unwrap();
        caps.validate()?;
        let speed = caps.speed(EDGE, 1.0, PERIOD)?;
        let intent = Intentional::new(speed, PERIOD, caps, 7).with_transitions(ms(250));
        let mut brain = Brain::default();
        brain.seed_held(7);
        body.prepared(capture, now);
        body.note_poll(p.poll_alpha()?, Instant::now())?;
        body.apply_sample(Instant::now, |_| Ok(()))?;
        body.startup_sample_deadline = None;
        let began = Instant::now();
        body.finish_present(p.present(None)?, None, began, Instant::now())?;
        Ok(Self {
            p,
            body,
            intent,
            brain,
            elapsed: Duration::ZERO,
            cursor: None,
            hand: Hand::Gone,
        })
    }
    fn frame(&mut self) -> Result<Selection, HostError> {
        self.elapsed += PERIOD;
        let step = self.body.step(self.elapsed, PERIOD, PERIOD)?;
        let shown = self.show(step.expect("coverage"))?;
        self.poll()?;
        Ok(shown)
    }
    fn show(&mut self, mut step: RenderStep) -> Result<Selection, HostError> {
        let size = Size::new(EDGE, EDGE);
        let at = step.pose.pose_time();
        let s = held::stage(
            &mut self.intent,
            None,
            size,
            PERIOD,
            at,
            step.delta,
            self.elapsed,
        )?;
        let scene = Scene {
            origin: Point::new(0, 0),
            size,
            gate: Gate::Open,
            cursor: self.intent.senses_cursor().then(|| {
                self.cursor.map_or(CursorSample::Unavailable, |[x, y]| {
                    CursorSample::Available(Point::new(x, y))
                })
            }),
        };
        let s = self.intent.attend(s, at, step.delta, &scene)?;
        let canvas = scene.canvas();
        let s = (self.intent).touched(s, at, step.delta, self.hand, canvas)?;
        step.pose = step.pose.with_selection(s);
        let began = Instant::now();
        let outcome = call("present", || self.p.present(Some(step)))?;
        let returned = Instant::now();
        self.body
            .finish_present(outcome, Some((step, self.elapsed)), began, returned)?;
        // As the owner loop does: a repeated frame moves nothing on.
        if !step.delta.is_zero() {
            self.intent.returned(s, at, returned)?;
        }
        Ok(s)
    }
    fn poll(&mut self) -> Result<(), HostError> {
        if self.body.poll_at(Instant::now()).is_some() {
            self.body.note_poll(self.p.poll_alpha()?, Instant::now())?;
            self.body.apply_sample(Instant::now, |_| Ok(()))?;
        }
        Ok(())
    }
    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.frame().unwrap();
        }
    }
    fn admit(&mut self, command: Command, origin: ActionOrigin) -> AdmitOutcome {
        let host = Admission {
            origin: Point::new(0, 0),
            bounds: ValidOriginBounds::new(-900, 900, -900, 900),
            ground: false,
            paused: false,
            ready: true,
        };
        let mut resolve = reaction_resolver(Some(&self.p));
        self.intent
            .admit(command, origin, host, &mut resolve)
            .unwrap()
    }
    fn saw(&self, pose: Pose) -> bool {
        self.p.shown.iter().any(|(s, _)| s.pose == pose)
    }
}

fn rich() -> Synthetic {
    let none = PerformanceTransitions::default();
    let mask = ChannelMask(1);
    let play = |handle| ReactionPerformance {
        handle,
        duration: ms(300),
        channels: mask,
        transitions: none,
        sustain: None,
    };
    let rule = |trigger, effect| ReactionRule {
        trigger,
        posture: None,
        ground: None,
        origin: None,
        weight: 1,
        cooldown: ms(600_000),
        effect,
        region: None,
    };
    let mut glow = [None; MAX_OVERLAY_CHANNELS];
    glow[0] = Some(ResolvedOverlay {
        handle: GLOW_HANDLE,
        channel: 0,
        timing: GLOW,
    });
    let rules = vec![
        rule(
            ReactionTrigger::Poke,
            ReactionEffect::Performance(play(POKED)),
        ),
        rule(ReactionTrigger::IdleCue, ReactionEffect::Overlays(glow)),
    ];
    let caps = Capabilities {
        held: two_carries().into(),
        walk_edges_per_second: Some(0.5),
        // Standing up has no animation of its own.
        posture: Some(PostureDurations {
            sit_down: Some(ms(300)),
            stand_up: None,
        }),
        pet: Some(ms(300)),
        transitions: true,
        overlay_channels: 1,
        pose_channels: PoseChannels {
            idle: mask,
            sitting: mask,
            ..PoseChannels::NONE
        },
        physical: Physical {
            airborne: Some(Airborne {
                transitions: none,
                throw: Throw {
                    gravity: 2400,
                    launch_strength: 4000,
                },
            }),
            land: Some(Landing {
                duration: ms(400),
                transitions: none,
            }),
        },
        ..Capabilities::IDLE
    };
    let table = ReactionTable::new(rules, Some(play(PET)), true, 0).unwrap();
    Synthetic::new(caps, Some(table))
}

#[test]
fn a_rich_presenter_takes_part_in_every_shared_behavior() {
    use ActionOrigin::{Developer, Popup, Routine};
    let mut s = Seam::start(rich()).unwrap();
    let accepted = |o| assert!(matches!(o, AdmitOutcome::Accepted(_)), "{o:?}");
    // The strengths seen since the start: some partial ones, and the end.
    let eased = |s: &Seam, which: usize, end: f32| {
        let seen = || s.p.shown.iter().map(|(_, strengths)| strengths[which]);
        assert!(seen().any(|w| 0.0 < w && w < 1.0) && seen().any(|w| w == 1.0));
        assert_eq!(seen().next_back(), Some(end));
    };
    s.run(5);
    let cue = s.admit(Command::IdleCue, Routine);
    assert!(matches!(cue, AdmitOutcome::Expressed(_)), "{cue:?}");
    s.run(40);
    eased(&s, 1, 0.0);
    accepted(s.admit(Command::Poke, Developer));
    s.run(40);
    assert!(s.saw(Pose::Reaction(POKED)));
    eased(&s, 0, 1.0);
    // The only Poke rule cools down; Pet falls back to the bound performance.
    assert_eq!(
        s.admit(Command::Poke, Developer),
        AdmitOutcome::Rejected(Rejection::OnCooldown)
    );
    accepted(s.admit(Command::Pet, Popup));
    s.run(40);
    assert!(s.saw(Pose::Reaction(PET)) && !s.saw(Pose::Pet));
    accepted(s.admit(Command::Walk(Point::new(0, -500)), Developer));
    s.run(5);
    let (last, _) = s.p.shown.last().unwrap();
    assert_eq!((last.pose, last.view), (Pose::Walk, View::Back));
    accepted(s.admit(Command::Stop, Developer));
    s.run(30);
    accepted(s.admit(Command::Sit, Developer));
    s.run(60);
    assert!(s.saw(Pose::SitDown) && s.saw(Pose::Sitting));
    accepted(s.admit(Command::Stand, Developer));
    s.run(30);
    assert!(!s.saw(Pose::StandUp));
    // Carried, thrown to the right, landed.
    let [_, b] = two_carries();
    assert_eq!(s.intent.acquire(b.handle).unwrap(), b.pins[0]);
    s.run(5);
    assert!(s.saw(Pose::Held(b.handle)) && s.intent.throwable());
    s.intent.launch(1).unwrap();
    s.run(10);
    s.intent.land().unwrap();
    s.run(60);
    assert!(s.saw(Pose::Airborne));
    // Every finite pose was drawn at exactly its declared end.
    for (pose, end) in [
        (Pose::Reaction(POKED), ms(300)),
        (Pose::Reaction(PET), ms(300)),
        (Pose::SitDown, ms(300)),
        (Pose::Land, ms(400)),
    ] {
        let phases = (s.p.shown.iter()).filter_map(|(s, _)| (s.pose == pose).then_some(s.phase));
        assert_eq!(phases.max(), Some(end), "{pose:?}");
    }
    let last = s.frame().unwrap();
    assert_eq!((last.pose, last.facing), (Pose::Idle, Facing::Right));
    // Clicks now land on the half of the canvas she was drawn on.
    let spans = s.body.region().unwrap().spans();
    let edge = EDGE as i32;
    assert!(spans
        .iter()
        .all(|r| (r.start_x, r.end_x) == (edge / 2, edge)));
    assert_eq!(spans.len(), EDGE as usize);
}

fn attentive(eyes: bool, head: bool) -> Synthetic {
    let channel = |smooth_ms| AttentionChannelConfig {
        intensity: 900_000,
        smooth_ms,
    };
    let scale = |on: bool, scale| if on { scale } else { 0 };
    let mut p = rich();
    p.caps.attention = Some(AttentionCapabilities {
        engage_radius_edges: 3.0,
        disengage_radius_edges: 4.0,
        response_radius_edges: 1.0,
        engage_delay_ms: 100,
        engage_fade_ms: 200,
        disengage_fade_ms: 300,
        still_timeout_ms: 2000,
        motion_threshold_edges: 0.02,
        fatigue: None,
        eyes: eyes.then(|| channel(60)),
        head: head.then(|| channel(200)),
        poses: AttentionPoses {
            idle: Some(PoseAttention {
                origin: [500_000, 300_000],
                eyes_scale: scale(eyes, 1_000_000),
                head_scale: scale(head, 1_000_000),
            }),
            sitting: Some(PoseAttention {
                origin: [600_000, 400_000],
                eyes_scale: scale(eyes, 600_000),
                head_scale: scale(head, 300_000),
            }),
        },
    });
    p
}

#[test]
fn any_mix_of_eyes_and_head_reaches_a_presenter_as_the_replay_shows_it() {
    for (eyes, head) in [(true, true), (true, false), (false, true)] {
        let mut s = Seam::start(attentive(eyes, head)).unwrap();
        let caps = s.p.capabilities().unwrap();
        let mut replay = AttentionReplay::new(caps, Selection::default(), EDGE, ms(250)).unwrap();
        let none =
            |_: ReactionTrigger, _: ReactionContext, _: u64, _: &dyn Fn(ReactionRuleId) -> bool| {
                Ok(ReactionResolution::NoMatch)
            };
        let (mut looked, mut blended, mut gone) = (0, 0, 0);
        for i in 0..400i32 {
            let at = (i > 5).then(|| [(i * 7) % 600 - 200, 500 - i]);
            s.cursor = at;
            replay.cursor(at);
            for (when, command, action) in [
                (100, Command::Sit, AttentionAction::Sit),
                (200, Command::Stand, AttentionAction::Stand),
                (
                    300,
                    Command::Walk(Point::new(-900, 0)),
                    AttentionAction::Walk,
                ),
                (310, Command::Stop, AttentionAction::Stop),
            ] {
                if i == when {
                    let accepted = s.admit(command, ActionOrigin::Developer);
                    assert!(matches!(accepted, AdmitOutcome::Accepted(_)));
                    assert!(replay.act(action, &none).unwrap());
                }
            }
            let shown = s.frame().unwrap();
            let same = replay.frame(PERIOD * (i as u32 + 1)).unwrap();
            assert!(shown.attention == same.attention, "frame {i}");
            assert_eq!(shown.pose, same.pose);
            let Some(sample) = shown.attention else {
                gone += 1;
                continue;
            };
            looked += 1;
            blended += u32::from(shown.transition.is_some());
            let [turned, inside, gaze] = turn_head_and_eyes(sample);
            assert!(head || turned == [0.0; 2]);
            if eyes {
                // The gaze is the declared one, however far the head went.
                let alone = AttentionSample {
                    head: AttentionChannel::default(),
                    ..sample
                };
                let [_, _, still] = turn_head_and_eyes(alone);
                assert!((0..2).all(|i| (gaze[i] - still[i]).abs() < 1e-12));
            } else {
                assert!(inside == [0.0; 2] && gaze == turned);
            }
        }
        assert!(
            looked > 150 && blended > 10 && gone > 20,
            "{looked} {blended} {gone}"
        );
    }
}

#[test]
fn pickups_choose_from_two_performances_and_leave_the_reactions_alone() {
    // Two equal rules without a cooldown, so that every click is a draw.
    let presenter = || {
        let play = |handle| {
            ReactionEffect::Performance(ReactionPerformance {
                handle,
                duration: ms(100),
                channels: ChannelMask::NONE,
                transitions: PerformanceTransitions::default(),
                sustain: None,
            })
        };
        let rule = |effect| ReactionRule {
            trigger: ReactionTrigger::Poke,
            posture: None,
            ground: None,
            origin: None,
            weight: 1,
            cooldown: Duration::ZERO,
            effect,
            region: None,
        };
        let rules = vec![rule(play(PET)), rule(play(POKED))];
        let table = ReactionTable::new(rules, None, true, 0).unwrap();
        Synthetic::new(rich().caps, Some(table))
    };
    let clicks = |pickups: usize| {
        let mut s = Seam::start(presenter()).unwrap();
        let mut chosen = vec![];
        let reactions: Vec<_> = (0..40)
            .map(|_| {
                for _ in 0..pickups {
                    let held = s.brain.carry(s.intent.carries()).unwrap();
                    s.intent.acquire(held).unwrap();
                    chosen.push(held);
                    s.run(3);
                    s.intent.release_grip().unwrap();
                    s.run(2);
                }
                s.run(40);
                let outcome = s.admit(Command::Poke, ActionOrigin::Developer);
                assert!(matches!(outcome, AdmitOutcome::Accepted(_)), "{outcome:?}");
                s.run(1);
                let pose = s.p.shown.last().unwrap().0.pose;
                s.run(40);
                pose
            })
            .collect();
        (reactions, chosen)
    };
    let (alone, _) = clicks(0);
    let (with_pickups, chosen) = clicks(3);
    assert_eq!(alone, with_pickups);
    assert!(alone.contains(&Pose::Reaction(PET)) && alone.contains(&Pose::Reaction(POKED)));
    for carry in two_carries() {
        assert!(chosen.contains(&carry.handle));
    }
}

/// A backend draws the phases it is given: it needs to know nothing of loops,
/// hands or whether the character declares any.
#[test]
fn a_petted_presenter_only_sees_phases_of_its_own_performance() {
    let sustain = Sustain {
        loop_start: ms(200),
        loop_end: ms(600),
        exit: Some(ms(600)),
        blend_ms: None,
        slow_strokes: false,
        away: ms(700),
        still: ms(1500),
        max: None,
        response: None,
    };
    let start = |sustain| {
        let pet = ReactionPerformance {
            handle: PET,
            duration: ms(1000),
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions::default(),
            sustain,
        };
        let rule = ReactionRule {
            trigger: ReactionTrigger::Pet,
            posture: None,
            ground: None,
            origin: None,
            weight: 1,
            cooldown: ms(0),
            effect: ReactionEffect::Performance(pet),
            region: None,
        };
        let table = ReactionTable::new(vec![rule], None, false, 0).unwrap();
        let caps = Capabilities {
            transitions: true,
            ..Capabilities::IDLE
        };
        let mut s = Seam::start(Synthetic::new(caps, Some(table))).unwrap();
        s.run(5);
        s
    };
    let phases = |s: &Seam| -> Vec<Duration> {
        let drawn = s.p.shown.iter().map(|(s, _)| s);
        let pet = drawn.filter(|s| s.pose == Pose::Reaction(PET));
        pet.map(|s| s.phase).collect()
    };
    // Declared or not, from the menu it is the same performance, once.
    let once = [None, Some(sustain)].map(|sustain| {
        let mut s = start(sustain);
        let pet = s.admit(Command::Pet, ActionOrigin::Popup);
        assert!(matches!(pet, AdmitOutcome::Accepted(_)), "{pet:?}");
        assert!(s.intent.sustained().is_none());
        s.run(90);
        assert_eq!(s.frame().unwrap().pose, Pose::Idle);
        let seen = phases(&s);
        assert!(seen.is_sorted() && seen.last() == Some(&ms(1000)));
        seen
    });
    assert_eq!(once[0], once[1]);
    // Without a declaration a stroke does the same.
    let mut s = start(None);
    s.admit(Command::Pet, ActionOrigin::Stroke);
    assert!(s.intent.sustained().is_none());
    s.run(91);
    assert_eq!(phases(&s), once[0]);
    // With it she goes on, leaves, comes back and leaves again.
    let mut s = start(Some(sustain));
    s.admit(Command::Pet, ActionOrigin::Stroke);
    s.run(300);
    let held = phases(&s);
    let repeats = held.windows(2).filter(|w| w[1] < w[0]).count();
    assert!(repeats >= 10 && held.iter().all(|phase| *phase < ms(600)));
    s.intent.leave(false).unwrap();
    s.run(10);
    assert!(phases(&s).last().unwrap() > &ms(600));
    assert!(s.intent.resume().unwrap().is_some());
    s.run(40);
    let back = *phases(&s).last().unwrap();
    assert!((ms(200)..ms(600)).contains(&back), "{back:?}");
    s.intent.leave(false).unwrap();
    s.run(40);
    assert_eq!(phases(&s).last(), Some(&ms(1000)));
    assert_eq!(s.frame().unwrap().pose, Pose::Idle);
}

/// A flat character that leans to the hand and looks at the cursor. She needs
/// only the finished pose, the two samples and arithmetic of her own.
#[test]
fn any_presenter_can_answer_the_hand() {
    let response = TouchResponse {
        origin: [500_000; 2],
        reach: 250_000,
        speed: 700_000,
        fade_in_ms: 200,
        fade_out_ms: 300,
        place_smooth_ms: 60,
        motion_smooth_ms: 60,
        dynamics: std::array::from_fn(|k| {
            // Her ears, quick, and her tail, slow and late.
            let (millihertz, damping, lag_ms) = *[(4000, 700, 0), (1500, 500, 120)].get(k)?;
            Some(TouchDynamics {
                input: TouchInput::Motion,
                millihertz,
                damping,
                lag_ms,
            })
        }),
    };
    let sustain = Sustain {
        loop_start: ms(200),
        loop_end: ms(600),
        exit: Some(ms(600)),
        blend_ms: None,
        slow_strokes: false,
        away: ms(700),
        still: ms(1500),
        max: None,
        response: Some(response),
    };
    let start = |sustain| {
        let pet = ReactionPerformance {
            handle: PET,
            duration: ms(1000),
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions::default(),
            sustain: Some(sustain),
        };
        let rule = ReactionRule {
            trigger: ReactionTrigger::Pet,
            posture: None,
            ground: None,
            origin: None,
            weight: 1,
            cooldown: ms(0),
            effect: ReactionEffect::Performance(pet),
            region: None,
        };
        let table = ReactionTable::new(vec![rule], None, false, 0).unwrap();
        let mut looks = attentive(false, true).caps.attention.unwrap();
        looks.poses.sitting = None;
        let caps = Capabilities {
            transitions: true,
            attention: Some(looks),
            ..Capabilities::IDLE
        };
        let mut s = Seam::start(Synthetic::new(caps, Some(table))).unwrap();
        s.run(5);
        s
    };
    // One session: she looks, is petted, picked up again while leaving, and looks.
    let session = |sustain, facing| {
        let mut s = start(sustain);
        s.admit(Command::Turn(facing), ActionOrigin::Developer);
        s.run(5);
        for k in 0..60 {
            s.cursor = Some([300 + 40 * (k % 2), 60]);
            s.run(1);
        }
        s.admit(Command::Pet, ActionOrigin::Stroke);
        for k in 0..180 {
            // Mostly on the right half of the canvas, above the middle.
            let x = 290 + (60.0 * (f64::from(k) / 20.0).sin()) as i32;
            s.hand = Hand::At(Point::new(x, 120));
            s.run(1);
        }
        s.hand = Hand::Gone;
        s.intent.leave(false).unwrap();
        for k in 0..120 {
            s.cursor = Some([300 + 40 * (k % 2), 60]);
            s.run(1);
        }
        s
    };
    // How far she leans sideways, by a limit of her own.
    let lean = |(s, _): &(Selection, _)| {
        let touch = s.touch?;
        let share = f64::from(touch.strength) / 1e6;
        Some(20.0 * share * f64::from(touch.place[0]) / 1e6)
    };
    for (facing, side) in [(Facing::Left, -1.0), (Facing::Right, 1.0)] {
        let s = session(sustain, facing);
        let leans: Vec<f64> = s.p.shown.iter().filter_map(lean).collect();
        assert!(leans
            .iter()
            .all(|lean| lean * side >= 0.0 && lean.abs() <= 20.0));
        let most = leans
            .iter()
            .fold(0.0_f64, |most, lean| most.max(lean.abs()));
        assert!(leans.len() > 150 && most > 10.0, "{most}");
        // Ears and tail take their own time, with nothing but the two samples.
        let parts: Vec<[i32; 2]> = (s.p.shown.iter())
            .filter_map(|(s, _)| s.touch)
            .inspect(|touch| assert!(touch.dynamics[2..].iter().all(|v| *v == [0; 2])))
            .map(|touch| [touch.dynamics[0][0], touch.dynamics[1][0]])
            .collect();
        let apart = |[ear, tail]: &&[i32; 2]| {
            ear.signum() != tail.signum() && ear.abs().min(tail.abs()) > 100_000
        };
        assert!(parts.iter().filter(apart).count() > 10);
        let both = |s: &Selection| s.touch.is_some() && s.attention.is_some();
        assert!(s.p.shown.iter().any(|(s, _)| both(s)), "a handover");
        assert!(s.p.shown.last().unwrap().0.touch.is_none());
        // Undeclared, nothing else of the session changes.
        let plain = Sustain {
            response: None,
            ..sustain
        };
        let other = session(plain, facing);
        assert_eq!(s.p.shown.len(), other.p.shown.len());
        for ((with, _), (without, _)) in s.p.shown.iter().zip(&other.p.shown) {
            assert!(without.touch.is_none());
            let with = Selection {
                touch: None,
                ..*with
            };
            assert_eq!(with, *without);
        }
    }
    // Her click region is late: the same picture is sampled again, and it keeps
    // nothing of the hand, although she is at the height of her answer.
    let mut s = start(sustain);
    s.admit(Command::Pet, ActionOrigin::Stroke);
    s.hand = Hand::At(Point::new(300, 100));
    s.run(60);
    let mut repeated = 0;
    for _ in 0..4 {
        // No sample is read until she has to wait for one.
        let held = (0..60).any(|_| {
            s.elapsed += PERIOD;
            let step = s.body.step(s.elapsed, PERIOD, PERIOD).unwrap();
            step.map(|step| s.show(step).unwrap()).is_none()
        });
        assert!(held);
        // As hiding does, so that the sample still on its way is refused.
        s.body.revoke_application().unwrap();
        assert!(s.p.shown.last().unwrap().0.touch.is_some());
        for _ in 0..60 {
            s.poll().unwrap();
            s.elapsed += PERIOD;
            let Some(step) = s.body.step(s.elapsed, PERIOD, PERIOD).unwrap() else {
                continue;
            };
            let shown = s.show(step).unwrap();
            if !step.delta.is_zero() {
                break;
            }
            assert!(shown.touch.is_none());
            // Losing the hand right now changes nothing about the repetition.
            s.intent.reset_touch();
            repeated += 1;
        }
        for _ in 0..60 {
            s.poll().unwrap();
            s.elapsed += PERIOD;
            if let Some(step) = s.body.step(s.elapsed, PERIOD, PERIOD).unwrap() {
                s.show(step).unwrap();
            }
        }
    }
    assert!(repeated > 0);
}

#[test]
fn an_idle_only_presenter_is_complete() {
    let mut s = Seam::start(Synthetic::new(Capabilities::IDLE, None)).unwrap();
    s.run(5);
    let host = ActionOrigin::Developer;
    for command in [
        Command::Pet,
        Command::Poke,
        Command::Sit,
        Command::Stand,
        Command::Walk(Point::new(9, 0)),
    ] {
        assert_eq!(
            s.admit(command, host),
            AdmitOutcome::Rejected(Rejection::Unsupported),
            "{command:?}"
        );
    }
    let cue = s.admit(Command::IdleCue, ActionOrigin::Routine);
    assert!(matches!(cue, AdmitOutcome::NoOp(_)), "{cue:?}");
    assert_eq!(s.intent.menu_items(), [None, None]);
    assert!(s.brain.carry(s.intent.carries()).is_none() && !s.intent.can_fly());
    s.run(30);
    // She can still turn, with a cut.
    assert!(matches!(
        s.admit(Command::Turn(Facing::Right), host),
        AdmitOutcome::Accepted(_)
    ));
    s.run(5);
    assert_eq!(s.p.shown.len(), 40);
    for (shown, _) in &s.p.shown {
        assert_eq!((shown.pose, shown.view), (Pose::Idle, View::Front));
        assert!(shown.transition.is_none() && shown.pin.is_none());
        assert!(shown.overlays.iter().all(Option::is_none));
    }
    assert_eq!(s.p.shown.last().unwrap().0.facing, Facing::Right);
}

#[test]
fn a_presenter_that_breaks_the_frame_contract_is_refused() {
    const SUBMISSION: &str = "did not match the admitted pose or alpha slot";
    for (fault, refusal) in [
        (Fault::StaleCapture, SUBMISSION),
        (Fault::NoSample, SUBMISSION),
        (Fault::UnaskedSample, SUBMISSION),
        (Fault::NoSubmission, SUBMISSION),
        (Fault::StaleAlpha, "mismatched or out-of-order provenance"),
        (Fault::FullSizeAlpha, "incompatible extent or stride"),
        (Fault::Panics, "panicked: synthetic fault"),
    ] {
        let mut s = Seam::start(rich()).unwrap();
        s.run(5);
        s.p.fault = Some(fault);
        // Long enough for a frame that asks for no sample.
        let error = (0..40).find_map(|_| s.frame().err());
        let error = error.unwrap_or_else(|| panic!("{fault:?} went unnoticed"));
        assert!(error.to_string().contains(refusal), "{fault:?}: {error}");
    }
}

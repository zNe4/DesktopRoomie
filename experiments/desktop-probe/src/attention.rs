//! Optional cursor attention: a character looks at the desktop cursor for a
//! while, when it moves near her.
//!
//! The host owns perception, engagement, timing and smoothing. A presenter gets
//! two bounded look directions with every frame and applies them to its own rig.
//! Nothing here is ever logged or stored: not the cursor, and no value derived
//! from it. That is why no type that can hold one prints it.
use std::fmt;
use std::time::{Duration, Instant};

use crate::geometry::{Point, Size, ValidOriginBounds};
use crate::intentional::{
    ActionOrigin, Admission, AdmitOutcome, Capabilities, Command, Facing, Intentional, Pose,
    ReactionContext, ReactionResolution, ReactionRuleId, ReactionTrigger, Selection, View,
};
use crate::touch::Canvas;
use crate::transition::smoothstep;
use crate::HostError;

const MILLION: f64 = 1e6;
/// Unit strength of [`AttentionChannel::ownership`] and `amplitude`, and the
/// radius of its direction.
pub const ATTENTION_UNIT: u32 = 1_000_000;

/// Where one channel looks, and how strongly.
///
/// `x` and `y` are a stylized look direction in the unit disk, in the frame of
/// her body: `+x` points to the side she faces (left on the screen when facing
/// left), `+y` up on the screen, and the rest of the unit vector, `sqrt(1 - x² -
/// y²)`, out of the screen toward the viewer. How far a cursor turns her is the
/// character's own sensitivity, so this is no ray to a physical position.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct AttentionChannel {
    /// Millionths.
    pub x: i32,
    /// Millionths.
    pub y: i32,
    /// How much of the authored motion this replaces, in millionths. Zero: the
    /// authored motion is untouched.
    pub ownership: u32,
    /// How far the look goes, in millionths of the presenter's own limits. It
    /// never brings authored motion back.
    pub amplitude: u32,
}

/// The attention of one frame. Present only while a channel is active. An
/// inactive channel is all zero, and an active one has both strengths.
///
/// Apply it to the finished pose or blend, before any overlay: an overlay that
/// draws the same property replaces it by the overlay's own strength.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct AttentionSample {
    /// The final direction of the gaze in the frame of the body, not an offset
    /// from the head. A backend whose eyes turn with the head applies `head`
    /// first and then turns the eyes only by what is left. `amplitude` scales
    /// this final gaze, before that compensation. A flat rig that merely tilts
    /// the head calibrates both together in its content.
    pub eyes: AttentionChannel,
    /// The direction the head turns to, from the neutral body.
    pub head: AttentionChannel,
}

impl fmt::Debug for AttentionChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttentionChannel(<redacted>)")
    }
}
impl fmt::Debug for AttentionSample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttentionSample(<redacted>)")
    }
}

/// What a character does with the cursor. Distances are in canvas edges, the
/// shorter side of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttentionCapabilities {
    /// A cursor that moves within this distance is noticed. 0.25 to 12.
    pub engage_radius_edges: f64,
    /// Beyond this distance she looks away. At least `engage_radius_edges`, at most 16.
    pub disengage_radius_edges: f64,
    /// Sensitivity: at this distance the look is at 71 % of its range. 0.25 to 4.
    pub response_radius_edges: f64,
    /// Time before she reacts to a cursor in range. At most 2000.
    pub engage_delay_ms: u16,
    /// 50 to 2000.
    pub engage_fade_ms: u16,
    /// 50 to 3000.
    pub disengage_fade_ms: u16,
    /// A cursor that rests this long loses her interest. 500 to 30 000.
    pub still_timeout_ms: u32,
    /// Shorter movements count as resting. 0.005 to 0.25.
    pub motion_threshold_edges: f64,
    /// Without it she follows a moving cursor for as long as it moves.
    pub fatigue: Option<AttentionFatigue>,
    pub eyes: Option<AttentionChannelConfig>,
    pub head: Option<AttentionChannelConfig>,
    pub poses: AttentionPoses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttentionChannelConfig {
    /// Millionths, 1 to 1 000 000.
    pub intensity: u32,
    /// Time constant of the follower. 20 to 2000.
    pub smooth_ms: u16,
}

/// She rests after looking without a break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttentionFatigue {
    /// 1000 to 60 000.
    pub max_engage_ms: u32,
    /// 1000 to 60 000.
    pub rest_cooldown_ms: u32,
}

/// The performances in which she can look at the cursor. `sitting` needs
/// [`Capabilities::posture`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttentionPoses {
    pub idle: Option<PoseAttention>,
    pub sitting: Option<PoseAttention>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoseAttention {
    /// Where she looks from, in millionths of the canvas from the top left while
    /// facing left, inside the canvas. Mirrored when facing right.
    pub origin: [u32; 2],
    /// Millionths of the channel's intensity in this pose. Zero leaves the
    /// channel to the authored motion.
    pub eyes_scale: u32,
    pub head_scale: u32,
}

impl AttentionCapabilities {
    /// The host refuses at launch what this refuses. `can_sit`: she declares
    /// [`Capabilities::posture`].
    pub fn validate(&self, can_sit: bool) -> Result<(), HostError> {
        let refuse = |what: &str| Err(format!("Invalid attention {what}").into());
        if !(0.25..=12.0).contains(&self.engage_radius_edges)
            || !(self.engage_radius_edges..=16.0).contains(&self.disengage_radius_edges)
            || !(0.25..=4.0).contains(&self.response_radius_edges)
        {
            return refuse(
                "range: engage 0.25 to 12, disengage from there to 16, response 0.25 to 4",
            );
        }
        if self.engage_delay_ms > 2000
            || !(50..=2000).contains(&self.engage_fade_ms)
            || !(50..=3000).contains(&self.disengage_fade_ms)
            || !(500..=30_000).contains(&self.still_timeout_ms)
            || !(0.005..=0.25).contains(&self.motion_threshold_edges)
        {
            return refuse(
                "timing: delay to 2000 ms, fade in 50 to 2000, fade out 50 to 3000, still timeout \
                 500 to 30000, motion threshold 0.005 to 0.25 edges",
            );
        }
        let long = 1000..=60_000;
        if !self
            .fatigue
            .is_none_or(|f| long.contains(&f.max_engage_ms) && long.contains(&f.rest_cooldown_ms))
        {
            return refuse("fatigue: both times 1000 to 60000 ms");
        }
        let channels = [self.eyes, self.head];
        if channels.iter().all(Option::is_none)
            || !channels.iter().flatten().all(|c| {
                (1..=ATTENTION_UNIT).contains(&c.intensity) && (20..=2000).contains(&c.smooth_ms)
            })
        {
            return refuse(
                "channel: eyes or head, each with an intensity above 0 and 20 to 2000 ms",
            );
        }
        let poses = [self.poses.idle, self.poses.sitting];
        if poses.iter().all(Option::is_none) || (self.poses.sitting.is_some() && !can_sit) {
            return refuse("pose: idle or sitting, and sitting only if she can sit");
        }
        let mut used = [false; 2];
        for pose in poses.iter().flatten() {
            if !pose.origin.iter().all(|o| (1..ATTENTION_UNIT).contains(o)) {
                return refuse("origin: it must be inside the canvas");
            }
            let scales = pose.scales();
            for (index, scale) in scales.into_iter().enumerate() {
                if scale > ATTENTION_UNIT || (scale > 0 && channels[index].is_none()) {
                    return refuse("scale: 0 to 1, and 0 for a channel she does not have");
                }
                used[index] |= scale > 0;
            }
            if scales == [0; 2] {
                return refuse("scale: a pose needs one above 0");
            }
        }
        if (0..2).any(|index| channels[index].is_some() && !used[index]) {
            return refuse("channel: no pose uses it");
        }
        Ok(())
    }

    fn pose(&self, pose: Pose) -> Option<PoseAttention> {
        match pose {
            Pose::Idle => self.poses.idle,
            Pose::Sitting => self.poses.sitting,
            _ => None,
        }
    }

    pub(crate) fn allows(&self, pose: Pose) -> bool {
        self.pose(pose).is_some()
    }
}

impl PoseAttention {
    fn scales(self) -> [u32; 2] {
        [self.eyes_scale, self.head_scale]
    }
}

/// One answer to a position-only cursor query, in root pixels.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CursorSample {
    Available(Point),
    /// On another X screen, or the server refused the query.
    Unavailable,
}

impl fmt::Debug for CursorSample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CursorSample(<redacted>)")
    }
}

/// What the pointer gesture in progress leaves to attention.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    Open,
    /// A menu or its opening press: she looks away, without a query.
    Closed,
    /// A drag ends attention at once.
    Cut,
}

/// The host facts of one frame.
#[derive(Clone, Copy)]
pub(crate) struct Scene {
    /// Confirmed position of the canvas.
    pub origin: Point,
    pub size: Size,
    pub gate: Gate,
    /// Absent on a frame that became eligible only after the query point.
    pub cursor: Option<CursorSample>,
}

impl Scene {
    pub(crate) fn canvas(&self) -> Canvas {
        Canvas {
            origin: self.origin,
            size: self.size,
        }
    }
}

/// What the poses of one frame allow, weighted by their share of the blend.
/// Channel pairs are eyes, then head.
#[derive(Clone, Copy)]
struct Mix {
    allowed: f64,
    origin: [f64; 2],
    share: [f64; 2],
    scale: [f64; 2],
}

impl Mix {
    fn leaf(caps: &AttentionCapabilities, pose: Pose) -> Self {
        let Some(pose) = caps.pose(pose) else {
            return Self {
                allowed: 0.0,
                origin: [0.0; 2],
                share: [0.0; 2],
                scale: [0.0; 2],
            };
        };
        Self {
            allowed: 1.0,
            origin: pose.origin.map(|v| f64::from(v) / MILLION),
            share: pose.scales().map(|s| if s > 0 { 1.0 } else { 0.0 }),
            scale: pose.scales().map(|s| f64::from(s) / MILLION),
        }
    }

    fn toward(self, to: Self, weight: f64) -> Self {
        let mix = |a: f64, b: f64| a * (1.0 - weight) + b * weight;
        let pair = |a: [f64; 2], b: [f64; 2]| [mix(a[0], b[0]), mix(a[1], b[1])];
        Self {
            allowed: mix(self.allowed, to.allowed),
            origin: pair(self.origin, to.origin),
            share: pair(self.share, to.share),
            scale: pair(self.scale, to.scale),
        }
    }

    fn of(caps: &AttentionCapabilities, selection: &Selection) -> Self {
        let Some(blend) = selection.transition else {
            return Self::leaf(caps, selection.pose);
        };
        blend
            .stages
            .iter()
            .take(usize::from(blend.stage_count))
            .flatten()
            .fold(Self::leaf(caps, blend.base.pose), |mix, stage| {
                let weight = smoothstep(stage.elapsed.as_secs_f64() / stage.duration.as_secs_f64());
                mix.toward(Self::leaf(caps, stage.to.pose), weight)
            })
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Noticing {
        since: Duration,
    },
    Engaged {
        since: Duration,
    },
    Disengaging,
    Resting {
        until: Duration,
    },
}

/// Everything that lasts from one frame to the next. Times are pose times.
#[derive(Clone, Copy, Default)]
struct Snapshot {
    time: Option<Duration>,
    phase: Phase,
    /// Linear progress of the takeover; its smoothstep is the ownership.
    progress: f64,
    /// Where the cursor was when it last counted as moving, in root pixels.
    anchor: Option<Point>,
    moved_at: Duration,
    /// Smoothed look of the eyes and the head, inside the unit disk.
    looks: [[f64; 2]; 2],
}

fn millis(ms: impl Into<u64>) -> Duration {
    Duration::from_millis(ms.into())
}

impl Snapshot {
    /// Follow a cursor that this frame may use.
    fn sense(
        &mut self,
        caps: &AttentionCapabilities,
        scene: &Scene,
        cursor: CursorSample,
        origin: [f64; 2],
        facing: Facing,
        [time, delta]: [Duration; 2],
    ) {
        let CursorSample::Available(cursor) = cursor else {
            self.anchor = None;
            return self.withdraw(caps, [time, delta]);
        };
        let [width, height] = [scene.size.width, scene.size.height].map(f64::from);
        let edge = width.min(height);
        let u = match facing {
            Facing::Left => origin[0],
            Facing::Right => 1.0 - origin[0],
        };
        let right = (f64::from(cursor.x) - (f64::from(scene.origin.x) + u * width)) / edge;
        let down = (f64::from(cursor.y) - (f64::from(scene.origin.y) + origin[1] * height)) / edge;
        let distance = right.hypot(down);
        let forward = match facing {
            Facing::Left => -right,
            Facing::Right => right,
        };
        let depth = distance.hypot(caps.response_radius_edges);
        let target = [forward / depth, -down / depth];

        let moved = match self.anchor {
            Some(anchor) => {
                let dx = f64::from(cursor.x) - f64::from(anchor.x);
                let dy = f64::from(cursor.y) - f64::from(anchor.y);
                dx.hypot(dy) / edge >= caps.motion_threshold_edges
            }
            // The first position is only a reference: a parked cursor is quiet.
            None => {
                self.anchor = Some(cursor);
                self.moved_at = time;
                false
            }
        };
        if moved {
            self.anchor = Some(cursor);
            self.moved_at = time;
        }
        let noticed = moved && distance <= caps.engage_radius_edges;
        let lost = distance > caps.disengage_radius_edges
            || time.saturating_sub(self.moved_at) >= millis(caps.still_timeout_ms);

        if self.phase == Phase::Idle && noticed {
            self.phase = Phase::Noticing { since: time };
        }
        match self.phase {
            Phase::Idle => {}
            Phase::Noticing { .. } if distance > caps.disengage_radius_edges => {
                self.phase = Phase::Idle
            }
            Phase::Noticing { since } => {
                if time.saturating_sub(since) >= millis(caps.engage_delay_ms) {
                    // Nothing is visible yet, so she goes straight to the cursor.
                    self.phase = Phase::Engaged { since: time };
                    self.looks = [target; 2];
                }
            }
            Phase::Engaged { .. } if lost => {
                self.phase = Phase::Disengaging;
                self.fade(caps, [time, delta]);
            }
            Phase::Engaged { since } => {
                let tired = caps
                    .fatigue
                    .filter(|f| time.saturating_sub(since) >= millis(f.max_engage_ms));
                if let Some(fatigue) = tired {
                    let until = time.saturating_add(millis(fatigue.rest_cooldown_ms));
                    self.phase = Phase::Resting { until };
                    self.fade(caps, [time, delta]);
                } else {
                    self.follow(caps, target, delta);
                }
            }
            Phase::Disengaging if noticed && self.progress > 0.0 => {
                self.phase = Phase::Engaged { since: time };
                self.follow(caps, target, delta);
            }
            Phase::Disengaging => self.fade(caps, [time, delta]),
            Phase::Resting { .. } => {
                self.fade(caps, [time, delta]);
                if self.phase == Phase::Idle {
                    // Only a fresh movement interests her again.
                    self.anchor = Some(cursor);
                    self.moved_at = time;
                }
            }
        }
    }

    /// Approach the target exactly as fast at any frame rate.
    fn follow(&mut self, caps: &AttentionCapabilities, target: [f64; 2], delta: Duration) {
        let delta = delta.as_secs_f64() * 1e3;
        self.progress = (self.progress + delta / f64::from(caps.engage_fade_ms)).min(1.0);
        for (look, channel) in self.looks.iter_mut().zip([caps.eyes, caps.head]) {
            let Some(channel) = channel else { continue };
            let step = -(-delta / f64::from(channel.smooth_ms)).exp_m1();
            for (value, target) in look.iter_mut().zip(target) {
                *value += step * (target - *value);
            }
        }
    }

    /// Give the authored motion back, holding the last look.
    fn fade(&mut self, caps: &AttentionCapabilities, [time, delta]: [Duration; 2]) {
        let step = delta.as_secs_f64() * 1e3 / f64::from(caps.disengage_fade_ms);
        self.progress = (self.progress - step).max(0.0);
        let rested = match self.phase {
            Phase::Resting { until } => time >= until,
            _ => true,
        };
        if self.progress == 0.0 && rested {
            self.phase = Phase::Idle;
        }
    }

    /// Look away for a reason other than the cursor itself.
    fn withdraw(&mut self, caps: &AttentionCapabilities, times: [Duration; 2]) {
        match self.phase {
            Phase::Idle | Phase::Noticing { .. } => self.phase = Phase::Idle,
            Phase::Engaged { .. } | Phase::Disengaging => {
                self.phase = Phase::Disengaging;
                self.fade(caps, times);
            }
            Phase::Resting { .. } => {
                self.fade(caps, times);
                if self.phase == Phase::Idle {
                    self.anchor = None;
                }
            }
        }
    }

    fn project(&self, caps: &AttentionCapabilities, mix: &Mix) -> Option<AttentionSample> {
        let taken = smoothstep(self.progress);
        let channel = |index: usize, config: Option<AttentionChannelConfig>| {
            let (Some(config), share) = (config, mix.share[index]) else {
                return AttentionChannel::default();
            };
            if share <= 0.0 {
                return AttentionChannel::default();
            }
            let unit = |v: f64| (v * MILLION).round().clamp(0.0, MILLION) as u32;
            let ownership = unit(taken * share);
            let amplitude = unit(f64::from(config.intensity) / MILLION * mix.scale[index] / share);
            if ownership == 0 || amplitude == 0 {
                return AttentionChannel::default();
            }
            // Truncating never leaves the unit disk.
            let [x, y] = self.looks[index].map(|v| (v * MILLION).trunc() as i32);
            AttentionChannel {
                x,
                y,
                ownership,
                amplitude,
            }
        };
        let sample = AttentionSample {
            eyes: channel(0, caps.eyes),
            head: channel(1, caps.head),
        };
        (sample != AttentionSample::default()).then_some(sample)
    }
}

/// What the next frame continues from. A frame that is not returned leaves no
/// trace: every attempt starts again from the last returned one, so a retry can
/// neither advance twice nor keep the progress of a selection since replaced.
#[derive(Default)]
pub(crate) struct Attention {
    committed: Snapshot,
    pending: Option<Snapshot>,
}

impl Attention {
    pub(crate) fn commit(&mut self, time: Duration) {
        if let Some(next) = self.pending.take().filter(|next| next.time == Some(time)) {
            self.committed = next;
        }
    }

    /// `cut`: this frame replaces the last one without a blend.
    pub(crate) fn stage(
        &mut self,
        caps: &AttentionCapabilities,
        selection: &Selection,
        cut: bool,
        [time, delta]: [Duration; 2],
        scene: &Scene,
    ) -> Result<Option<AttentionSample>, HostError> {
        if self.committed.time.is_some_and(|last| time < last) {
            return Err("Attention pose time regressed".into());
        }
        let mix = Mix::of(caps, selection);
        let off = cut
            || scene.gate == Gate::Cut
            || selection.view != View::Front
            || selection.pin.is_some()
            || matches!(selection.pose, Pose::Held(_) | Pose::Airborne | Pose::Land)
            || mix.allowed <= 0.0;
        let mut next = if off {
            Snapshot::default()
        } else {
            self.committed
        };
        if !off {
            if mix.allowed < 1.0 || scene.gate == Gate::Closed {
                next.withdraw(caps, [time, delta]);
            } else if let Some(cursor) = scene.cursor {
                let facing = selection.facing;
                next.sense(caps, scene, cursor, mix.origin, facing, [time, delta]);
            }
            // Otherwise this frame became eligible too late to ask: hold.
        }
        next.time = Some(time);
        self.pending = Some(next);
        Ok(next.project(caps, &mix).filter(|_| !off))
    }
}

/// Something done to her in an [`AttentionReplay`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttentionAction {
    Sit,
    Stand,
    Pet,
    Poke,
    IdleCue,
    /// Walk toward the side she faces. The replay does not move her.
    Walk,
    /// Stop walking.
    Stop,
    Turn(Facing),
}

/// Answers a reaction as [`crate::direct::Presenter::resolve_reaction`] does.
pub type ReplayResolver<'a> = dyn Fn(
        ReactionTrigger,
        ReactionContext,
        u64,
        &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, HostError>
    + 'a;

/// The runtime's own attention on a synthetic clock, desktop and cursor, for
/// previews and tests. It opens no display.
pub struct AttentionReplay {
    intent: Intentional,
    scene: Scene,
    cursor: CursorSample,
    last: Duration,
    samples: u64,
}

impl AttentionReplay {
    /// Starts on a returned frame of `source`, an unblended pose.
    pub fn new(
        caps: Capabilities,
        source: Selection,
        edge: u32,
        transition: Duration,
    ) -> Result<Self, HostError> {
        caps.validate()?;
        if caps.attention.is_none() {
            return Err("This character has no cursor attention".into());
        }
        if transition > crate::transition::MAX_TRANSITION_DURATION {
            return Err("Transition is too long".into());
        }
        let size = Size::new(edge, edge);
        crate::direct::validate_extent(
            crate::presentation::ClientExtent::new(size).map_err(|_| "invalid extent")?,
        )?;
        let speed = caps.walk_edges_per_second.map(|_| 1.0);
        let mut intent =
            Intentional::new(speed, millis(10u8), caps, 0).with_transitions(transition);
        intent.replay_source(source)?;
        Ok(Self {
            intent,
            scene: Scene {
                origin: Point::new(0, 0),
                size,
                gate: Gate::Open,
                cursor: None,
            },
            cursor: CursorSample::Unavailable,
            last: Duration::ZERO,
            samples: 0,
        })
    }

    /// Move the canvas on the desktop.
    pub fn place(&mut self, origin: [i32; 2]) {
        self.scene.origin = Point::new(origin[0], origin[1]);
    }

    /// Move the cursor on the desktop. `None`: its position is unavailable.
    pub fn cursor(&mut self, at: Option<[i32; 2]>) {
        self.cursor = at.map_or(CursorSample::Unavailable, |[x, y]| {
            CursorSample::Available(Point::new(x, y))
        });
    }

    /// Open or close her menu.
    pub fn menu(&mut self, open: bool) {
        self.scene.gate = if open { Gate::Closed } else { Gate::Open };
    }

    /// Hide her, as if she had left the screen since the last frame.
    pub fn hide(&mut self) {
        self.intent.reset_attention();
    }

    /// Whether she accepted.
    pub fn act(
        &mut self,
        action: AttentionAction,
        resolve: &ReplayResolver<'_>,
    ) -> Result<bool, HostError> {
        const FAR: i32 = 10_000;
        let origin = Point::new(0, 0);
        let (command, by) = match action {
            AttentionAction::Sit => (Command::Sit, ActionOrigin::Popup),
            AttentionAction::Stand => (Command::Stand, ActionOrigin::Popup),
            AttentionAction::Pet => (Command::Pet, ActionOrigin::Popup),
            AttentionAction::Poke => (Command::Poke, ActionOrigin::Click),
            AttentionAction::IdleCue => (Command::IdleCue, ActionOrigin::Routine),
            AttentionAction::Walk => {
                let x = match self.intent.facing() {
                    Facing::Left => -FAR,
                    Facing::Right => FAR,
                };
                (Command::Walk(Point::new(x, 0)), ActionOrigin::Developer)
            }
            AttentionAction::Stop => (Command::Stop, ActionOrigin::Developer),
            AttentionAction::Turn(facing) => (Command::Turn(facing), ActionOrigin::Developer),
        };
        let host = Admission {
            origin,
            bounds: ValidOriginBounds::new(-FAR, FAR, -FAR, FAR),
            ground: false,
            paused: false,
            ready: true,
        };
        let outcome = self.intent.admit_at(
            command,
            by,
            host,
            &mut |trigger, ctx, seed, cooling| resolve(trigger, ctx, seed, cooling),
            Instant::now(),
        )?;
        // A routine's outcome belongs to a scheduler that is absent here.
        self.intent.take_routine_terminal();
        Ok(!matches!(outcome, AdmitOutcome::Rejected(_)))
    }

    /// The frame at `time`, which counts as returned.
    pub fn frame(&mut self, time: Duration) -> Result<Selection, HostError> {
        let delta = time.checked_sub(self.last).ok_or("reversed frame")?;
        let usable = self.scene.gate == Gate::Open && self.intent.senses_cursor();
        let cursor = (usable && !delta.is_zero()).then_some(self.cursor);
        self.samples += u64::from(cursor.is_some());
        let scene = Scene {
            cursor,
            ..self.scene
        };
        let selection = self.intent.sample(time, delta)?;
        let selection = self.intent.attend(selection, time, delta, &scene)?;
        if !delta.is_zero() {
            self.intent.returned(selection, time, Instant::now())?;
            self.intent.take_routine_terminal();
        }
        self.last = time;
        Ok(selection)
    }

    /// Frames that used a cursor position. The runtime asks the X server at most
    /// once for each of them.
    pub fn samples(&self) -> u64 {
        self.samples
    }

    /// `idle`, `noticing`, `engaged`, `disengaging` or `resting`.
    pub fn phase(&self) -> &'static str {
        match self.intent.attention.committed.phase {
            Phase::Idle => "idle",
            Phase::Noticing { .. } => "noticing",
            Phase::Engaged { .. } => "engaged",
            Phase::Disengaging => "disengaging",
            Phase::Resting { .. } => "resting",
        }
    }
}

#[cfg(test)]
#[path = "probe_tests/attention_tests.rs"]
mod tests;

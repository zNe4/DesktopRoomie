//! Intentional actions driven by confirmed geometry and returned direct poses.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::attention::{Attention, AttentionCapabilities, AttentionSample, Scene};
use crate::developer_input::diagnostic;
use crate::draw;
use crate::geometry::{Canvas, Point, Size, ValidOriginBounds};
use crate::held::{HeldHandle, HeldPerformance, HeldPin, Spring};
use crate::overlay::{
    ChannelMask, OverlaySamples, Overlays, PoseChannels, ResolvedOverlays, MAX_OVERLAY_CHANNELS,
};
use crate::reaction::{MAX_REACTION_COOLDOWN, MAX_REACTION_DURATION, MAX_REACTION_RULES};
use crate::region::{TouchRegion, MAX_REGIONS};
use crate::touch::{Hand, Stroked, Touch, TouchResponse, TouchSample};
use crate::transition::{Committed, PoseLeaf, Track, Transition, TransitionExpr};
use crate::HostError;

/// A direction on the screen. Changing it is a cut, never a blend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Facing {
    #[default]
    Left,
    Right,
}

/// Changing the view is a cut, like [`Facing`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Front,
    /// Walking away from the viewer. Selected only with [`Pose::Walk`].
    Back,
}

/// `Idle`, `Held`, `Walk`, `Sitting` and `Airborne` loop: their phase grows
/// without limit. Every other pose is finite. Its phase stops at exactly the
/// declared duration, and that last frame must be drawable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pose {
    #[default]
    Idle,
    /// Carried by the hand, in the performance that this pickup chose. The same
    /// frame always has [`Selection::pin`] of that performance at full strength.
    Held(HeldHandle),
    Walk,
    SitDown,
    Sitting,
    StandUp,
    Pet,
    /// In the air after a throw, until landing or interruption.
    Airborne,
    /// Once, after a confirmed landing.
    Land,
    /// An admitted finite reaction performance, named by its presenter handle.
    Reaction(ReactionHandle),
}

/// The semantic trigger of a data-driven reaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionTrigger {
    Pet,
    Poke,
    IdleCue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionPosture {
    Standing,
    Sitting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionOrigin {
    Stroke,
    Popup,
    Click,
    Developer,
    Routine,
}

/// What only a hand on her can add to a request.
#[derive(Clone, Copy, Default)]
struct ByHand {
    slow_stroke: bool,
    region: TouchRegion,
}

/// Host-owned context supplied to the presenter's pure reaction resolver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionContext {
    pub posture: ReactionPosture,
    pub facing: Facing,
    pub ground: bool,
    pub origin: ReactionOrigin,
    /// Overlay channels this admission may use.
    pub channels: ChannelMask,
    /// Only the slow rule recognized this stroke, so only a performance whose
    /// [`Sustain::slow_strokes`] is set may answer.
    pub slow_stroke: bool,
    /// Where she was touched. `Unavailable` for a request without a place.
    pub region: TouchRegion,
}

/// Opaque presenter-issued handle to an admitted finite performance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReactionHandle(pub u32);

/// Opaque presenter-issued rule identifier for host-owned cooldown tracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ReactionRuleId(pub u32);

/// Optional authored durations. Zero requests an immediate cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerformanceTransitions {
    pub entry_ms: Option<u16>,
    pub exit_ms: Option<u16>,
}

impl PerformanceTransitions {
    pub(crate) fn valid(self) -> bool {
        [self.entry_ms, self.exit_ms]
            .into_iter()
            .flatten()
            .all(|ms| {
                Duration::from_millis(u64::from(ms)) <= crate::transition::MAX_TRANSITION_DURATION
            })
    }

    /// Resolve an ordinary pose pair before the finite-length clamp.
    pub fn ordinary_duration(
        global: Duration,
        outgoing_exit: Option<u16>,
        incoming_entry: Option<u16>,
    ) -> Duration {
        if global.is_zero() {
            return Duration::ZERO;
        }
        shortest_declared(outgoing_exit, incoming_entry)
            .map_or(global, |ms| Duration::from_millis(u64::from(ms)))
    }
}

fn shortest_declared(exit: Option<u16>, entry: Option<u16>) -> Option<u16> {
    [exit, entry].into_iter().flatten().min()
}

/// Transition declarations for each built-in pose with configurable timing.
#[derive(Clone, Copy, Debug, Default)]
pub struct PoseTransitions {
    pub idle: PerformanceTransitions,
    pub walk: PerformanceTransitions,
    pub sit_down: PerformanceTransitions,
    pub sitting: PerformanceTransitions,
    pub stand_up: PerformanceTransitions,
    pub pet: PerformanceTransitions,
}

impl PoseTransitions {
    pub const NONE: Self = Self {
        idle: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
        walk: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
        sit_down: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
        sitting: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
        stand_up: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
        pet: PerformanceTransitions {
            entry_ms: None,
            exit_ms: None,
        },
    };

    fn get(self, pose: Pose) -> PerformanceTransitions {
        match pose {
            Pose::Idle => self.idle,
            Pose::Walk => self.walk,
            Pose::SitDown => self.sit_down,
            Pose::Sitting => self.sitting,
            Pose::StandUp => self.stand_up,
            Pose::Pet => self.pet,
            Pose::Held(_) | Pose::Airborne | Pose::Land | Pose::Reaction(_) => {
                PerformanceTransitions::default()
            }
        }
    }
}

/// Performances of physical events. Without `airborne` a release never flies.
#[derive(Clone, Copy, Debug, Default)]
pub struct Physical {
    pub airborne: Option<Airborne>,
    pub land: Option<Landing>,
}

impl Physical {
    pub const NONE: Self = Self {
        airborne: None,
        land: None,
    };
}

/// What makes a character throwable: the front loop played from launch until
/// landing or interruption, and how she flies.
#[derive(Clone, Copy, Debug)]
pub struct Airborne {
    pub transitions: PerformanceTransitions,
    pub throw: Throw,
}

/// How a thrown character flies, in root pixels. It applies to flight only:
/// ground falls keep the configured gravity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Throw {
    /// px/s².
    pub gravity: u32,
    /// Speed in px/s that the launch curve approaches and never reaches.
    pub launch_strength: u32,
}

impl Throw {
    /// Engine limits, not taste: they bound the flight time and the length of
    /// one step.
    fn valid(self) -> bool {
        (600..=9600).contains(&self.gravity) && (500..=12_000).contains(&self.launch_strength)
    }
}

/// A finite front performance played once after a confirmed landing.
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    pub duration: Duration,
    pub transitions: PerformanceTransitions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedReaction {
    pub handle: ReactionHandle,
    pub rule_id: Option<ReactionRuleId>,
    pub duration: Duration,
    pub cooldown: Duration,
    /// Overlay channels the performance allows.
    pub channels: ChannelMask,
    pub transitions: PerformanceTransitions,
    /// Absent: it always plays once, for `duration`.
    pub sustain: Option<Sustain>,
}

/// A `Pet` that a hand can keep going. While a stroke lasts, the host repeats the
/// loop, then plays the exit. From any other origin the performance plays once,
/// for its whole length.
///
/// A presenter needs nothing new to draw it, but two things follow: the phase of
/// a performance may go back, and one blend may contain the same performance at
/// several phases.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sustain {
    /// Phases of the performance. The entry comes before the loop.
    pub loop_start: Duration,
    /// Looks like `loop_start`, so the loop itself never shows it.
    pub loop_end: Duration,
    /// Where leaving begins. Absent: she goes straight back to her posture.
    pub exit: Option<Duration>,
    /// Blend between loop and exit. Absent: the host's ordinary one.
    pub blend_ms: Option<u16>,
    /// Slow strokes start it too, not only the ordinary ones.
    pub slow_strokes: bool,
    /// How long the hand may be away from her.
    pub away: Duration,
    /// How long it may rest on her. Not shorter than `away`.
    pub still: Duration,
    /// Longest contact, in time played. Afterwards this hand must first leave or
    /// rest before it can start again. Absent: no limit.
    pub max: Option<Duration>,
    /// How the hand moves her meanwhile. Declaring it promises to draw
    /// [`Selection::touch`]. Absent: she only plays.
    pub response: Option<TouchResponse>,
}

impl Sustain {
    pub(crate) fn valid(&self, duration: Duration) -> bool {
        let within = |low, high, d: Duration| {
            (Duration::from_millis(low)..=Duration::from_millis(high)).contains(&d)
        };
        self.loop_start < self.loop_end
            && self.loop_end <= duration
            && within(100, 60_000, self.loop_end - self.loop_start)
            && (self.exit).is_none_or(|exit| self.loop_start <= exit && exit < duration)
            && (self.blend_ms).is_none_or(|ms| {
                Duration::from_millis(ms.into()) <= crate::transition::MAX_TRANSITION_DURATION
            })
            && within(100, 5_000, self.away)
            && within(100, 600_000, self.still)
            && self.away <= self.still
            && (self.max).is_none_or(|max| within(1_000, 600_000, max))
            && self.response.is_none_or(|response| response.valid())
    }

    fn track(&self) -> Track {
        Track::Loops {
            start: self.loop_start,
            end: self.loop_end,
        }
    }
}

// A `Copy` result resolved once per request; boxing would give that up.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionResolution {
    Resolved(ResolvedReaction),
    Overlays(ResolvedOverlays),
    /// Every matching rule is cooling down, whether or not its channels are free.
    OnCooldown,
    /// At least one skipped rule lacked only an available overlay channel.
    Busy,
    NoMatch,
}

/// The single resolver call made inside `Intentional::admit`. The owner wraps
/// the presenter in `direct::call("reaction", ...)`.
pub(crate) type ReactionResolver<'a> = dyn FnMut(
        ReactionTrigger,
        ReactionContext,
        u64,
        &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, HostError>
    + 'a;

/// Resolver of paths without data-driven reactions (legacy unit tests).
#[cfg(test)]
pub(crate) fn no_reactions(
    _trigger: ReactionTrigger,
    _ctx: ReactionContext,
    _seed: u64,
    _is_on_cooldown: &dyn Fn(ReactionRuleId) -> bool,
) -> Result<ReactionResolution, HostError> {
    Ok(ReactionResolution::NoMatch)
}

/// Everything one frame shows. The presenter draws exactly this, with no clock,
/// easing or memory of behavior of its own. The host selects only what
/// [`Capabilities`] declares; anything else is an error to return, never a
/// reason to draw something different.
///
/// One frame is built in this order: the pose or its blend, `attention`,
/// `touch`, `overlays`, then the motion of being held.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    /// Secondary motion of the performance that `pin` names. Zero without one.
    pub response: crate::held::Response,
    /// Present only during Held and its release. A superseded release can keep
    /// the pin after Held has left the pose and its blend, or lose it before.
    /// All that a frame says about being held names one performance.
    pub pin: Option<HeldPin>,
    /// Names the selection. It carries nothing to draw.
    pub id: u64,
    pub pose: Pose,
    pub facing: Facing,
    pub view: View,
    /// Time played in `pose`. See [`Pose`] for loops and ends.
    pub phase: Duration,
    /// Present only while a transition toward `pose` is in progress.
    pub transition: Option<TransitionExpr>,
    /// Overlays drawn over the pose, by channel. They never change `id`.
    pub overlays: OverlaySamples,
    /// Where she looks because of the cursor. Only with
    /// [`Capabilities::attention`], in the front view and without a pin.
    pub attention: Option<AttentionSample>,
    /// How the hand that strokes her moves her. Only for a performance with a
    /// [`Sustain::response`], in the front view and without a pin. The shares of
    /// this and of `attention` in one frame add up to at most one.
    pub touch: Option<TouchSample>,
}

/// Frames reach the logs. This leaves `attention` and `touch` out, even whether
/// there is any, because they derive from the cursor.
impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            response,
            pin,
            id,
            pose,
            facing,
            view,
            phase,
            transition,
            overlays,
            attention: _,
            touch: _,
        } = self;
        f.debug_struct("Selection")
            .field("response", response)
            .field("pin", pin)
            .field("id", id)
            .field("pose", pose)
            .field("facing", facing)
            .field("view", view)
            .field("phase", phase)
            .field("transition", transition)
            .field("overlays", overlays)
            .finish()
    }
}

#[cfg(test)]
impl Selection {
    pub(crate) fn pin_weight(&self) -> Option<u32> {
        self.pin.map(|pin| pin.strength)
    }
}

/// What the presenter promises to draw. Only a front `Idle` is required: an
/// absent ability is never selected. Declaring one promises every selection
/// described on [`Selection`] and [`Pose`] for it.
#[derive(Clone, Debug)]
pub struct Capabilities {
    /// The ways she can be carried by the hand, each with its own handle. The
    /// host draws one at every pickup. They need `transitions`.
    /// Empty: this character is not carried by the hand.
    pub held: Vec<HeldPerformance>,
    /// Canvas widths per second, matching the authored steps. Declaring it
    /// promises [`View::Back`] as well as `Front`, by whatever means: a
    /// separate drawing, a turned model or a camera.
    /// Absent: this character does not walk.
    pub walk_edges_per_second: Option<f64>,
    /// Absent: this character does not sit.
    pub posture: Option<PostureDurations>,
    /// Length of the bound pet performance, if there is one.
    pub pet: Option<Duration>,
    /// The presenter resolves reactions. [`crate::direct::ReactionTable::declare`]
    /// sets this and the eight flags below, so they agree with the choice.
    pub reactions: bool,
    /// At least one admitted `idle_cue` rule admits standing routine context.
    pub idle_cue_standing: bool,
    /// At least one admitted `idle_cue` rule admits seated routine context.
    pub idle_cue_sitting: bool,
    /// At least one admitted `pet` rule admits seated popup context.
    pub seated_pet: bool,
    /// Standing popup `Pet` is structurally available: zero `pet` rules (the
    /// bound pet performance), or a `pet` rule admitting standing popup context.
    pub standing_pet: bool,
    /// With `reactions`: a stroke can structurally select something, the bound
    /// pet performance or a `pet` rule. Otherwise the host never looks for one.
    pub stroke_pet: bool,
    /// With `stroke_pet`: a stroke can select a performance with a [`Sustain`].
    /// For such a character the host also forgets every unfinished stroke.
    pub sustained_pet: bool,
    /// With `sustained_pet`: a slow stroke can start one while she stands.
    pub slow_stroke_standing: bool,
    /// The same while she sits.
    pub slow_stroke_sitting: bool,
    /// The presenter evaluates `Selection::transition`.
    pub transitions: bool,
    /// Declared overlay channels, at most eight. Zero disables overlays; more
    /// need `reactions`.
    pub overlay_channels: u8,
    pub pose_channels: PoseChannels,
    pub pose_transitions: PoseTransitions,
    pub physical: Physical,
    /// How she looks at the desktop cursor. Absent: the host never asks where
    /// the cursor is on her behalf.
    pub attention: Option<AttentionCapabilities>,
    /// Length of the presenter's list of regions, at most [`crate::direct::MAX_REGIONS`].
    /// Regions alone change nothing.
    pub regions: u8,
    /// A `Poke` rule depends on the place of the click. Only then does the host
    /// ask [`crate::direct::Presenter::region_at`], and her run is quiet: her
    /// actions are not logged.
    pub poke_regions: bool,
    /// A `Pet` rule depends on the place of the stroke, which is the middle of
    /// its last whole movement. It is asked for once and makes the run quiet,
    /// as for a `Poke`.
    pub pet_regions: bool,
}

/// The optional animations between standing and sitting. Without one, that
/// change is direct.
#[derive(Clone, Copy, Debug)]
pub struct PostureDurations {
    pub sit_down: Option<Duration>,
    pub stand_up: Option<Duration>,
}

impl Capabilities {
    /// A character who only stands there: every optional ability is absent.
    pub const IDLE: Self = Self {
        held: Vec::new(),
        walk_edges_per_second: None,
        posture: None,
        pet: None,
        reactions: false,
        idle_cue_standing: false,
        idle_cue_sitting: false,
        seated_pet: false,
        standing_pet: false,
        stroke_pet: false,
        sustained_pet: false,
        slow_stroke_standing: false,
        slow_stroke_sitting: false,
        transitions: false,
        overlay_channels: 0,
        pose_channels: PoseChannels::NONE,
        pose_transitions: PoseTransitions::NONE,
        physical: Physical::NONE,
        attention: None,
        regions: 0,
        poke_regions: false,
        pet_regions: false,
    };

    /// Whether any reaction depends on where she is touched.
    pub fn by_place(&self) -> bool {
        self.poke_regions || self.pet_regions
    }

    pub(crate) fn validate(&self) -> Result<(), HostError> {
        let spring = |s: &Spring| (0.5..=6.).contains(&s.hz) && (0.25..=1.).contains(&s.damping);
        for (index, held) in self.held.iter().enumerate() {
            if self.held[..index].iter().any(|h| h.handle == held.handle) {
                return Err(format!("Repeated {:?}", held.handle).into());
            }
            if !(1..=MAX_HELD_WEIGHT).contains(&held.weight) {
                return Err(format!("Invalid weight {} of {:?}", held.weight, held.handle).into());
            }
            if !held.springs.iter().flatten().all(spring) {
                return Err("Invalid spring capabilities".into());
            }
        }
        if !self.held.is_empty() && !self.transitions {
            return Err("Held requires transitions".into());
        }
        const MAX_FINITE_POSE: Duration = Duration::from_secs(60);
        let valid = |duration: Duration| !duration.is_zero() && duration <= MAX_FINITE_POSE;
        if !self
            .posture
            .is_none_or(|p| p.sit_down.is_none_or(valid) && p.stand_up.is_none_or(valid))
            || !self.pet.is_none_or(valid)
        {
            return Err("Invalid direct finite pose duration".into());
        }
        if !self.reactions
            && (self.idle_cue_standing
                || self.idle_cue_sitting
                || self.seated_pet
                || self.standing_pet
                || self.stroke_pet)
        {
            return Err("Reaction capabilities require reaction resolution".into());
        }
        if self.regions > MAX_REGIONS {
            return Err("Too many regions".into());
        }
        if self.by_place() && (self.regions == 0 || !self.reactions) {
            return Err("Reactions by place require regions and reaction resolution".into());
        }
        if self.pet_regions && !self.stroke_pet {
            return Err("Petting by place requires stroke petting".into());
        }
        if self.sustained_pet && !self.stroke_pet {
            return Err("Sustained petting requires stroke petting".into());
        }
        if (self.slow_stroke_standing || self.slow_stroke_sitting) && !self.sustained_pet {
            return Err("Slow strokes require sustained petting".into());
        }
        if self.slow_stroke_sitting && self.posture.is_none() {
            return Err("Seated slow strokes require sitting".into());
        }
        if self.posture.is_none() && (self.idle_cue_sitting || self.seated_pet) {
            return Err("Seated reactions require sitting".into());
        }
        if usize::from(self.overlay_channels) > MAX_OVERLAY_CHANNELS
            || !self.pose_channels.within(self.overlay_channels)
            || (self.overlay_channels > 0 && !self.reactions)
        {
            return Err("Invalid direct overlay channels".into());
        }
        let poses = self.pose_transitions;
        if ![
            poses.idle,
            poses.walk,
            poses.sit_down,
            poses.sitting,
            poses.stand_up,
            poses.pet,
        ]
        .into_iter()
        .all(PerformanceTransitions::valid)
        {
            return Err("Invalid direct performance transition duration".into());
        }
        let Physical { airborne, land } = self.physical;
        if airborne.is_some() && self.held.is_empty() || land.is_some() && airborne.is_none() {
            return Err("Airborne requires Held and Land requires Airborne".into());
        }
        if !airborne.is_none_or(|a| a.transitions.valid() && a.throw.valid())
            || !land.is_none_or(|land| {
                land.transitions.valid()
                    && valid(land.duration)
                    // A shorter blend would lift and clip the body (D7).
                    && (land.duration >= GRIP_TIME || land.transitions.entry_ms == Some(0))
            })
        {
            return Err("Invalid physical performance".into());
        }
        if let Some(attention) = &self.attention {
            attention.validate(self.posture.is_some())?;
        }
        Ok(())
    }

    /// The grips of every Held performance lie inside a canvas of this size.
    pub(crate) fn validate_pins(&self, size: Size) -> Result<(), HostError> {
        let inside = |[x, y]: [i32; 2]| {
            x > 0
                && y > 0
                && i64::from(x) < i64::from(size.width) - 1
                && i64::from(y) < i64::from(size.height) - 1
        };
        if !self.held.iter().flat_map(|held| held.pins).all(inside) {
            return Err("Invalid presenter grip pins".into());
        }
        Ok(())
    }

    /// Whether a stroke can ever be answered, in some posture she can take.
    pub(crate) fn strokes(&self) -> bool {
        if self.reactions {
            self.stroke_pet
        } else {
            self.pet.is_some()
        }
    }

    fn transitions_of(&self, pose: Pose) -> PerformanceTransitions {
        match pose {
            Pose::Airborne => self
                .physical
                .airborne
                .map_or_else(Default::default, |a| a.transitions),
            Pose::Land => self
                .physical
                .land
                .map_or_else(Default::default, |l| l.transitions),
            _ => self.pose_transitions.get(pose),
        }
    }

    pub(crate) fn speed(
        &self,
        edge: u32,
        multiplier: f64,
        period: Duration,
    ) -> Result<Option<f64>, HostError> {
        const INVALID: &str = "Invalid size-relative walking speed";
        if !multiplier.is_finite() || multiplier <= 0.0 {
            return Err(INVALID.into());
        }
        let Some(edges) = self.walk_edges_per_second else {
            return Ok(None);
        };
        let speed = edges * f64::from(edge) * multiplier;
        let progress = speed * period.as_secs_f64();
        if !speed.is_finite()
            || speed <= 0.0
            || !edges.is_finite()
            || edges <= 0.0
            || !progress.is_normal()
        {
            return Err(INVALID.into());
        }
        Ok(Some(speed))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Walk(Point),
    Turn(Facing),
    Stop,
    Sit,
    Stand,
    Pet,
    Poke,
    /// Routine-only expressive flourish; never parsed from developer input.
    IdleCue,
}

impl Command {
    pub(crate) fn parse(line: &[u8]) -> Option<Self> {
        let mut words = std::str::from_utf8(line).ok()?.split_ascii_whitespace();
        let command = match words.next()? {
            "walk" => Self::Walk(Point::new(
                words.next()?.parse().ok()?,
                words.next()?.parse().ok()?,
            )),
            "turn" => Self::Turn(match words.next()? {
                "left" => Facing::Left,
                "right" => Facing::Right,
                _ => return None,
            }),
            "stop" => Self::Stop,
            "sit" => Self::Sit,
            "stand" => Self::Stand,
            "pet" => Self::Pet,
            "poke" => Self::Poke,
            _ => return None,
        };
        words.next().is_none().then_some(command)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Admission {
    pub origin: Point,
    pub bounds: ValidOriginBounds,
    pub ground: bool,
    pub paused: bool,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rejection {
    Busy,
    Unsupported,
    InvalidTarget,
    /// Every reaction rule matching the context is cooling down.
    OnCooldown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Terminal {
    Completed,
    Cancelled(&'static str),
    Failed(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionOrigin {
    Popup,
    Stroke,
    Click,
    Developer,
    Routine,
}

impl ActionOrigin {
    fn label(self) -> &'static str {
        match self {
            Self::Popup => "menu",
            Self::Stroke => "stroke",
            Self::Click => "click",
            Self::Developer => "stdin",
            Self::Routine => "routine",
        }
    }

    fn reaction(self) -> ReactionOrigin {
        match self {
            Self::Popup => ReactionOrigin::Popup,
            Self::Stroke => ReactionOrigin::Stroke,
            Self::Click => ReactionOrigin::Click,
            Self::Developer => ReactionOrigin::Developer,
            Self::Routine => ReactionOrigin::Routine,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdmitOutcome {
    Accepted(u64),
    /// Overlays started. The current action, pose and posture are untouched.
    Expressed(u64),
    NoOp(u64),
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActionOutcome {
    pub id: u64,
    pub origin: ActionOrigin,
    pub command: Command,
    pub terminal: Terminal,
}

#[derive(Debug)]
struct Walk {
    start: Point,
    target: Point,
    distance: f64,
    travelled: f64,
    eligible_since: Option<Instant>,
    arrived: bool,
    facing: Facing,
    view: View,
    requests: u64,
    confirmations: u64,
}

impl Walk {
    fn new(start: Point, target: Point, facing: Facing, view: View) -> Self {
        let (dx, dy) = differences(start, target);
        Self {
            start,
            target,
            distance: (dx as f64).hypot(dy as f64),
            travelled: 0.0,
            eligible_since: None,
            arrived: false,
            facing,
            view,
            requests: 0,
            confirmations: 0,
        }
    }

    fn step(
        &mut self,
        confirmed: Point,
        now: Instant,
        period: Duration,
        speed: f64,
    ) -> Option<Point> {
        let armed = self.eligible_since?;
        if now < armed + period {
            return None;
        }
        let elapsed = (now - armed).min(period * 2).as_secs_f64();
        self.travelled = (self.travelled + elapsed * speed).min(self.distance);
        let (dx, dy) = differences(self.start, self.target);
        let ratio = self.travelled / self.distance;
        let target = if ratio >= 1.0 {
            self.target
        } else {
            // Each interpolation stays between two checked i32 endpoints.
            Point::new(
                (f64::from(self.start.x) + dx as f64 * ratio).round() as i32,
                (f64::from(self.start.y) + dy as f64 * ratio).round() as i32,
            )
        };
        if target == confirmed {
            self.eligible_since = Some(now);
            None
        } else {
            self.eligible_since = None;
            Some(target)
        }
    }
}

fn differences(start: Point, target: Point) -> (i64, i64) {
    (
        i64::from(target.x) - i64::from(start.x),
        i64::from(target.y) - i64::from(start.y),
    )
}

fn heading(start: Point, target: Point, facing: Facing, ground: bool) -> (Facing, View) {
    let (dx, dy) = differences(start, target);
    let facing = match dx.cmp(&0) {
        std::cmp::Ordering::Less => Facing::Left,
        std::cmp::Ordering::Equal => facing,
        std::cmp::Ordering::Greater => Facing::Right,
    };
    let view = if !ground && dy < 0 && dy.abs() > dx.abs() {
        View::Back
    } else {
        View::Front
    };
    (facing, view)
}

// There is one at a time, and it is replaced whole.
#[allow(clippy::large_enum_variant)]
enum Action {
    Walk(Walk),
    Sit,
    Stand,
    Pet,
    Reaction {
        handle: ReactionHandle,
        duration: Duration,
        petting: Option<Petting>,
    },
    Turn,
    Stop,
    StandAfterWalk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Posture {
    Standing,
    Sitting,
}

impl Posture {
    fn pose(self) -> Pose {
        match self {
            Self::Standing => Pose::Idle,
            Self::Sitting => Pose::Sitting,
        }
    }

    fn reaction(self) -> ReactionPosture {
        match self {
            Self::Standing => ReactionPosture::Standing,
            Self::Sitting => ReactionPosture::Sitting,
        }
    }
}

/// What keeps a sustained performance going, or no longer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    /// The hand does, and the loop repeats.
    Looping,
    /// The hand is gone. A stroke can still bring her back.
    Leaving,
    /// Its time was up, so this hand cannot continue it.
    Spent,
}

/// A sustained performance that a stroke started.
#[derive(Clone, Copy)]
struct Petting {
    sustain: Sustain,
    hold: Hold,
    /// A frame of it has returned.
    shown: bool,
    /// Pose time of the first returned frame of this contact.
    since: Option<Duration>,
}

impl Petting {
    /// Only a stroke has a hand that can keep a performance going.
    fn new(resolved: &ResolvedReaction, origin: ActionOrigin) -> Option<Self> {
        let sustain = resolved
            .sustain
            .filter(|_| origin == ActionOrigin::Stroke)?;
        Some(Self {
            sustain,
            hold: Hold::Looping,
            shown: false,
            since: None,
        })
    }
}

/// Which length the blend into a new selection takes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Blend {
    Ordinary,
    /// The fixed one out of the hand.
    Release,
    /// Between two places of one performance.
    Within(Option<u16>),
}

/// How much the log may tell about a selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Telling {
    Everything,
    /// No phase, blend or measured outline, which would show how long an earlier
    /// contact lasted.
    Brief,
    /// A sustained Pet begins. Brief, and nothing about its first coverage: that
    /// a hand left before it came in would show.
    Begins,
    /// She left, came back or was petted enough.
    Nothing,
}

struct Active {
    id: u64,
    origin: ActionOrigin,
    command: Command,
    action: Action,
}

const GRIP_TIME: Duration = Duration::from_millis(250);
/// The range that reaction weights have too.
const MAX_HELD_WEIGHT: u32 = crate::reaction::MAX_REACTION_WEIGHT;
#[derive(Clone, Copy)]
struct GripBlend {
    /// What this pickup chose, until its release has faded. Nothing else keeps
    /// it, so the pin and the springs cannot come from another performance.
    held: HeldPerformance,
    enter: bool,
    start: Option<Duration>,
}
impl GripBlend {
    fn strength(self, time: Duration) -> f64 {
        if self.enter {
            return 1.;
        }
        let t = (time
            .saturating_sub(self.start.unwrap_or(time))
            .as_secs_f64()
            / GRIP_TIME.as_secs_f64())
        .min(1.);
        1. - t * t * (3. - 2. * t)
    }
}
pub(crate) struct Intentional {
    pub(crate) motion: crate::held::Motion,
    grip: Option<GripBlend>,
    speed: Option<f64>,
    capabilities: Capabilities,
    posture: Posture,
    seated_by_routine: bool,
    routine_terminal: Option<ActionOutcome>,
    pet_terminal: Option<Instant>,
    period: Duration,
    action_id: u64,
    active: Option<Active>,
    planned: Selection,
    planned_track: Track,
    planned_exit_ms: Option<u16>,
    /// Overlay channels allowed by `planned`; none on the Back view.
    planned_channels: ChannelMask,
    /// The latest selections in a row that the log leaves out.
    untold: std::ops::Range<u64>,
    /// A stroke has started a sustained Pet in this run.
    brief: bool,
    overlays: Overlays,
    pub(crate) attention: Attention,
    pub(crate) touch: Touch,
    /// The last returned frame, without its `touch`.
    submitted: Selection,
    /// Facts of `submitted`; absent until the first positive frame returns.
    committed: Option<Committed>,
    /// `submitted` still draws something seated: a pose or reaction of the
    /// seated posture, or a blend that began while one was visible.
    shows_seated: bool,
    started_at: Option<Duration>,
    restoring: bool,
    /// Default ordinary transition length; zero disables ordinary blends.
    transition_duration: Duration,
    /// Blend into `planned`, derived only from `submitted`.
    transition: Option<Transition>,
    /// A physical reset or release cut awaits its first committed frame.
    /// Until then no selection may blend out of the pre-cut pose.
    pending_hard_cut: bool,
    /// The facing of a launch, until a returned frame shows it. While set, it
    /// is her facing in place of the submitted one.
    launch_facing: Option<Facing>,
    // Present only while the sole ordinary directed request awaits settlement.
    deferred: Option<(u64, Command)>,
    /// Owner-supplied SplitMix64 state, advanced only after admissibility.
    reaction_seed: u64,
    /// Per-rule cooldown expiry, committed only with an admitted reaction.
    cooldowns: BTreeMap<ReactionRuleId, Instant>,
}

impl Intentional {
    pub(crate) fn replay_source(&mut self, source: Selection) -> Result<(), HostError> {
        self.planned = source;
        self.planned_track = self.track(source.pose);
        self.planned_exit_ms = self.capabilities.transitions_of(source.pose).exit_ms;
        self.returned(source, Duration::ZERO, crate::clock::now())
    }
}

impl Intentional {
    pub(crate) fn new(
        speed: Option<f64>,
        period: Duration,
        capabilities: Capabilities,
        reaction_seed: u64,
    ) -> Self {
        Self {
            motion: Default::default(),
            grip: None,
            speed,
            posture: Posture::Standing,
            seated_by_routine: false,
            routine_terminal: None,
            pet_terminal: None,
            period,
            action_id: 0,
            active: None,
            planned: Selection::default(),
            planned_track: Track::Open,
            planned_exit_ms: capabilities.pose_transitions.idle.exit_ms,
            planned_channels: capabilities.pose_channels.idle,
            capabilities,
            untold: 0..0,
            brief: false,
            overlays: Overlays::default(),
            attention: Attention::default(),
            touch: Touch::default(),
            submitted: Selection::default(),
            committed: None,
            shows_seated: false,
            started_at: Some(Duration::ZERO),
            restoring: false,
            transition_duration: Duration::ZERO,
            transition: None,
            pending_hard_cut: false,
            launch_facing: None,
            deferred: None,
            reaction_seed,
            cooldowns: BTreeMap::new(),
        }
    }

    /// Opt in to transitions where the presenter supports them.
    pub(crate) fn with_transitions(mut self, duration: Duration) -> Self {
        if self.capabilities.transitions {
            self.transition_duration = duration;
        }
        self
    }

    fn next_reaction_seed(&mut self) -> u64 {
        draw::next(&mut self.reaction_seed)
    }

    #[cfg(test)]
    pub(crate) fn reaction_state(&self) -> u64 {
        self.reaction_seed
    }

    /// The declared ways of being carried, for the choice of a pickup.
    pub(crate) fn carries(&self) -> &[HeldPerformance] {
        &self.capabilities.held
    }

    fn select(
        &mut self,
        pose: Pose,
        facing: Facing,
        view: View,
        phase: Duration,
        performance: (Track, ChannelMask, PerformanceTransitions),
        blend: Blend,
    ) -> Result<(), HostError> {
        let (track, channels, transitions) = performance;
        // Any other facing chosen from here on replaces the one of the launch.
        self.launch_facing = self.launch_facing.filter(|&launched| launched == facing);
        let same_orientation = (self.submitted.view, self.submitted.facing) == (view, facing);
        let held = matches!(pose, Pose::Held(_));
        if !same_orientation && !held {
            // A turn is a mandatory cut. During a release a superseding
            // selection still has the pre-cut Held source.
            self.pending_hard_cut |= self.exiting();
            self.clear_grip();
        }
        let outgoing_exit = self.committed.and_then(|frame| frame.visible_exit_ms);
        let duration = if self.committed.is_none()
            || !self.capabilities.transitions
            || !same_orientation
            || self.pending_hard_cut
            || held
            // She would slide while still drawn seated.
            || pose == Pose::Walk && self.shows_seated
        {
            Duration::ZERO
        } else if blend == Blend::Release {
            GRIP_TIME
        } else if self.exiting() {
            if shortest_declared(outgoing_exit, transitions.entry_ms) == Some(0) {
                self.clear_grip();
                // A superseding selection still has the pre-cut Held source.
                self.pending_hard_cut = true;
                Duration::ZERO
            } else {
                GRIP_TIME
            }
        } else {
            let (exit, entry) = match blend {
                // Inside one performance its ends do not count.
                Blend::Within(ms) => (None, ms),
                _ => (outgoing_exit, transitions.entry_ms),
            };
            PerformanceTransitions::ordinary_duration(self.transition_duration, exit, entry)
        };
        self.planned = Selection {
            response: Default::default(),
            pin: None,
            id: self
                .planned
                .id
                .checked_add(1)
                .ok_or("Direct selection ID exhausted")?,
            pose,
            facing,
            view,
            phase,
            transition: None,
            overlays: OverlaySamples::default(),
            attention: None,
            touch: None,
        };
        self.planned_track = track;
        self.planned_exit_ms = transitions.exit_ms;
        if view == View::Back {
            self.planned_channels = ChannelMask::NONE;
            self.overlays.clear();
        } else {
            self.planned_channels = channels;
            self.overlays.restrict(channels);
        }
        self.started_at = None;
        self.transition = self
            .committed
            .filter(|_| !duration.is_zero())
            .map(|committed| {
                Transition::from_committed(self.submitted, committed, duration, track.left(phase))
            });
        Ok(())
    }

    fn front(&mut self, pose: Pose, facing: Facing) -> Result<(), HostError> {
        let track = self.track(pose);
        let channels = self.pose_channels(pose);
        self.select(
            pose,
            facing,
            View::Front,
            Duration::ZERO,
            (track, channels, self.capabilities.transitions_of(pose)),
            Blend::Ordinary,
        )
    }

    /// Channels of a built-in pose. A reaction's come from its resolution.
    fn pose_channels(&self, pose: Pose) -> ChannelMask {
        let poses = self.capabilities.pose_channels;
        match pose {
            Pose::Idle => poses.idle,
            Pose::Walk => poses.walk,
            Pose::SitDown => poses.sit_down,
            Pose::Sitting => poses.sitting,
            Pose::StandUp => poses.stand_up,
            Pose::Pet => poses.pet,
            Pose::Held(_) | Pose::Airborne | Pose::Land | Pose::Reaction(_) => ChannelMask::NONE,
        }
    }

    fn available_channels(&self) -> ChannelMask {
        ChannelMask(self.planned_channels.0 & !self.overlays.occupied().0)
    }

    /// Drop every live overlay without a fade. `submitted` stays what the
    /// presenter last drew, because a retained redraw must repeat it exactly.
    pub(crate) fn clear_overlays(&mut self) {
        self.overlays.clear();
    }

    /// Forget what she was looking at. Like overlays, `submitted` keeps it for
    /// a retained redraw.
    pub(crate) fn reset_attention(&mut self) {
        self.attention = Attention::default();
    }

    /// Whether the next frame can use a cursor position, as far as is known
    /// before its time is fixed. Never for a character without attention.
    pub(crate) fn senses_cursor(&self) -> bool {
        let Some(attention) = &self.capabilities.attention else {
            return false;
        };
        let allows = |pose| attention.allows(pose);
        // A selection that has not been shown and does not blend is a cut.
        let cut = self.planned.id != self.submitted.id && self.transition.is_none();
        self.planned.view == View::Front
            && self.grip.is_none()
            && !cut
            && allows(self.planned.pose)
            && self.transition.is_none_or(|blend| blend.leaves(allows))
    }

    /// Add her attention to a sampled frame.
    pub(crate) fn attend(
        &mut self,
        mut selection: Selection,
        pose_time: Duration,
        delta: Duration,
        scene: &Scene,
    ) -> Result<Selection, HostError> {
        // A repeated frame keeps what it showed.
        if let (Some(caps), false) = (&self.capabilities.attention, delta.is_zero()) {
            let cut = selection.transition.is_none() && selection.id != self.submitted.id;
            let times = [pose_time, delta];
            selection.attention = self.attention.stage(caps, &selection, cut, times, scene)?;
        }
        Ok(selection)
    }

    /// Forget the hand and her answer to it, at once.
    pub(crate) fn reset_touch(&mut self) {
        self.touch = Touch::default();
    }

    /// Add her answer to a hand to a sampled frame. `contact` is the hand that
    /// may keep her going.
    pub(crate) fn touched(
        &mut self,
        mut selection: Selection,
        pose_time: Duration,
        delta: Duration,
        contact: Hand,
        canvas: Canvas,
    ) -> Result<Selection, HostError> {
        // A repeated frame is the image already drawn, and carries none.
        if !delta.is_zero() {
            let cut = selection.transition.is_none() && selection.id != self.submitted.id;
            let stroked = self.sustained().and_then(|(sustain, hold)| {
                let Pose::Reaction(handle) = self.planned.pose else {
                    return None;
                };
                Some(Stroked {
                    handle,
                    response: sustain.response?,
                    hand: if hold == Hold::Looping {
                        contact
                    } else {
                        Hand::Gone
                    },
                })
            });
            let times = [pose_time, delta];
            selection.touch = (self.touch).stage(stroked, &selection, cut, canvas, times)?;
        }
        Ok(selection)
    }

    fn current_action(&self) -> Option<&Action> {
        self.active.as_ref().map(|active| &active.action)
    }

    fn next_action_id(&mut self) -> Result<u64, HostError> {
        self.action_id = self
            .action_id
            .checked_add(1)
            .ok_or("Direct action ID exhausted")?;
        Ok(self.action_id)
    }

    fn noop(&mut self, command: Command, origin: ActionOrigin) -> Result<AdmitOutcome, HostError> {
        let id = self.next_action_id()?;
        let source = origin.label();
        diagnostic(format_args!("source={source} id={id} Accepted {command:?}"));
        diagnostic(format_args!("source={source} id={id} Completed"));
        Ok(AdmitOutcome::NoOp(id))
    }

    fn finish(&mut self, terminal: Terminal, now: Instant) {
        if let Some(active) = self.active.take() {
            let outcome = ActionOutcome {
                id: active.id,
                origin: active.origin,
                command: active.command,
                terminal,
            };
            if outcome.origin == ActionOrigin::Routine {
                assert!(
                    self.routine_terminal.is_none(),
                    "unconsumed routine terminal"
                );
                self.routine_terminal = Some(outcome);
            }
            if outcome.command == Command::Pet {
                self.pet_terminal = Some(now);
            }
            // Ended by the hand or by its own limit: the log does not say when.
            let by_itself = terminal == Terminal::Completed;
            if !by_itself
                || !matches!(
                    &active.action,
                    Action::Reaction {
                        petting: Some(_),
                        ..
                    }
                )
            {
                diagnostic(format_args!(
                    "source={} id={} {terminal:?}",
                    active.origin.label(),
                    active.id
                ));
            }
            if let Action::Walk(walk) = active.action {
                diagnostic(format_args!(
                    "id={} directed_requests={} directed_confirmations={} arrived={}",
                    active.id, walk.requests, walk.confirmations, walk.arrived
                ));
            }
        }
    }

    /// The pose that begins a change of posture: its animation, or without
    /// one the new posture itself.
    fn toward(&self, posture: Posture) -> Pose {
        let durations = self.capabilities.posture;
        match posture {
            Posture::Standing if durations.is_some_and(|p| p.stand_up.is_some()) => Pose::StandUp,
            Posture::Sitting if durations.is_some_and(|p| p.sit_down.is_some()) => Pose::SitDown,
            _ => posture.pose(),
        }
    }

    fn walk_prerequisite(&self) -> bool {
        self.walking() && self.posture == Posture::Sitting
    }

    /// Structural capabilities only: never resolves, checks cooldowns or
    /// advances the reaction seed.
    pub(crate) fn menu_items(&self) -> [Option<crate::interaction::MenuItem>; 2] {
        use crate::interaction::MenuItem;
        let caps = &self.capabilities;
        let pet = match self.posture {
            Posture::Standing if caps.reactions => caps.standing_pet,
            Posture::Standing => caps.pet.is_some(),
            Posture::Sitting => caps.reactions && caps.seated_pet,
        };
        [
            pet.then_some(MenuItem::Pet),
            self.capabilities.posture.map(|_| match self.posture {
                Posture::Standing => MenuItem::Sit,
                Posture::Sitting => MenuItem::Stand,
            }),
        ]
    }

    pub(crate) fn validate(
        &self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
    ) -> Result<(), Rejection> {
        let popup_can_restore = origin == ActionOrigin::Popup
            && matches!(command, Command::Pet | Command::Sit | Command::Stand)
            && self.active.is_none()
            && self.planned.pose == self.posture.pose();
        if !host.ready
            || self.grip.is_some_and(|g| g.enter)
            || (self.restoring && !popup_can_restore)
            || (host.paused && matches!(command, Command::Walk(_)))
            || (origin == ActionOrigin::Routine && !self.routine_ready())
        {
            return Err(Rejection::Busy);
        }
        let busy = match self.current_action() {
            None => false,
            Some(Action::Walk(_)) if origin == ActionOrigin::Stroke => {
                self.routine_walk_step().is_none() || self.walk_prerequisite()
            }
            Some(Action::Walk(_)) => self.walk_prerequisite() && command != Command::Stop,
            Some(Action::Stop) => true,
            // Manual Pet/Poke supersede an active routine IdleCue.
            Some(Action::Reaction { .. })
                if self.routine_reaction_active()
                    && origin != ActionOrigin::Routine
                    && matches!(command, Command::Pet | Command::Poke) =>
            {
                false
            }
            Some(_) => command != Command::Stop,
        };
        if busy {
            return Err(Rejection::Busy);
        }
        let reactions = self.capabilities.reactions;
        match command {
            Command::Sit | Command::Stand if self.capabilities.posture.is_none() => {
                return Err(Rejection::Unsupported);
            }
            Command::Pet
                if !reactions
                    && (self.capabilities.pet.is_none() || self.posture == Posture::Sitting) =>
            {
                return Err(Rejection::Unsupported);
            }
            Command::Poke if !reactions => return Err(Rejection::Unsupported),
            Command::Walk(_) if self.speed.is_none() => return Err(Rejection::Unsupported),
            _ => {}
        }
        if let Command::Walk(target) = command {
            if !host.bounds.contains(target)
                || i16::try_from(target.x).is_err()
                || i16::try_from(target.y).is_err()
                || (host.ground
                    && (host.origin.y != host.bounds.max_y || target.y != host.origin.y))
            {
                return Err(Rejection::InvalidTarget);
            }
        }
        Ok(())
    }

    pub(crate) fn admit(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
        resolve: &mut ReactionResolver<'_>,
    ) -> Result<AdmitOutcome, HostError> {
        self.admit_at(command, origin, host, resolve, crate::clock::now())
    }

    /// A `Pet` by a stroke on `region`. Nothing holds the region afterwards.
    /// If only the slow rule recognized it and it is refused, the log says
    /// nothing, because that would show a hand moving over her.
    pub(crate) fn admit_stroke(
        &mut self,
        slow_stroke: bool,
        region: TouchRegion,
        host: Admission,
        resolve: &mut ReactionResolver<'_>,
        now: Instant,
    ) -> Result<AdmitOutcome, HostError> {
        let hand = ByHand {
            slow_stroke,
            region,
        };
        self.request(Command::Pet, ActionOrigin::Stroke, host, resolve, now, hand)
    }

    /// A `Poke` by a click on `region`. Nothing holds the region afterwards.
    pub(crate) fn admit_click(
        &mut self,
        region: TouchRegion,
        host: Admission,
        resolve: &mut ReactionResolver<'_>,
        now: Instant,
    ) -> Result<AdmitOutcome, HostError> {
        let hand = ByHand {
            region,
            ..ByHand::default()
        };
        self.request(Command::Poke, ActionOrigin::Click, host, resolve, now, hand)
    }

    /// The one question about a click, for a character with a rule that needs it.
    pub(crate) fn region_of_click(
        &self,
        presenter: &dyn crate::direct::Presenter,
        pixel: [i32; 2],
    ) -> Result<TouchRegion, HostError> {
        if !self.capabilities.poke_regions {
            return Ok(TouchRegion::Unavailable);
        }
        crate::direct::ask_region(presenter, pixel, self.capabilities.regions)
    }

    /// Whether where she is stroked matters. Only then is any of the way kept.
    pub(crate) fn pets_by_place(&self) -> bool {
        self.capabilities.pet_regions
    }

    /// The one question about a recognized stroke, for such a character.
    pub(crate) fn region_of_stroke(
        &self,
        presenter: &dyn crate::direct::Presenter,
        middle: [i32; 2],
    ) -> Result<TouchRegion, HostError> {
        if !self.pets_by_place() {
            return Ok(TouchRegion::Unavailable);
        }
        crate::direct::ask_region(presenter, middle, self.capabilities.regions)
    }

    /// Two-phase admission: admissibility, then at most one resolver call,
    /// then atomic commitment of the action, selection and cooldown.
    pub(crate) fn admit_at(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
        resolve: &mut ReactionResolver<'_>,
        now: Instant,
    ) -> Result<AdmitOutcome, HostError> {
        self.request(command, origin, host, resolve, now, ByHand::default())
    }

    fn request(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
        resolve: &mut ReactionResolver<'_>,
        now: Instant,
        ByHand {
            slow_stroke,
            region,
        }: ByHand,
    ) -> Result<AdmitOutcome, HostError> {
        let source = origin.label();
        if let Err(reason) = self.validate(command, origin, host) {
            if !slow_stroke {
                reject(source, reason);
            }
            return Ok(AdmitOutcome::Rejected(reason));
        }
        let trigger = match command {
            Command::Pet => Some(ReactionTrigger::Pet),
            Command::Poke => Some(ReactionTrigger::Poke),
            Command::IdleCue => Some(ReactionTrigger::IdleCue),
            _ => None,
        };
        let reaction = match trigger {
            Some(trigger) if self.capabilities.reactions => {
                let ctx = ReactionContext {
                    posture: self.posture.reaction(),
                    facing: self.planned.facing,
                    ground: host.ground,
                    origin: origin.reaction(),
                    channels: self.available_channels(),
                    slow_stroke,
                    region,
                };
                let seed = self.next_reaction_seed();
                let cooldowns = &self.cooldowns;
                let active = |id: ReactionRuleId| cooldowns.get(&id).is_some_and(|&end| now < end);
                let resolved = match resolve(trigger, ctx, seed, &active)? {
                    ReactionResolution::Resolved(resolved) => resolved,
                    ReactionResolution::Overlays(resolved) => {
                        if slow_stroke
                            || !resolved.valid(self.capabilities.overlay_channels, ctx.channels)
                            || active(resolved.rule_id)
                        {
                            return Err(format!("Invalid resolved overlays {resolved:?}").into());
                        }
                        return self.express(command, origin, &resolved, now);
                    }
                    unresolved => {
                        if command == Command::IdleCue {
                            return self.noop(command, origin);
                        }
                        let reason = match unresolved {
                            ReactionResolution::OnCooldown => Rejection::OnCooldown,
                            ReactionResolution::Busy => Rejection::Busy,
                            _ => Rejection::Unsupported,
                        };
                        if !slow_stroke {
                            reject(source, reason);
                        }
                        return Ok(AdmitOutcome::Rejected(reason));
                    }
                };
                let petting = Petting::new(&resolved, origin);
                if resolved.sustain.is_some() && command != Command::Pet
                    || petting.is_some() && !self.capabilities.sustained_pet
                    || slow_stroke && !resolved.sustain.is_some_and(|s| s.slow_strokes)
                    || resolved.duration.is_zero()
                    || resolved.duration > MAX_REACTION_DURATION
                    || resolved.cooldown > MAX_REACTION_COOLDOWN
                    || !resolved.transitions.valid()
                    || resolved
                        .sustain
                        .is_some_and(|s| !s.valid(resolved.duration))
                    || !resolved.channels.within(self.capabilities.overlay_channels)
                    || resolved
                        .rule_id
                        .is_some_and(|id| id.0 >= MAX_REACTION_RULES || active(id))
                {
                    return Err(format!("Invalid resolved reaction {resolved:?}").into());
                }
                Some(resolved)
            }
            // Legacy presenters: Pet keeps the bound pose; IdleCue is quiet.
            Some(ReactionTrigger::IdleCue) => return self.noop(command, origin),
            _ => None,
        };
        let walking = self.walking();
        let facing = self.planned.facing;
        let stationary = self.posture.pose();
        let (pose, facing, view, phase, action) = match command {
            Command::Walk(target) if target != host.origin => {
                let (next_facing, next_view) = heading(host.origin, target, facing, host.ground);
                let walk = Walk::new(host.origin, target, next_facing, next_view);
                if self.posture == Posture::Sitting {
                    (
                        self.toward(Posture::Standing),
                        facing,
                        View::Front,
                        Duration::ZERO,
                        Action::Walk(walk),
                    )
                } else {
                    let phase = if walking && self.submitted.pose == Pose::Walk {
                        self.submitted.phase
                    } else {
                        Duration::ZERO
                    };
                    (
                        Pose::Walk,
                        next_facing,
                        next_view,
                        phase,
                        Action::Walk(walk),
                    )
                }
            }
            Command::Walk(_) | Command::Stop if walking => (
                stationary,
                facing,
                View::Front,
                Duration::ZERO,
                Action::Stop,
            ),
            Command::Turn(requested) if walking || self.submitted.facing != requested => (
                stationary,
                requested,
                View::Front,
                Duration::ZERO,
                Action::Turn,
            ),
            Command::Sit if self.posture == Posture::Standing => (
                self.toward(Posture::Sitting),
                facing,
                View::Front,
                Duration::ZERO,
                Action::Sit,
            ),
            Command::Stand if walking => (
                Pose::Idle,
                facing,
                View::Front,
                Duration::ZERO,
                Action::StandAfterWalk,
            ),
            Command::Stand if self.posture == Posture::Sitting => (
                self.toward(Posture::Standing),
                facing,
                View::Front,
                Duration::ZERO,
                Action::Stand,
            ),
            Command::Pet | Command::Poke | Command::IdleCue if reaction.is_some() => {
                let resolved = reaction.expect("resolved reaction");
                (
                    Pose::Reaction(resolved.handle),
                    facing,
                    View::Front,
                    Duration::ZERO,
                    Action::Reaction {
                        handle: resolved.handle,
                        duration: resolved.duration,
                        petting: Petting::new(&resolved, origin),
                    },
                )
            }
            Command::Pet if slow_stroke => {
                return Ok(AdmitOutcome::Rejected(Rejection::Unsupported))
            }
            Command::Pet => (Pose::Pet, facing, View::Front, Duration::ZERO, Action::Pet),
            _ => return self.noop(command, origin),
        };
        let unchanged_walk = pose == Pose::Walk
            && self.planned.id == self.submitted.id
            && (
                self.submitted.pose,
                self.submitted.facing,
                self.submitted.view,
            ) == (pose, facing, view);
        let cooldown_end = match reaction {
            Some(ResolvedReaction {
                rule_id: Some(rule),
                cooldown,
                ..
            }) => cooldown_end(rule, cooldown, now)?,
            _ => None,
        };
        let id = self.next_action_id()?;
        if !unchanged_walk {
            // The admitted action is not active yet, so a reaction's duration
            // comes from its own resolution.
            let performance = match reaction {
                Some(resolved) => (
                    Petting::new(&resolved, origin)
                        .map_or(Track::Ends(resolved.duration), |p| p.sustain.track()),
                    resolved.channels,
                    resolved.transitions,
                ),
                None => (
                    self.track(pose),
                    self.pose_channels(pose),
                    self.capabilities.pose_transitions.get(pose),
                ),
            };
            self.select(pose, facing, view, phase, performance, Blend::Ordinary)?;
        }
        self.finish(Terminal::Cancelled("superseded"), now);
        self.restoring = false;
        diagnostic(format_args!("source={source} id={id} Accepted {command:?}"));
        if let Some(resolved) = reaction {
            diagnostic(format_args!(
                "source={source} id={id} Reaction handle={} rule={:?} duration_ns={} cooldown_ms={}",
                resolved.handle.0,
                resolved.rule_id.map(|rule| rule.0),
                resolved.duration.as_nanos(),
                resolved.cooldown.as_millis()
            ));
        }
        self.active = Some(Active {
            id,
            origin,
            command,
            action,
        });
        self.brief |= self.petting().is_some();
        self.start_cooldown(cooldown_end, now);
        Ok(AdmitOutcome::Accepted(id))
    }

    /// Start validated overlays beside whatever the body is doing.
    fn express(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        resolved: &ResolvedOverlays,
        now: Instant,
    ) -> Result<AdmitOutcome, HostError> {
        let end = cooldown_end(resolved.rule_id, resolved.cooldown, now)?;
        let id = self.next_action_id()?;
        self.overlays.start(id, resolved);
        self.start_cooldown(end, now);
        // A stroke still earns the ordinary rest before the next one.
        if origin == ActionOrigin::Stroke {
            self.pet_terminal = Some(now);
        }
        let source = origin.label();
        diagnostic(format_args!("source={source} id={id} Accepted {command:?}"));
        for overlay in resolved.overlays.iter().flatten() {
            diagnostic(format_args!(
                "source={source} id={id} Overlay handle={} channel={} rule={} duration_ms={} cooldown_ms={}",
                overlay.handle.0,
                overlay.channel,
                resolved.rule_id.0,
                overlay.timing.duration().as_millis(),
                resolved.cooldown.as_millis()
            ));
        }
        diagnostic(format_args!("source={source} id={id} Completed"));
        Ok(AdmitOutcome::Expressed(id))
    }

    /// Cooldowns start at admission and are never refunded.
    fn start_cooldown(&mut self, end: Option<(ReactionRuleId, Instant)>, now: Instant) {
        if let Some((rule, end)) = end {
            self.cooldowns.retain(|_, &mut until| now < until);
            self.cooldowns.insert(rule, end);
        }
    }

    pub(crate) fn walking(&self) -> bool {
        matches!(self.current_action(), Some(Action::Walk(_)))
    }

    /// A performance of a flight or its landing, planned or playing.
    pub(crate) fn physical(&self) -> bool {
        matches!(self.planned.pose, Pose::Airborne | Pose::Land)
    }

    pub(crate) fn press_interrupts(&self) -> bool {
        self.walking()
            || self.physical()
            || self
                .active
                .as_ref()
                .is_some_and(|a| a.origin == ActionOrigin::Routine)
    }

    #[cfg(test)]
    pub(crate) fn walk_target(&self) -> Option<Point> {
        match &self.active.as_ref()?.action {
            Action::Walk(walk) => Some(walk.target),
            _ => None,
        }
    }

    pub(crate) fn routine_walk_step(&self) -> Option<(u64, u64)> {
        let active = self.active.as_ref()?;
        match &active.action {
            Action::Walk(walk) if active.origin == ActionOrigin::Routine => {
                Some((active.id, walk.requests))
            }
            _ => None,
        }
    }

    pub(crate) fn routine_ready(&self) -> bool {
        self.active.is_none() && !self.restoring && self.routine_terminal.is_none()
    }

    pub(crate) fn routine_choices(&self) -> (bool, bool) {
        let posture_supported = self.capabilities.posture.is_some();
        (
            self.posture == Posture::Standing,
            posture_supported && (self.posture == Posture::Standing || self.seated_by_routine),
        )
    }

    pub(crate) fn walk_speed(&self) -> Option<f64> {
        self.speed
    }

    /// True for a playing manual Pet or manual reaction (suppresses stroke
    /// recognition); false for a routine IdleCue, which a stroke supersedes.
    pub(crate) fn manual_reaction_active(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| match active.action {
                Action::Pet => true,
                Action::Reaction { .. } => active.origin != ActionOrigin::Routine,
                _ => false,
            })
    }

    fn routine_reaction_active(&self) -> bool {
        self.active.as_ref().is_some_and(|active| {
            active.origin == ActionOrigin::Routine
                && matches!(active.action, Action::Reaction { .. })
        })
    }

    /// Structural routine cue availability for standing and routine-seated posture.
    pub(crate) fn routine_cues(&self) -> (bool, bool) {
        let caps = &self.capabilities;
        (
            caps.reactions && caps.idle_cue_standing,
            caps.reactions && caps.idle_cue_sitting,
        )
    }

    #[cfg(test)]
    pub(crate) fn planned_pose(&self) -> Pose {
        self.planned.pose
    }

    pub(crate) fn pet_terminal(&self) -> Option<Instant> {
        self.pet_terminal
    }

    pub(crate) fn take_routine_terminal(&mut self) -> Option<ActionOutcome> {
        self.routine_terminal.take()
    }

    fn walk(&mut self) -> Option<&mut Walk> {
        match &mut self.active.as_mut()?.action {
            Action::Walk(walk) => Some(walk),
            _ => None,
        }
    }

    pub(crate) fn defer(&mut self, command: Command) {
        debug_assert!(self.deferred.is_none() && self.walking());
        self.deferred = Some((self.active.as_ref().expect("walk action").id, command));
    }

    pub(crate) fn has_deferred(&self) -> bool {
        self.deferred.is_some()
    }

    pub(crate) fn take_deferred(&mut self) -> Option<Command> {
        let (id, command) = self.deferred.take()?;
        if !self.walking() || self.active.as_ref().is_none_or(|active| active.id != id) {
            reject("stdin", "walk retired");
            return None;
        }
        Some(command)
    }

    pub(crate) fn reject_deferred(&mut self, reason: &'static str) {
        if self.deferred.take().is_some() {
            reject("stdin", reason);
        }
    }

    pub(crate) fn interrupt(&mut self, reason: &'static str) -> Result<(), HostError> {
        if self.grip_active() {
            return self.reset_standing(reason);
        }
        self.reject_deferred(reason);
        // Her answer fades with the blend, but no longer knows a hand.
        self.touch.forget_hand();
        if self.active.is_some() {
            self.finish(Terminal::Cancelled(reason), crate::clock::now());
            self.restore(self.posture)?;
        } else if self.physical() {
            self.restore(Posture::Standing)?;
        }
        Ok(())
    }

    pub(crate) fn fail_walk(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.reject_deferred(reason);
        if self.walking() {
            self.finish(Terminal::Failed(reason), crate::clock::now());
            self.restore(self.posture)?;
        }
        Ok(())
    }

    pub(crate) fn clear_grip(&mut self) {
        self.motion = Default::default();
        self.grip = None;
    }
    /// Which way she faces now, whether or not a frame has shown a launch yet.
    pub(crate) fn facing(&self) -> Facing {
        self.launch_facing.unwrap_or(self.submitted.facing)
    }
    pub(crate) fn grip_active(&self) -> bool {
        self.grip.is_some()
    }
    pub(crate) fn exiting(&self) -> bool {
        self.grip.is_some_and(|g| !g.enter)
    }
    pub(crate) fn response_input(&self, t: Duration) -> ([Option<Spring>; 8], u32) {
        self.grip.map_or(([None; 8], 0), |g| {
            (g.held.springs, (g.strength(t) * 1e6).round() as u32)
        })
    }
    // Never inherit the pin of a previous gesture, even on a rapid regrab.
    pub(crate) fn attached(&self) -> bool {
        self.grip.is_some_and(|g| g.enter && g.start.is_some())
    }
    /// Carry her by the hand as chosen, and return the pin for her facing. A
    /// performance that is not declared changes nothing.
    pub(crate) fn acquire(&mut self, held: HeldHandle) -> Result<[i32; 2], HostError> {
        let declared = self.carries().iter().find(|h| h.handle == held).copied();
        let held = declared.ok_or("Unknown Held performance")?;
        let facing = self.facing();
        self.reject_deferred("held");
        self.finish(Terminal::Cancelled("held"), crate::clock::now());
        self.overlays.clear();
        self.reset_touch();
        // One combined cut, including Back and interrupted release sources.
        // The first positive submission supplies the fresh pointer baseline.
        self.motion = Default::default();
        self.grip = Some(GripBlend {
            held,
            enter: true,
            start: None,
        });
        self.restoring = false;
        self.front(Pose::Held(held.handle), facing)?;
        Ok(held.pins[usize::from(facing == Facing::Right)])
    }
    pub(crate) fn release_grip(&mut self) -> Result<(), HostError> {
        self.overlays.clear();
        if !self.attached() {
            return self.reset_standing("early release");
        }
        self.release_into(Pose::Idle)
    }
    /// The fixed release out of an attached Held, whatever `pose` declares.
    fn release_into(&mut self, pose: Pose) -> Result<(), HostError> {
        self.motion.restart();
        if let Some(grip) = &mut self.grip {
            grip.enter = false;
            grip.start = None;
        }
        self.restoring = true;
        self.select(
            pose,
            self.submitted.facing,
            View::Front,
            Duration::ZERO,
            (
                Track::Open,
                self.pose_channels(pose),
                self.capabilities.transitions_of(pose),
            ),
            Blend::Release,
        )
    }
    pub(crate) fn can_fly(&self) -> bool {
        self.throw().is_some()
    }
    pub(crate) fn throw(&self) -> Option<Throw> {
        self.capabilities.physical.airborne.map(|a| a.throw)
    }
    /// Held still belongs to this gesture and the presenter can fly. Neither a
    /// carry nor an entering grip alone proves it: a reset can end one of them.
    pub(crate) fn throwable(&self) -> bool {
        self.can_fly()
            && self.grip.is_some_and(|grip| grip.enter)
            && matches!(self.planned.pose, Pose::Held(_))
    }
    /// Replace Held with Airborne, facing the measured horizontal displacement
    /// `dx`. Zero keeps her facing. Like an early release, a throw before any
    /// submitted Held frame is one combined cut, and so is one that turns her.
    pub(crate) fn launch(&mut self, dx: i32) -> Result<Facing, HostError> {
        debug_assert!(self.throwable());
        self.overlays.clear();
        self.posture = Posture::Standing;
        self.seated_by_routine = false;
        let facing = match dx.signum() {
            -1 => Facing::Left,
            1 => Facing::Right,
            _ => self.facing(),
        };
        self.launch_facing = Some(facing);
        // Only the facing on screen can blend.
        if self.attached() && facing == self.submitted.facing {
            self.release_into(Pose::Airborne)?;
            return Ok(facing);
        }
        self.clear_grip();
        self.pending_hard_cut = true;
        self.transition = None;
        self.front(Pose::Airborne, facing)?;
        self.restoring = true;
        Ok(facing)
    }
    /// The flight landed. `restoring` stays set, so nothing but a press can
    /// replace Land before Idle has returned.
    pub(crate) fn land(&mut self) -> Result<(), HostError> {
        let pose = if self.capabilities.physical.land.is_some() {
            Pose::Land
        } else {
            Pose::Idle
        };
        self.front(pose, self.facing())?;
        self.restoring = true;
        Ok(())
    }
    pub(crate) fn reset_standing(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.reject_deferred(reason);
        self.finish(Terminal::Cancelled(reason), crate::clock::now());
        self.clear_grip();
        // Set before and apart from selection: an already pending restoration
        // is reused without selecting again, and must lose its blend too.
        self.pending_hard_cut = true;
        self.transition = None;
        self.overlays.clear();
        self.reset_touch();
        self.restore(Posture::Standing)
    }

    fn restore(&mut self, posture: Posture) -> Result<(), HostError> {
        if !self.restoring || self.planned.pose != posture.pose() {
            self.front(posture.pose(), self.facing())?;
            self.restoring = true;
        }
        Ok(())
    }

    fn finite_duration(&self, pose: Pose) -> Option<Duration> {
        match pose {
            Pose::SitDown => self
                .capabilities
                .posture
                .and_then(|posture| posture.sit_down),
            Pose::StandUp => self
                .capabilities
                .posture
                .and_then(|posture| posture.stand_up),
            Pose::Pet => self.capabilities.pet,
            Pose::Land => self.capabilities.physical.land.map(|land| land.duration),
            Pose::Reaction(handle) => match self.current_action() {
                Some(&Action::Reaction {
                    handle: active,
                    duration,
                    ..
                }) if active == handle => Some(duration),
                _ => None,
            },
            _ => None,
        }
    }

    fn track(&self, pose: Pose) -> Track {
        match self.petting() {
            Some(petting) if petting.hold == Hold::Looping && pose == self.planned.pose => {
                petting.sustain.track()
            }
            _ => self.finite_duration(pose).map_or(Track::Open, Track::Ends),
        }
    }

    fn petting(&self) -> Option<Petting> {
        match self.current_action() {
            Some(&Action::Reaction { petting, .. }) => petting,
            _ => None,
        }
    }

    fn petting_mut(&mut self) -> Option<&mut Petting> {
        match &mut self.active.as_mut()?.action {
            Action::Reaction { petting, .. } => petting.as_mut(),
            _ => None,
        }
    }

    /// The limits of the sustained Pet that is playing and what keeps it going.
    /// `None` once she has begun to go back to her posture.
    pub(crate) fn sustained(&self) -> Option<(Sustain, Hold)> {
        self.petting()
            .filter(|_| matches!(self.planned.pose, Pose::Reaction(_)))
            .map(|petting| (petting.sustain, petting.hold))
    }

    /// The hand is gone or, with `spent`, its time is up. This is no
    /// interruption: the action lasts until her posture is back.
    pub(crate) fn leave(&mut self, spent: bool) -> Result<(), HostError> {
        let Some(petting) = self.petting_mut().filter(|p| p.hold == Hold::Looping) else {
            return Ok(());
        };
        petting.hold = if spent { Hold::Spent } else { Hold::Leaving };
        let Petting { sustain, shown, .. } = *petting;
        self.touch.forget_hand();
        match sustain.exit.filter(|_| shown) {
            Some(exit) => self.within(exit, sustain),
            None => {
                self.front(self.posture.pose(), self.planned.facing)?;
                self.leave_untold();
                Ok(())
            }
        }
    }

    /// She was leaving, and a new contact brings her back. Its limits, or `None`
    /// if there is nothing to come back to.
    pub(crate) fn resume(&mut self) -> Result<Option<Sustain>, HostError> {
        if !matches!(self.sustained(), Some((_, Hold::Leaving))) {
            return Ok(None);
        }
        let petting = self.petting_mut().expect("sustained");
        petting.hold = Hold::Looping;
        petting.since = None;
        let sustain = petting.sustain;
        self.within(sustain.loop_start, sustain)?;
        Ok(Some(sustain))
    }

    /// Go to another place in the same performance.
    fn within(&mut self, phase: Duration, sustain: Sustain) -> Result<(), HostError> {
        let Selection { pose, facing, .. } = self.planned;
        let transitions = PerformanceTransitions {
            entry_ms: None,
            exit_ms: self.planned_exit_ms,
        };
        let performance = (self.track(pose), self.planned_channels, transitions);
        let blend = Blend::Within(sustain.blend_ms);
        self.select(pose, facing, View::Front, phase, performance, blend)?;
        self.leave_untold();
        Ok(())
    }

    /// The log says nothing about the selection just planned.
    fn leave_untold(&mut self) {
        let id = self.planned.id;
        if self.untold.end != id {
            self.untold.start = id;
        }
        self.untold.end = id + 1;
    }

    pub(crate) fn telling(&self, selection: &Selection) -> Telling {
        if self.untold.contains(&selection.id) {
            Telling::Nothing
        } else if self.petting().is_some() && matches!(selection.pose, Pose::Reaction(_)) {
            Telling::Begins
        } else if self.brief {
            Telling::Brief
        } else {
            Telling::Everything
        }
    }

    /// Whether a hand can keep her going at all.
    pub(crate) fn sustains(&self) -> bool {
        self.capabilities.sustained_pet
    }

    /// Whether a slow stroke can start something in the posture she has.
    pub(crate) fn seeks_slow(&self) -> bool {
        match self.posture {
            Posture::Standing => self.capabilities.slow_stroke_standing,
            Posture::Sitting => self.capabilities.slow_stroke_sitting,
        }
    }

    pub(crate) fn close(&mut self, fatal: bool) {
        self.reset_touch();
        self.reject_deferred("owner closing");
        self.finish(
            if fatal {
                Terminal::Failed("owner error")
            } else {
                Terminal::Cancelled("owner closing")
            },
            crate::clock::now(),
        );
    }

    pub(crate) fn sample(
        &self,
        pose_time: Duration,
        delta: Duration,
    ) -> Result<Selection, HostError> {
        if delta.is_zero() {
            return Ok(self.submitted);
        }
        let mut sample = self.planned;
        let elapsed = match self.started_at {
            Some(started) => pose_time
                .checked_sub(started)
                .ok_or("Direct selection clock reversed")?,
            // Refused and late frames before the first commit charge nothing.
            None => Duration::ZERO,
        };
        sample.phase = sample
            .phase
            .checked_add(elapsed)
            .ok_or("Direct selection phase exhausted")?;
        sample.phase = self.track(sample.pose).at(sample.phase);
        if let Some(transition) = &self.transition {
            let incoming = PoseLeaf {
                pose: sample.pose,
                phase: sample.phase,
            };
            sample.transition = transition.expression(incoming, elapsed, pose_time)?;
        }
        if let Some(g) = self.grip {
            let a = g.strength(pose_time);
            if a > 0. {
                sample.pin = Some(HeldPin {
                    held: g.held.handle,
                    strength: (a * a * 1e6).round() as u32,
                });
            }
        }
        sample.overlays = self.overlays.sample(pose_time)?;
        Ok(sample)
    }

    pub(crate) fn returned(
        &mut self,
        selection: Selection,
        pose_time: Duration,
        now: Instant,
    ) -> Result<(), HostError> {
        // First, so a successor selected below sees what this frame showed.
        self.overlays.returned(&selection.overlays, pose_time)?;
        self.attention.commit(pose_time);
        self.touch.commit(pose_time);
        let planned = selection.id == self.planned.id;
        let visible_exit_ms = match selection
            .transition
            .and_then(|expr| expr.zero_weight_source())
        {
            Some(source) => match self.transition.filter(|_| planned) {
                Some(blend) => blend.source_exit_ms,
                None => self.capabilities.transitions_of(source).exit_ms,
            },
            None if planned => self.planned_exit_ms,
            None => self.capabilities.transitions_of(selection.pose).exit_ms,
        };
        // An older frame of a loop that has just ended was still drawn from it.
        let looped = (self.committed.as_ref())
            .map(|shown| shown.track)
            .filter(|track| matches!(track, Track::Loops { .. }))
            .filter(|_| selection.id == self.submitted.id);
        self.committed = Some(Committed {
            pose_time,
            visible_exit_ms,
            track: if planned {
                self.planned_track
            } else {
                looped.unwrap_or_else(|| self.track(selection.pose))
            },
        });
        // Posture changes only below, so a reaction played in this one.
        self.shows_seated = match selection.pose {
            Pose::Sitting => true,
            Pose::Reaction(_) if self.posture == Posture::Sitting => true,
            _ => self.shows_seated && selection.transition.is_some(),
        };
        self.submitted = Selection {
            touch: None,
            ..selection
        };
        // An older frame that shows another facing leaves the launch pending.
        self.launch_facing = self
            .launch_facing
            .filter(|&launched| launched != selection.facing);
        if self.started_at.is_none() {
            self.started_at = Some(pose_time);
        }
        if planned {
            self.pending_hard_cut = false;
            if selection.transition.is_none() {
                self.transition = None;
            }
        }
        if planned {
            self.motion.commit(pose_time);
            if let Some(g) = &mut self.grip {
                g.start.get_or_insert(pose_time);
                if !g.enter && g.strength(pose_time) == 0. {
                    self.clear_grip();
                }
            }
        }
        match selection.pose {
            Pose::Held(_) | Pose::Airborne => {}
            Pose::Land => {
                if planned && self.finite_duration(Pose::Land) == Some(selection.phase) {
                    self.front(Pose::Idle, selection.facing)?;
                }
            }
            Pose::Walk => {
                if let Some(walk) = self.walk() {
                    if walk.eligible_since.is_none() && !walk.arrived {
                        walk.eligible_since = Some(now);
                    }
                }
            }
            Pose::SitDown | Pose::StandUp | Pose::Pet => {
                if self.finite_duration(selection.pose) == Some(selection.phase) {
                    let successor = if selection.pose == Pose::SitDown {
                        Pose::Sitting
                    } else {
                        Pose::Idle
                    };
                    self.front(successor, selection.facing)?;
                }
            }
            Pose::Reaction(handle) => {
                // Only the reaction's own planned selection completes it; a
                // lagging superseded frame never does.
                let complete = matches!(
                    self.current_action(),
                    Some(&Action::Reaction { handle: active, duration, .. })
                        if active == handle && selection.phase == duration
                ) && selection.id == self.planned.id;
                if complete {
                    let untold = self.petting().is_some();
                    self.front(self.posture.pose(), selection.facing)?;
                    if untold {
                        self.leave_untold();
                    }
                } else if let Some(petting) = self.petting_mut().filter(|_| planned) {
                    petting.shown = true;
                    let since = *petting.since.get_or_insert(pose_time);
                    let played = pose_time.saturating_sub(since);
                    if petting.sustain.max.is_some_and(|max| played >= max) {
                        self.leave(true)?;
                    }
                }
            }
            Pose::Idle | Pose::Sitting => {
                self.posture = if selection.pose == Pose::Idle {
                    Posture::Standing
                } else {
                    Posture::Sitting
                };
                if self.posture == Posture::Standing {
                    self.seated_by_routine = false;
                } else if let Some(active) =
                    self.active.as_ref().filter(|a| a.command == Command::Sit)
                {
                    self.seated_by_routine = active.origin == ActionOrigin::Routine;
                }
                self.restoring = false;
                if let Some((facing, view)) = self
                    .walk()
                    .filter(|walk| !walk.arrived)
                    .map(|walk| (walk.facing, walk.view))
                {
                    let channels = self.pose_channels(Pose::Walk);
                    self.select(
                        Pose::Walk,
                        facing,
                        view,
                        Duration::ZERO,
                        (
                            Track::Open,
                            channels,
                            self.capabilities.pose_transitions.walk,
                        ),
                        Blend::Ordinary,
                    )?;
                } else {
                    self.finish(Terminal::Completed, now);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn confirmed(&mut self, origin: Point, now: Instant) {
        let id = self.active.as_ref().map(|active| active.id);
        if let Some(walk) = self.walk() {
            walk.confirmations += 1;
            if walk.target == origin {
                walk.arrived = true;
                diagnostic(format_args!(
                    "id={} ArrivalConfirmed {origin}",
                    id.expect("walk ID")
                ));
            } else {
                walk.eligible_since = Some(now);
            }
        }
    }

    pub(crate) fn settle_arrival(&mut self) -> Result<(), HostError> {
        if self.planned.pose == Pose::Walk && self.walk().is_some_and(|walk| walk.arrived) {
            self.front(Pose::Idle, self.planned.facing)?;
        }
        Ok(())
    }

    pub(crate) fn deadline(&mut self) -> Option<Instant> {
        let period = self.period;
        Some(self.walk()?.eligible_since? + period)
    }

    pub(crate) fn step(&mut self, origin: Point, now: Instant) -> Option<Point> {
        let (period, speed) = (self.period, self.speed?);
        let walk = self.walk()?;
        let target = walk.step(origin, now, period, speed)?;
        walk.requests += 1;
        Some(target)
    }
}

fn cooldown_end(
    rule: ReactionRuleId,
    cooldown: Duration,
    now: Instant,
) -> Result<Option<(ReactionRuleId, Instant)>, HostError> {
    if cooldown.is_zero() {
        return Ok(None);
    }
    let end = now
        .checked_add(cooldown)
        .ok_or("Reaction cooldown exceeds the monotonic clock")?;
    Ok(Some((rule, end)))
}

pub(crate) fn reject(source: &str, reason: impl std::fmt::Debug) {
    diagnostic(format_args!("source={source} Rejected {reason:?}"));
}

#[cfg(test)]
#[path = "probe_tests/transition_tests.rs"]
mod transition_tests;

#[cfg(test)]
#[path = "probe_tests/overlay_tests.rs"]
mod overlay_tests;

#[cfg(test)]
#[path = "probe_tests/capability_tests.rs"]
mod capability_tests;

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(20);
    const FINITE: Duration = Duration::from_millis(100);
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
        transitions: false,
        overlay_channels: 0,
        pose_transitions: crate::direct::PoseTransitions::NONE,
        pose_channels: PoseChannels::NONE,
        physical: crate::direct::Physical::NONE,
        attention: None,
        regions: 0,
        poke_regions: false,
        pet_regions: false,
    };

    fn host(origin: Point) -> Admission {
        Admission {
            origin,
            bounds: ValidOriginBounds::new(-100, 100, -100, 100),
            ground: false,
            paused: false,
            ready: true,
        }
    }

    fn returned(intent: &mut Intentional, time: Duration) -> Selection {
        let selection = intent.sample(time, PERIOD).unwrap();
        intent.returned(selection, time, Instant::now()).unwrap();
        selection
    }

    fn sit(intent: &mut Intentional, host: Admission) {
        intent
            .admit(
                Command::Sit,
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        assert_eq!(returned(intent, PERIOD).pose, Pose::SitDown);
        let endpoint = returned(intent, PERIOD + FINITE);
        assert_eq!((endpoint.pose, endpoint.phase), (Pose::SitDown, FINITE));
        assert_eq!(intent.posture, Posture::Standing);
        assert_eq!(returned(intent, PERIOD * 2 + FINITE).pose, Pose::Sitting);
        assert_eq!(intent.posture, Posture::Sitting);
        assert!(intent.active.is_none());
    }

    #[test]
    fn only_a_launch_outlives_its_unshown_facing() {
        let host = host(Point::new(0, 0));
        let right = Command::Walk(Point::new(50, 0));
        let admit = |intent: &mut Intentional, command| {
            let admitted = intent.admit(command, ActionOrigin::Developer, host, &mut no_reactions);
            assert!(matches!(admitted, Ok(AdmitOutcome::Accepted(_))));
        };
        // An interrupted walk or turn that no frame has shown returns to the
        // submitted facing, exactly as before flights.
        for command in [right, Command::Turn(Facing::Right)] {
            let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
            assert_eq!(returned(&mut intent, PERIOD).facing, Facing::Left);
            admit(&mut intent, command);
            assert_eq!(intent.planned.facing, Facing::Right);
            intent.reset_standing("test").unwrap();
            assert_eq!(intent.planned.facing, Facing::Left);
        }
        // A facing chosen after a launch replaces the launch's own, even where
        // it equals the submitted one.
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        returned(&mut intent, PERIOD);
        intent.launch_facing = Some(Facing::Right);
        assert_eq!(intent.facing(), Facing::Right);
        admit(&mut intent, Command::Walk(Point::new(-50, 0)));
        assert_eq!(intent.launch_facing, None);
        intent.reset_standing("test").unwrap();
        assert_eq!(intent.planned.facing, Facing::Left);
    }

    #[test]
    fn popup_noop_and_rejection_leave_restoration_and_routine_terminal_intact() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        let AdmitOutcome::Accepted(id) = intent
            .admit(Command::Sit, ActionOrigin::Routine, host, &mut no_reactions)
            .unwrap()
        else {
            panic!("routine Sit should start")
        };
        returned(&mut intent, PERIOD);
        intent.interrupt("press").unwrap();
        assert!(matches!(
            intent
                .admit(Command::Stand, ActionOrigin::Popup, host, &mut no_reactions)
                .unwrap(),
            AdmitOutcome::NoOp(_)
        ));
        assert!(intent.restoring);
        assert_eq!(
            intent
                .admit(Command::Sit, ActionOrigin::Routine, host, &mut no_reactions)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Busy)
        );
        assert!(matches!(
            intent
                .admit(Command::Pet, ActionOrigin::Popup, host, &mut no_reactions)
                .unwrap(),
            AdmitOutcome::Accepted(_)
        ));
        assert!(!intent.restoring);
        assert_eq!(intent.take_routine_terminal().unwrap().id, id);
        assert!(intent.take_routine_terminal().is_none());
        assert!(!intent.seated_by_routine);
        assert_eq!(intent.pet_terminal(), None);
        intent.interrupt("hide").unwrap();
        let cancelled = intent.pet_terminal().unwrap();
        intent.interrupt("hide").unwrap();
        assert_eq!(intent.pet_terminal(), Some(cancelled));
    }

    #[test]
    fn routine_sitting_survives_unreturned_stand_and_unsafe_physical_reset_stays_busy() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        intent
            .admit(Command::Sit, ActionOrigin::Routine, host, &mut no_reactions)
            .unwrap();
        returned(&mut intent, PERIOD);
        returned(&mut intent, PERIOD + FINITE);
        assert!(!intent.seated_by_routine);
        returned(&mut intent, PERIOD * 2 + FINITE);
        assert!(intent.seated_by_routine);
        assert_eq!(
            intent.take_routine_terminal().unwrap().terminal,
            Terminal::Completed
        );
        intent
            .admit(
                Command::Stand,
                ActionOrigin::Routine,
                host,
                &mut no_reactions,
            )
            .unwrap();
        intent.interrupt("press").unwrap();
        assert_eq!(
            intent
                .admit(Command::Pet, ActionOrigin::Popup, host, &mut no_reactions)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Unsupported)
        );
        assert!(intent.restoring);
        assert_eq!(
            returned(&mut intent, PERIOD * 3 + FINITE).pose,
            Pose::Sitting
        );
        assert!(intent.seated_by_routine);
        intent.reset_standing("drag").unwrap();
        assert_eq!(
            intent
                .admit(Command::Stand, ActionOrigin::Popup, host, &mut no_reactions)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Busy)
        );
        assert!(intent.seated_by_routine);
        assert_eq!(returned(&mut intent, PERIOD * 4 + FINITE).pose, Pose::Idle);
        assert!(!intent.seated_by_routine);
    }

    #[test]
    fn failed_prerequisite_or_interrupted_endpoint_preserves_committed_posture() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        intent
            .admit(
                Command::Sit,
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        returned(&mut intent, PERIOD);
        returned(&mut intent, FINITE + PERIOD);
        assert_eq!(intent.planned.pose, Pose::Sitting);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        let id = intent.active.as_ref().unwrap().id;
        // Stop is a genuine no-op and must leave the transition active.
        intent
            .admit(
                Command::Stop,
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        assert_eq!(intent.active.as_ref().unwrap().id, id);
        intent.interrupt("layout").unwrap();
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, FINITE + PERIOD * 2).pose, Pose::Idle);
        assert_eq!(intent.posture, Posture::Standing);

        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        sit(&mut intent, host);
        let walk = Command::Walk(Point::new(15, -40));
        intent
            .admit(walk, ActionOrigin::Developer, host, &mut no_reactions)
            .unwrap();
        assert_eq!(
            returned(&mut intent, FINITE + PERIOD * 3).pose,
            Pose::StandUp
        );
        assert!(intent.deadline().is_none());
        assert_eq!(
            intent.validate(Command::Turn(Facing::Left), ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        returned(&mut intent, FINITE * 2 + PERIOD * 3);
        assert_eq!(intent.posture, Posture::Sitting);
        intent
            .admit(
                Command::Stop,
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(
            returned(&mut intent, FINITE * 2 + PERIOD * 4).pose,
            Pose::Sitting
        );
        assert!(intent.active.is_none());
        assert!(intent.deadline().is_none());
    }

    #[test]
    fn seated_walk_commits_standing_before_returning_walk_and_arming_motion() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        sit(&mut intent, host);
        let zero = Command::Walk(host.origin);
        intent
            .admit(zero, ActionOrigin::Developer, host, &mut no_reactions)
            .unwrap();
        assert_eq!(intent.posture, Posture::Sitting);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Unsupported)
        );
        intent
            .admit(
                Command::Walk(Point::new(20, -45)),
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        returned(&mut intent, FINITE + PERIOD * 3);
        returned(&mut intent, FINITE * 2 + PERIOD * 3);
        assert_eq!(intent.posture, Posture::Sitting);
        assert!(intent.deadline().is_none());
        assert_eq!(
            returned(&mut intent, FINITE * 2 + PERIOD * 4).pose,
            Pose::Idle
        );
        assert_eq!(intent.posture, Posture::Standing);
        assert!(intent.deadline().is_none());
        let gait = returned(&mut intent, FINITE * 2 + PERIOD * 5);
        assert_eq!(
            (gait.pose, gait.facing, gait.view),
            (Pose::Walk, Facing::Right, View::Back)
        );
        assert!(intent.deadline().is_some());
    }

    #[test]
    fn retained_sample_and_retry_leave_reaction_pending_until_endpoint_and_idle_return() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        intent
            .admit(
                Command::Pet,
                ActionOrigin::Developer,
                host,
                &mut no_reactions,
            )
            .unwrap();
        assert_eq!(
            intent.sample(PERIOD, Duration::ZERO).unwrap(),
            Selection::default()
        );
        let attempted = intent.sample(PERIOD, PERIOD).unwrap();
        // No returned receipt for a retry.
        assert_eq!(intent.sample(PERIOD * 2, PERIOD).unwrap(), attempted);
        assert_eq!(returned(&mut intent, PERIOD * 2), attempted);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(
            intent.validate(Command::Poke, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, PERIOD * 2 + FINITE).phase, FINITE);
        assert!(intent.active.is_some());
        assert_eq!(
            intent
                .sample(PERIOD * 2 + FINITE, Duration::ZERO)
                .unwrap()
                .pose,
            Pose::Pet
        );
        assert_eq!(returned(&mut intent, PERIOD * 3 + FINITE).pose, Pose::Idle);
        assert!(intent.active.is_none());
        assert_eq!(
            intent.validate(Command::Poke, ActionOrigin::Developer, host),
            Err(Rejection::Unsupported)
        );
    }

    #[test]
    fn physical_standing_reset_overrides_seated_posture_and_waits_for_pose_and_geometry() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        sit(&mut intent, host);
        intent.reset_standing("ground fall").unwrap();
        intent.interrupt("hidden").unwrap();
        assert_eq!(intent.posture, Posture::Sitting);
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, FINITE + PERIOD * 4).pose, Pose::Idle);
        assert_eq!(intent.posture, Posture::Standing);
        assert_eq!(
            intent.validate(
                Command::Stop,
                ActionOrigin::Developer,
                Admission {
                    ready: false,
                    ..host
                }
            ),
            Err(Rejection::Busy)
        );
        assert!(intent
            .validate(Command::Pet, ActionOrigin::Developer, host)
            .is_ok());
    }

    #[test]
    fn invalid_retarget_preserves_action_and_valid_retarget_recomputes_leg_from_confirmed_origin() {
        let start = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        intent
            .admit(
                Command::Walk(Point::new(60, -1)),
                ActionOrigin::Developer,
                start,
                &mut no_reactions,
            )
            .unwrap();
        returned(&mut intent, PERIOD);
        let gait = returned(&mut intent, PERIOD * 2);
        let original_id = intent.active.as_ref().unwrap().id;
        intent
            .admit(
                Command::Walk(Point::new(101, 0)),
                ActionOrigin::Developer,
                start,
                &mut no_reactions,
            )
            .unwrap();
        assert_eq!(intent.active.as_ref().unwrap().id, original_id);
        let settled = host(Point::new(10, 0));
        intent
            .admit(
                Command::Walk(Point::new(10, -60)),
                ActionOrigin::Developer,
                settled,
                &mut no_reactions,
            )
            .unwrap();
        assert_ne!(intent.active.as_ref().unwrap().id, original_id);
        assert_eq!(intent.sample(PERIOD * 2, Duration::ZERO).unwrap(), gait);
        assert!(intent.deadline().is_none());
        let retarget = returned(&mut intent, PERIOD * 3);
        assert_eq!(
            (retarget.facing, retarget.view, retarget.phase),
            (Facing::Right, View::Back, gait.phase)
        );
        assert_eq!(intent.walk().unwrap().start, settled.origin);
        intent
            .admit(
                Command::Turn(Facing::Right),
                ActionOrigin::Developer,
                settled,
                &mut no_reactions,
            )
            .unwrap();
        assert!(!intent.walking());
        assert_eq!(
            intent.validate(Command::Sit, ActionOrigin::Developer, settled),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, PERIOD * 4).pose, Pose::Idle);
        assert!(intent.active.is_none());
    }

    #[test]
    fn heading_uses_wide_leg_differences_and_keeps_vertical_side() {
        let origin = Point::new(-10, -10);
        for (target, ground, expected) in [
            (Point::new(5, -25), false, (Facing::Right, View::Front)),
            (Point::new(5, -26), false, (Facing::Right, View::Back)),
            (Point::new(-10, -40), false, (Facing::Left, View::Back)),
            (Point::new(5, -26), true, (Facing::Right, View::Front)),
            (
                Point::new(i32::MAX, i32::MIN),
                false,
                (Facing::Right, View::Front),
            ),
        ] {
            assert_eq!(heading(origin, target, Facing::Left, ground), expected);
        }
    }

    #[test]
    fn trajectory_accumulates_fractional_progress_and_excludes_confirmation_delay() {
        let now = Instant::now();
        let start = Point::new(-10, -10);
        let target = Point::new(-6, -7);
        let mut walk = Walk::new(start, target, Facing::Right, View::Front);
        walk.eligible_since = Some(now);
        let mut confirmed = start;
        for turn in 1..30 {
            let tick = now + PERIOD * turn;
            if let Some(point) = walk.step(confirmed, tick, PERIOD, 15.0) {
                assert!(point.x >= confirmed.x && point.y >= confirmed.y);
                assert!(point.x <= target.x && point.y <= target.y);
                assert_eq!(
                    walk.step(confirmed, tick + Duration::from_secs(5), PERIOD, 15.0),
                    None
                );
                if point == target {
                    return;
                }
                confirmed = point;
                walk.eligible_since = Some(tick);
            }
        }
        panic!("fractional trajectory did not arrive");
    }

    #[test]
    fn stalled_owner_turn_caps_motion_and_arrives_exactly_on_a_short_leg() {
        let now = Instant::now();
        let start = Point::new(-10, -10);
        let mut walk = Walk::new(start, Point::new(30, 20), Facing::Right, View::Front);
        walk.eligible_since = Some(now);
        assert_eq!(
            walk.step(start, now + PERIOD * 10, PERIOD, 125.0),
            Some(Point::new(-6, -7))
        );
        let target = Point::new(-9, -9);
        let mut short = Walk::new(start, target, Facing::Right, View::Front);
        short.eligible_since = Some(now);
        assert_eq!(short.step(start, now + PERIOD, PERIOD, 125.0), Some(target));
    }

    // --- S5-A Q1: data-driven reactions -------------------------------------

    use std::cell::RefCell;
    use std::collections::VecDeque;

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
    const COOLDOWN: Duration = Duration::from_secs(5);

    type Call = (ReactionTrigger, ReactionContext, u64, Vec<u32>);

    /// Scripted presenter resolver recording every call and the cooldown
    /// predicate it observed for rule IDs 0..64.
    struct Script {
        answers: RefCell<VecDeque<Result<ReactionResolution, &'static str>>>,
        calls: RefCell<Vec<Call>>,
    }

    impl Script {
        fn new(answers: impl IntoIterator<Item = ReactionResolution>) -> Self {
            Self {
                answers: RefCell::new(answers.into_iter().map(Ok).collect()),
                calls: RefCell::new(Vec::new()),
            }
        }

        fn resolver(
            &self,
        ) -> impl FnMut(
            ReactionTrigger,
            ReactionContext,
            u64,
            &dyn Fn(ReactionRuleId) -> bool,
        ) -> Result<ReactionResolution, HostError>
               + '_ {
            |trigger, ctx, seed, cooling| {
                let active = (0..64).filter(|&id| cooling(ReactionRuleId(id))).collect();
                self.calls.borrow_mut().push((trigger, ctx, seed, active));
                self.answers
                    .borrow_mut()
                    .pop_front()
                    .expect("unexpected resolver call")
                    .map_err(Into::into)
            }
        }

        fn calls(&self) -> usize {
            self.calls.borrow().len()
        }

        fn last(&self) -> Call {
            self.calls
                .borrow()
                .last()
                .cloned()
                .expect("a resolver call")
        }
    }

    fn reaction(handle: u32, rule: Option<u32>, cooldown: Duration) -> ReactionResolution {
        ReactionResolution::Resolved(ResolvedReaction {
            handle: ReactionHandle(handle),
            rule_id: rule.map(ReactionRuleId),
            duration: FINITE,
            cooldown,
            transitions: Default::default(),
            channels: ChannelMask::NONE,
            sustain: None,
        })
    }

    fn refuse(
        _: ReactionTrigger,
        _: ReactionContext,
        _: u64,
        _: &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, HostError> {
        panic!("the resolver must not be called")
    }

    /// Return frames until the stationary base pose completes the action.
    fn complete(intent: &mut Intentional, mut time: Duration) -> Duration {
        for _ in 0..8 {
            time += PERIOD;
            let pose = returned(intent, time).pose;
            if intent.active.is_none() {
                assert!(matches!(pose, Pose::Idle | Pose::Sitting));
                return time;
            }
            time += FINITE;
        }
        panic!("action did not complete")
    }

    #[test]
    fn q1_two_phase_resolution_commits_cooldown_only_at_admission_and_never_refunds() {
        let host = host(Point::new(0, 0));
        let t0 = Instant::now();
        let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 7);
        let script = Script::new([
            reaction(4, Some(3), COOLDOWN),
            ReactionResolution::OnCooldown,
            ReactionResolution::NoMatch,
            reaction(2, Some(3), COOLDOWN),
        ]);
        let mut resolve = script.resolver();
        // Inadmissible: no resolver call, no seed advance, no cooldown.
        let seed = intent.reaction_seed;
        let busy = Admission {
            ready: false,
            ..host
        };
        assert_eq!(
            intent
                .admit_at(
                    Command::Poke,
                    ActionOrigin::Developer,
                    busy,
                    &mut resolve,
                    t0
                )
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Busy)
        );
        assert_eq!((script.calls(), intent.reaction_seed), (0, seed));
        assert!(intent.cooldowns.is_empty());
        // Admission resolves once, then commits action, selection and cooldown.
        assert!(matches!(
            intent
                .admit_at(
                    Command::Poke,
                    ActionOrigin::Developer,
                    host,
                    &mut resolve,
                    t0
                )
                .unwrap(),
            AdmitOutcome::Accepted(_)
        ));
        let (trigger, ctx, _, cooling) = script.last();
        assert_eq!(trigger, ReactionTrigger::Poke);
        assert_eq!(
            ctx,
            ReactionContext {
                posture: ReactionPosture::Standing,
                facing: Facing::Left,
                ground: false,
                origin: ReactionOrigin::Developer,
                channels: ChannelMask::NONE,
                slow_stroke: false,
                region: Default::default(),
            }
        );
        assert!(cooling.is_empty());
        assert_eq!(intent.planned.pose, Pose::Reaction(ReactionHandle(4)));
        assert_eq!(intent.cooldowns[&ReactionRuleId(3)], t0 + COOLDOWN);
        // Busy while active: no resolution. Stop is a no-op; other commands busy.
        for (command, origin) in [
            (Command::Pet, ActionOrigin::Popup),
            (Command::Pet, ActionOrigin::Stroke),
            (Command::Poke, ActionOrigin::Click),
        ] {
            assert_eq!(
                intent
                    .admit_at(command, origin, host, &mut resolve, t0)
                    .unwrap(),
                AdmitOutcome::Rejected(Rejection::Busy)
            );
        }
        for command in [
            Command::Walk(Point::new(30, 0)),
            Command::Sit,
            Command::Stand,
            Command::Turn(Facing::Right),
        ] {
            assert_eq!(
                intent.validate(command, ActionOrigin::Developer, host),
                Err(Rejection::Busy)
            );
        }
        let active = intent.active.as_ref().unwrap().id;
        assert!(matches!(
            intent
                .admit_at(
                    Command::Stop,
                    ActionOrigin::Developer,
                    host,
                    &mut resolve,
                    t0
                )
                .unwrap(),
            AdmitOutcome::NoOp(_)
        ));
        assert_eq!(intent.active.as_ref().unwrap().id, active);
        assert_eq!(script.calls(), 1);
        // Cancellation never refunds the cooldown.
        intent.interrupt("press").unwrap();
        assert_eq!(intent.cooldowns[&ReactionRuleId(3)], t0 + COOLDOWN);
        complete(&mut intent, PERIOD);
        // OnCooldown and NoMatch reject without fallback or cooldown change.
        let before = intent.planned;
        let almost = t0 + COOLDOWN - Duration::from_nanos(1);
        for expected in [Rejection::OnCooldown, Rejection::Unsupported] {
            assert_eq!(
                intent
                    .admit_at(
                        Command::Pet,
                        ActionOrigin::Popup,
                        host,
                        &mut resolve,
                        almost
                    )
                    .unwrap(),
                AdmitOutcome::Rejected(expected)
            );
            assert_eq!(script.last().3, vec![3]);
            assert_eq!(intent.planned, before);
            assert!(intent.active.is_none());
            assert_eq!(intent.cooldowns.len(), 1);
        }
        // Expiry is exact on the monotonic clock.
        intent
            .admit_at(
                Command::Pet,
                ActionOrigin::Popup,
                host,
                &mut resolve,
                t0 + COOLDOWN,
            )
            .unwrap();
        assert!(script.last().3.is_empty());
        assert_eq!(intent.active.as_ref().unwrap().command, Command::Pet);
        assert_eq!(intent.cooldowns[&ReactionRuleId(3)], t0 + COOLDOWN * 2);
    }

    #[test]
    fn q1_f01_v3_pet_on_cooldown_or_unmatched_never_plays_the_legacy_pet() {
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 1);
        let script = Script::new([
            ReactionResolution::OnCooldown,
            ReactionResolution::NoMatch,
            ReactionResolution::OnCooldown,
            ReactionResolution::NoMatch,
        ]);
        let mut resolve = script.resolver();
        for (origin, expected) in [
            (ActionOrigin::Stroke, Rejection::OnCooldown),
            (ActionOrigin::Popup, Rejection::Unsupported),
        ] {
            assert_eq!(
                intent
                    .admit_at(Command::Pet, origin, host, &mut resolve, now)
                    .unwrap(),
                AdmitOutcome::Rejected(expected)
            );
            assert_eq!(intent.planned.pose, Pose::Idle);
            assert!(intent.active.is_none() && intent.cooldowns.is_empty());
        }
        // A quiet IdleCue is a no-op on either outcome.
        for _ in 0..2 {
            assert!(matches!(
                intent
                    .admit_at(
                        Command::IdleCue,
                        ActionOrigin::Routine,
                        host,
                        &mut resolve,
                        now
                    )
                    .unwrap(),
                AdmitOutcome::NoOp(_)
            ));
            assert!(intent.active.is_none() && intent.routine_ready());
        }
    }

    #[test]
    fn q1_legacy_presenters_keep_c5_pet_and_never_resolve() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(Some(100.0), PERIOD, CAPS, 1);
        let seed = intent.reaction_seed;
        assert_eq!(
            intent
                .admit(Command::Poke, ActionOrigin::Click, host, &mut refuse)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Unsupported)
        );
        assert!(matches!(
            intent
                .admit(Command::IdleCue, ActionOrigin::Routine, host, &mut refuse)
                .unwrap(),
            AdmitOutcome::NoOp(_)
        ));
        intent
            .admit(Command::Pet, ActionOrigin::Popup, host, &mut refuse)
            .unwrap();
        assert_eq!(intent.planned.pose, Pose::Pet);
        assert!(intent.manual_reaction_active());
        complete(&mut intent, PERIOD);
        sit(&mut intent, host);
        assert_eq!(
            intent
                .admit(Command::Pet, ActionOrigin::Popup, host, &mut refuse)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Unsupported)
        );
        assert_eq!(intent.reaction_seed, seed);
        assert_eq!(
            intent.menu_items(),
            [None, Some(crate::interaction::MenuItem::Stand)]
        );
    }

    #[test]
    fn q1_f02_f10_resolver_errors_and_invalid_resolutions_fail_closed_without_mutation() {
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let invalid = [
            (Duration::ZERO, Duration::ZERO, Some(0)),
            (
                MAX_REACTION_DURATION + Duration::from_nanos(1),
                Duration::ZERO,
                Some(0),
            ),
            (
                FINITE,
                MAX_REACTION_COOLDOWN + Duration::from_millis(1),
                Some(0),
            ),
            (FINITE, Duration::ZERO, Some(MAX_REACTION_RULES)),
            // A presenter cannot select a rule the host is cooling down.
            (FINITE, Duration::ZERO, Some(9)),
        ];
        let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 3);
        intent.cooldowns.insert(ReactionRuleId(9), now + COOLDOWN);
        let before = (intent.planned, intent.cooldowns.clone());
        let failing = Script {
            answers: RefCell::new(VecDeque::from([Err("presenter failed")])),
            calls: RefCell::new(Vec::new()),
        };
        assert!(intent
            .admit_at(
                Command::Poke,
                ActionOrigin::Developer,
                host,
                &mut failing.resolver(),
                now
            )
            .is_err());
        for (duration, cooldown, rule) in invalid {
            let script = Script::new([ReactionResolution::Resolved(ResolvedReaction {
                handle: ReactionHandle(0),
                rule_id: rule.map(ReactionRuleId),
                duration,
                cooldown,
                transitions: Default::default(),
                channels: ChannelMask::NONE,
                sustain: None,
            })]);
            assert!(intent
                .admit_at(
                    Command::Pet,
                    ActionOrigin::Popup,
                    host,
                    &mut script.resolver(),
                    now
                )
                .is_err());
            assert_eq!((intent.planned, intent.cooldowns.clone()), before);
            assert!(intent.active.is_none() && !intent.restoring);
        }
        // Exact bounds are admitted.
        let script = Script::new([ReactionResolution::Resolved(ResolvedReaction {
            handle: ReactionHandle(0),
            rule_id: Some(ReactionRuleId(MAX_REACTION_RULES - 1)),
            duration: MAX_REACTION_DURATION,
            cooldown: MAX_REACTION_COOLDOWN,
            transitions: Default::default(),
            channels: ChannelMask::NONE,
            sustain: None,
        })]);
        assert!(matches!(
            intent
                .admit_at(
                    Command::Pet,
                    ActionOrigin::Popup,
                    host,
                    &mut script.resolver(),
                    now
                )
                .unwrap(),
            AdmitOutcome::Accepted(_)
        ));
        assert_eq!(
            intent.cooldowns[&ReactionRuleId(MAX_REACTION_RULES - 1)],
            now + MAX_REACTION_COOLDOWN
        );
    }

    #[test]
    fn q1_f10_seed_is_owner_supplied_deterministic_and_advanced_only_after_admissibility() {
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let seeds = |busy_first: bool| {
            let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 42);
            let script = Script::new([
                ReactionResolution::NoMatch,
                ReactionResolution::NoMatch,
                ReactionResolution::NoMatch,
            ]);
            let mut resolve = script.resolver();
            if busy_first {
                let busy = Admission {
                    ready: false,
                    ..host
                };
                intent
                    .admit_at(
                        Command::Poke,
                        ActionOrigin::Developer,
                        busy,
                        &mut resolve,
                        now,
                    )
                    .unwrap();
                let _ = intent.menu_items();
            }
            for _ in 0..3 {
                intent
                    .admit_at(
                        Command::Poke,
                        ActionOrigin::Developer,
                        host,
                        &mut resolve,
                        now,
                    )
                    .unwrap();
            }
            let seeds: Vec<u64> = script.calls.borrow().iter().map(|call| call.2).collect();
            seeds
        };
        let reference = seeds(false);
        assert_eq!(reference, seeds(true));
        assert_eq!(reference.len(), 3);
        assert!(reference[0] != reference[1] && reference[1] != reference[2]);
        let mut other = Intentional::new(Some(100.0), PERIOD, react(), 43);
        assert_ne!(other.next_reaction_seed(), reference[0]);
    }

    #[test]
    fn q1_f05_f09_manual_reaction_supersedes_idle_cue_and_a_stale_cue_frame_cannot_complete_it() {
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 5);
        // Both reactions use the same handle and duration: only identity differs.
        let script = Script::new([
            reaction(1, Some(0), Duration::ZERO),
            reaction(1, Some(1), Duration::ZERO),
        ]);
        let mut resolve = script.resolver();
        let AdmitOutcome::Accepted(cue) = intent
            .admit_at(
                Command::IdleCue,
                ActionOrigin::Routine,
                host,
                &mut resolve,
                now,
            )
            .unwrap()
        else {
            panic!("routine IdleCue should start")
        };
        assert!(!intent.manual_reaction_active());
        assert!(intent.press_interrupts());
        returned(&mut intent, PERIOD);
        let stale = intent.sample(PERIOD + FINITE, PERIOD).unwrap();
        assert_eq!(
            (stale.pose, stale.phase),
            (Pose::Reaction(ReactionHandle(1)), FINITE)
        );
        // A second routine cue is busy; a manual stroke supersedes the cue.
        assert_eq!(
            intent.validate(Command::IdleCue, ActionOrigin::Routine, host),
            Err(Rejection::Busy)
        );
        assert_eq!(
            intent.validate(Command::Walk(Point::new(30, 0)), ActionOrigin::Popup, host),
            Err(Rejection::Busy)
        );
        intent
            .admit_at(Command::Pet, ActionOrigin::Stroke, host, &mut resolve, now)
            .unwrap();
        assert_eq!(script.last().1.origin, ReactionOrigin::Stroke);
        assert!(intent.manual_reaction_active());
        assert!(!intent.press_interrupts());
        let routine = intent.take_routine_terminal().unwrap();
        assert_eq!(
            (routine.id, routine.command, routine.terminal),
            (cue, Command::IdleCue, Terminal::Cancelled("superseded"))
        );
        let planned = intent.planned;
        assert_ne!(planned.id, stale.id);
        // The lagging superseded frame returns at the full duration.
        intent.returned(stale, PERIOD + FINITE, now).unwrap();
        assert_eq!(intent.planned, planned);
        assert_eq!(intent.active.as_ref().unwrap().command, Command::Pet);
        // Only the reaction's own final frame completes it.
        let own = returned(&mut intent, PERIOD + FINITE * 2);
        assert_eq!((own.id, own.phase), (planned.id, FINITE));
        assert_eq!(intent.planned.pose, Pose::Idle);
        assert!(intent.active.is_some());
        assert_eq!(
            returned(&mut intent, PERIOD * 2 + FINITE * 2).pose,
            Pose::Idle
        );
        assert!(intent.active.is_none());
        assert!(intent.pet_terminal().is_some());
    }

    #[test]
    fn q1_f04_reconciled_eligibility_matrix() {
        use ActionOrigin::*;
        use Command::{IdleCue, Pet, Poke};
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let ok = Ok(());
        let busy = Err(Rejection::Busy);
        let requests = [
            (Pet, Stroke),
            (Pet, Popup),
            (Pet, Developer),
            (Poke, Click),
            (Poke, Developer),
            (IdleCue, Routine),
        ];
        let check = |intent: &Intentional, label: &str, expected: [Result<(), Rejection>; 6]| {
            for ((command, origin), expected) in requests.into_iter().zip(expected) {
                assert_eq!(
                    intent.validate(command, origin, host),
                    expected,
                    "{label}: {command:?} from {origin:?}"
                );
            }
        };
        let start = |reactions: &[ReactionResolution]| {
            let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 9);
            let script = Script::new(reactions.iter().copied());
            (intent.capabilities.reactions, script, {
                intent.planned.facing = Facing::Left;
                intent
            })
        };
        let (_, _, settled) = start(&[]);
        check(&settled, "standing", [ok; 6]);
        assert!(settled
            .validate(
                Pet,
                Stroke,
                Admission {
                    ready: false,
                    ..host
                }
            )
            .is_err());

        // Routine-seated and manually seated: Pet/Poke eligible; the routine
        // is unavailable while manually seated.
        for routine in [true, false] {
            let (_, _, mut seated) = start(&[]);
            let origin = if routine { Routine } else { Developer };
            seated
                .admit(Command::Sit, origin, host, &mut refuse)
                .unwrap();
            complete(&mut seated, PERIOD);
            seated.take_routine_terminal();
            assert_eq!(seated.seated_by_routine, routine);
            check(&seated, "seated", [ok; 6]);
            assert_eq!(seated.routine_choices(), (false, routine));
        }

        // Routine walk: strokes wait for a step, other manual origins supersede.
        let (_, _, mut walk) = start(&[]);
        walk.admit(Command::Walk(Point::new(40, 0)), Routine, host, &mut refuse)
            .unwrap();
        check(&walk, "routine walk", [ok, ok, ok, ok, ok, busy]);
        let (_, _, mut manual) = start(&[]);
        manual
            .admit(
                Command::Walk(Point::new(40, 0)),
                Developer,
                host,
                &mut refuse,
            )
            .unwrap();
        check(&manual, "manual walk", [busy, ok, ok, ok, ok, busy]);
        // A seated walk's standing prerequisite is busy for every reaction.
        let (_, _, mut prerequisite) = start(&[]);
        sit(&mut prerequisite, host);
        prerequisite
            .admit(
                Command::Walk(Point::new(40, 0)),
                Developer,
                host,
                &mut refuse,
            )
            .unwrap();
        check(&prerequisite, "walk prerequisite", [busy; 6]);
        // Transitions are discarded, never buffered.
        let (_, _, mut transition) = start(&[]);
        transition
            .admit(Command::Sit, Popup, host, &mut refuse)
            .unwrap();
        check(&transition, "sit down", [busy; 6]);

        // Restoring: only the popup restoration exception admits Pet.
        let (_, script, mut restoring) = start(&[reaction(2, None, Duration::ZERO)]);
        restoring
            .admit_at(Poke, Developer, host, &mut script.resolver(), now)
            .unwrap();
        restoring.interrupt("layout").unwrap();
        assert!(restoring.restoring);
        check(&restoring, "restoring", [busy, ok, busy, busy, busy, busy]);

        // Active manual reaction: everything busy (Stop stays a no-op).
        let (_, script, mut manual_reaction) = start(&[reaction(2, None, Duration::ZERO)]);
        manual_reaction
            .admit_at(Pet, Popup, host, &mut script.resolver(), now)
            .unwrap();
        check(&manual_reaction, "manual reaction", [busy; 6]);
        assert!(manual_reaction
            .validate(Command::Stop, Developer, host)
            .is_ok());

        // Active IdleCue: manual Pet/Poke supersede; routine is busy.
        let (_, script, mut cue) = start(&[reaction(2, None, Duration::ZERO)]);
        cue.admit_at(IdleCue, Routine, host, &mut script.resolver(), now)
            .unwrap();
        check(&cue, "idle cue", [ok, ok, ok, ok, ok, busy]);
    }

    #[test]
    fn q1_seated_reaction_returns_to_the_committed_seated_posture() {
        let host = host(Point::new(0, 0));
        let now = Instant::now();
        let mut intent = Intentional::new(Some(100.0), PERIOD, react(), 2);
        intent
            .admit(Command::Sit, ActionOrigin::Routine, host, &mut refuse)
            .unwrap();
        let time = complete(&mut intent, PERIOD);
        intent.take_routine_terminal();
        assert!(intent.seated_by_routine);
        let script = Script::new([reaction(6, Some(4), COOLDOWN)]);
        intent
            .admit_at(
                Command::Poke,
                ActionOrigin::Click,
                host,
                &mut script.resolver(),
                now,
            )
            .unwrap();
        let ctx = script.last().1;
        assert_eq!(
            (ctx.posture, ctx.origin),
            (ReactionPosture::Sitting, ReactionOrigin::Click)
        );
        returned(&mut intent, time + PERIOD);
        assert_eq!(returned(&mut intent, time + PERIOD + FINITE).phase, FINITE);
        assert_eq!(intent.planned.pose, Pose::Sitting);
        assert_eq!(
            returned(&mut intent, time + PERIOD * 2 + FINITE).pose,
            Pose::Sitting
        );
        assert!(intent.active.is_none());
        assert_eq!(intent.posture, Posture::Sitting);
        assert!(intent.seated_by_routine);
    }

    #[test]
    fn q1_n02_popup_pet_uses_structural_capabilities_without_resolution() {
        use crate::interaction::MenuItem;
        let host = host(Point::new(0, 0));
        let caps = |standing_pet, seated_pet| Capabilities {
            standing_pet,
            seated_pet,
            ..react()
        };
        for (standing_pet, seated_pet) in
            [(false, false), (true, false), (false, true), (true, true)]
        {
            let mut intent =
                Intentional::new(Some(100.0), PERIOD, caps(standing_pet, seated_pet), 8);
            let seed = intent.reaction_seed;
            assert_eq!(
                intent.menu_items(),
                [standing_pet.then_some(MenuItem::Pet), Some(MenuItem::Sit)]
            );
            sit(&mut intent, host);
            assert_eq!(
                intent.menu_items(),
                [seated_pet.then_some(MenuItem::Pet), Some(MenuItem::Stand)]
            );
            assert_eq!(intent.reaction_seed, seed);
        }
        // Legacy menus are unchanged: standing Pet only, bound to `pet`.
        assert_eq!(
            Intentional::new(Some(100.0), PERIOD, CAPS, 0).menu_items(),
            [Some(MenuItem::Pet), Some(MenuItem::Sit)]
        );
        let unbound = Capabilities {
            pet: None,
            ..react()
        };
        assert_eq!(
            Intentional::new(Some(100.0), PERIOD, unbound, 0).menu_items()[0],
            Some(MenuItem::Pet)
        );
        // Reaction capabilities without resolution are inconsistent.
        assert!(Capabilities {
            reactions: false,
            ..react()
        }
        .validate()
        .is_err());
        react().validate().unwrap();
    }

    #[test]
    fn pack_speed_capabilities_and_parser_reject_inconsistent_input() {
        CAPS.validate().unwrap();
        assert_eq!(CAPS.speed(380, 0.5, PERIOD).unwrap(), Some(95.0));
        for multiplier in [
            0.0,
            -1.0,
            f64::INFINITY,
            f64::NAN,
            f64::MAX,
            f64::from_bits(1),
        ] {
            assert!(CAPS.speed(380, multiplier, PERIOD).is_err());
        }
        assert!(Capabilities {
            pet: Some(Duration::ZERO),
            ..CAPS
        }
        .validate()
        .is_err());
        for invalid in [
            b"walk 1 2147483648".as_slice(),
            b"walk 1",
            b"stop extra",
            b"turn up",
            b"\xff",
            b"",
        ] {
            assert_eq!(Command::parse(invalid), None);
        }
        assert_eq!(
            Command::parse(b"walk -20 0\r"),
            Some(Command::Walk(Point::new(-20, 0)))
        );
        let origin = Point::new(10, 10);
        let intent = Intentional::new(Some(100.0), PERIOD, CAPS, 0);
        let exact = Admission {
            bounds: ValidOriginBounds::new(10, 10, 10, 10),
            ..host(origin)
        };
        assert!(intent
            .validate(Command::Walk(origin), ActionOrigin::Developer, exact)
            .is_ok());
        assert_eq!(
            intent.validate(
                Command::Walk(Point::new(10, 9)),
                ActionOrigin::Developer,
                exact
            ),
            Err(Rejection::InvalidTarget)
        );
    }
}

//! Direct presentation seam for the opt-in private renderer.

use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    time::{Duration, Instant},
};

use x11rb::connection::Connection;

use crate::{
    diagnostics::{Fault, Kept},
    geometry::Size,
    presentation::{ClientExtent, HitRegion, RowSpan},
    HostError,
};

/// Host-owned, checked X11 window. The presenter may borrow it for WSI until
/// shutdown and must stop using it and release its own connection there.
/// `extent` is the canvas, fixed for the whole run. Its bottom edge stands on
/// the floor, so the presenter's content places the feet.
#[derive(Clone, Copy, Debug)]
pub struct NativeTarget<'a> {
    pub display: &'a str,
    pub screen: usize,
    pub root: u32,
    pub window: u32,
    pub depth: u8,
    pub visual: u32,
    pub extent: ClientExtent,
}

/// One sample of the intended pose on this target. Each byte is the maximum
/// composited alpha of an aligned 2×2 client-pixel block, top row first. It
/// must match what was drawn for `capture`: the host takes clicks there.
pub struct AlphaSample {
    /// The capture the sample was requested for.
    pub capture: Capture,
    /// Exactly half the canvas in each direction.
    pub extent: [u32; 2],
    /// Bytes per row: the width, or up to the next multiple of 256.
    pub stride: usize,
    pub bytes: Vec<u8>,
}

// Returned once per frame by value; boxing would only add an allocation there.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, PartialEq, Eq)]
pub enum Present {
    /// Shown. A step returns its submission, a repeated frame returns `None`.
    Returned(Option<Submission>),
    /// Nothing was shown and nothing changed. The host asks again shortly; a
    /// second refusal in a row is an error.
    Retry,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submission {
    /// Exactly the capture of the step.
    pub pose: Capture,
    /// When the alpha sample was submitted, during this call. Present if and
    /// only if the step asked for a sample.
    pub alpha_submitted_at: Option<Instant>,
}

/// What a rendering backend implements. Invoked only by the owner. A presenter
/// keeps its own X11 connection and cannot read desktop events or issue host
/// mutations through this interface.
///
/// The host calls `prepare` once, then `capabilities`, then any of the others,
/// and `shutdown` last. Every call must return promptly, since the host answers
/// nothing meanwhile. An error or a panic stops the host.
///
/// The host decides what is shown, and the presenter how it looks. How it
/// loads, poses, blends and renders its content is its own, as long as each
/// frame shows its [`Selection`].
pub trait Presenter {
    /// What this character can do. It never changes after `prepare`. `None`
    /// refuses semantic presentation.
    fn capabilities(&self) -> Option<Capabilities> {
        None
    }
    /// Load everything and submit the alpha sample of `capture`, without being
    /// asked for it. The host waits up to 2 s for that sample before it shows
    /// the window.
    fn prepare(&mut self, target: NativeTarget<'_>, capture: Capture) -> Result<(), HostError>;
    /// The outstanding sample once it is ready, without waiting for it. At most
    /// one is outstanding. After `prepare`, one is due 500 ms from its
    /// submission.
    fn poll_alpha(&mut self) -> Result<Option<AlphaSample>, HostError>;
    /// Draw the step, or without one repeat the last frame unchanged.
    fn present(&mut self, step: Option<RenderStep>) -> Result<Present, HostError>;
    /// Stop using the window and release everything that refers to it.
    fn shutdown(&mut self) -> Result<(), HostError>;
    /// Answer a trigger from the character's rules. The host calls it at most
    /// once per admission, after admissibility, and owns every cooldown. It
    /// must be pure: the same input gives the same answer. Delegate it to
    /// [`ReactionTable::resolve`], the one shared choice.
    fn resolve_reaction(
        &self,
        _trigger: ReactionTrigger,
        _ctx: ReactionContext,
        _seed: u64,
        _is_on_cooldown: &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, HostError> {
        Ok(ReactionResolution::NoMatch)
    }

    /// Which declared region contains this pixel of the canvas, in the picture
    /// of the last `Returned`. The host asks only for a character whose rules
    /// depend on it, and never logs the question or the answer. Neither may a
    /// presenter.
    fn region_at(&self, _pixel: [i32; 2]) -> TouchRegion {
        TouchRegion::Unavailable
    }
}

/// The one question about a place, with the presenter isolated by `call`.
pub(crate) fn ask_region(
    presenter: &dyn Presenter,
    pixel: [i32; 2],
    regions: u8,
) -> Result<TouchRegion, HostError> {
    declared_region(call("region", || Ok(presenter.region_at(pixel)))?, regions)
}

/// An answer about a place, if it is one that was declared.
pub(crate) fn declared_region(region: TouchRegion, regions: u8) -> Result<TouchRegion, HostError> {
    match region {
        TouchRegion::Region(RegionHandle(index)) if index >= regions => {
            Err(Fault::PresenterRegionContract.attach("Presenter answered an undeclared region"))
        }
        region => Ok(region),
    }
}

pub use crate::attention::{
    AttentionCapabilities, AttentionChannel, AttentionChannelConfig, AttentionFatigue,
    AttentionPoses, AttentionSample, PoseAttention, ATTENTION_UNIT,
};
pub use crate::contact::{PettingReplay, ReplayHand};
pub use crate::held::{HeldHandle, HeldPerformance, HeldPin};
use crate::intentional::Telling;
pub use crate::intentional::{
    Airborne, Capabilities, Facing, Landing, PerformanceTransitions, Physical, Pose,
    PoseTransitions, PostureDurations, ReactionContext, ReactionHandle, ReactionOrigin,
    ReactionPosture, ReactionResolution, ReactionRuleId, ReactionTrigger, ResolvedReaction,
    Selection, Sustain, Throw, View,
};
pub use crate::overlay::{
    ChannelMask, OverlayHandle, OverlaySample, OverlaySamples, OverlayTiming, PoseChannels,
    ResolvedOverlay, ResolvedOverlays, MAX_OVERLAYS, MAX_OVERLAY_CHANNELS,
};
pub use crate::reaction::{
    ReactionCandidates, ReactionEffect, ReactionPerformance, ReactionRule, ReactionTable,
    MAX_REACTION_COOLDOWN, MAX_REACTION_DURATION, MAX_REACTION_RULES, MAX_REACTION_WEIGHT,
};
pub use crate::region::{RegionHandle, RegionSet, TouchRegion, MAX_REGIONS};
pub use crate::touch::{
    TouchDynamics, TouchInput, TouchResponse, TouchSample, TOUCH_DYNAMICS, TOUCH_UNIT,
};
pub use crate::transition::{
    BlendStage, PoseLeaf, TransitionExpr, MAX_TRANSITION_DURATION, MAX_TRANSITION_LEAVES,
    MAX_TRANSITION_STAGES,
};

/// The owner's resolver for one admission: the presenter, when present, is
/// isolated by `call`, so an error or panic becomes a host error.
pub(crate) fn reaction_resolver<'a>(
    presenter: Option<&'a dyn Presenter>,
) -> impl FnMut(
    ReactionTrigger,
    ReactionContext,
    u64,
    &dyn Fn(ReactionRuleId) -> bool,
) -> Result<ReactionResolution, HostError>
       + 'a {
    move |trigger, ctx, seed, is_on_cooldown| match presenter {
        Some(presenter) => call("reaction", || {
            presenter.resolve_reaction(trigger, ctx, seed, is_on_cooldown)
        }),
        None => Ok(ReactionResolution::NoMatch),
    }
}
pub use crate::movement::{MovementMode, MovementSettings, MovementSettingsError};

/// Run the existing desktop owner with a direct presenter and one
/// explicit display selection for the host and presenter. For the initial
/// X11 envelope, both clients use a local display number and optional screen.
pub fn run(
    display: &str,
    extent: ClientExtent,
    settings: Settings,
    presenter: &mut dyn Presenter,
) -> Result<(), HostError> {
    run_with_movement(
        display,
        extent,
        settings,
        MovementSettings::default(),
        presenter,
    )
}

/// Run the direct host with validated physical movement settings and independent
/// presentation pacing. The same host owns input, placement and confirmation.
pub fn run_with_movement(
    display: &str,
    extent: ClientExtent,
    settings: Settings,
    movement: MovementSettings,
    presenter: &mut dyn Presenter,
) -> Result<(), HostError> {
    run_with_options(
        display,
        extent,
        settings,
        movement,
        IntentOptions::default(),
        presenter,
    )
}

/// Opt in to semantic direct presentation and optional developer stdin input.
#[derive(Clone, Copy, Debug)]
pub struct IntentOptions {
    pub semantics: bool,
    pub stdin: bool,
    pub speed_multiplier: f64,
    /// Length of the blend between compatible poses. Zero, the default, keeps
    /// every pose change a hard cut.
    pub transition_duration: Duration,
}

impl Default for IntentOptions {
    fn default() -> Self {
        Self {
            semantics: false,
            stdin: false,
            speed_multiplier: 1.0,
            transition_duration: Duration::ZERO,
        }
    }
}

impl IntentOptions {
    fn validate(self) -> Result<(), HostError> {
        if self.stdin && !self.semantics {
            return Err("Developer stdin requires semantic direct presentation".into());
        }
        if !self.transition_duration.is_zero() && !self.semantics {
            return Err("Transitions require semantic direct presentation".into());
        }
        if self.transition_duration > MAX_TRANSITION_DURATION {
            return Err(format!("Transition duration exceeds {MAX_TRANSITION_DURATION:?}").into());
        }
        Ok(())
    }
}

pub fn run_with_options(
    display: &str,
    extent: ClientExtent,
    settings: Settings,
    movement: MovementSettings,
    intent: IntentOptions,
    presenter: &mut dyn Presenter,
) -> Result<(), HostError> {
    run_with_preferences(display, extent, settings, movement, intent, None, presenter)
}

/// A character whose reactions depend on where she is touched runs quietly.
/// The host asks before her window exists, and again when it is prepared, for
/// a presenter that knows her only then.
pub(crate) fn quiet_if_by_place(capabilities: Option<&Capabilities>) {
    if capabilities.is_some_and(Capabilities::by_place) {
        crate::diagnostics::arm();
    }
}

#[derive(Debug)]
pub struct OwnerExit(pub u8);
impl std::fmt::Display for OwnerExit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Direct desktop owner exited with status {}", self.0)
    }
}
impl std::error::Error for OwnerExit {}

pub fn run_with_preferences(
    display: &str,
    extent: ClientExtent,
    settings: Settings,
    movement: MovementSettings,
    intent: IntentOptions,
    preferences: Option<crate::settings::Preferences>,
    presenter: &mut dyn Presenter,
) -> Result<(), HostError> {
    settings.periods(60.0)?;
    intent.validate()?;
    if intent.semantics {
        quiet_if_by_place(call("capabilities", || Ok(presenter.capabilities()))?.as_ref());
    }
    let controller = intent
        .stdin
        .then(crate::developer_input::Controller::open)
        .transpose()?;
    let Some(selection) = display.strip_prefix(':') else {
        return Err("Direct presentation requires a local DISPLAY such as :0.0".into());
    };
    let (display_number, screen_number) = selection.split_once('.').unwrap_or((selection, "0"));
    if !display_number.bytes().all(|digit| digit.is_ascii_digit())
        || !screen_number.bytes().all(|digit| digit.is_ascii_digit())
        || display_number.parse::<u16>().is_err()
        || screen_number.parse::<usize>().is_err()
    {
        return Err("Invalid direct-presentation DISPLAY or screen".into());
    }
    let (conn, screen_num) = x11rb::connect(Some(display))?;
    let screen = conn
        .setup()
        .roots
        .get(screen_num)
        .ok_or("Invalid X11 screen")?;
    let status = crate::run_owner(
        &conn,
        screen,
        screen_num,
        None,
        None,
        false,
        Some(Launch {
            display,
            extent,
            settings,
            movement,
            intent,
            controller,
            preferences,
            presenter,
        }),
        #[cfg(feature = "managed-supervisor-fixture")]
        None,
    );
    if status == crate::control::ExitCode::Success {
        Ok(())
    } else {
        Err(OwnerExit(status as u8).into())
    }
}

pub(crate) struct Launch<'a> {
    pub preferences: Option<crate::settings::Preferences>,
    pub display: &'a str,
    pub extent: ClientExtent,
    pub settings: Settings,
    pub movement: MovementSettings,
    pub intent: IntentOptions,
    pub controller: Option<crate::developer_input::Controller>,
    pub presenter: &'a mut dyn Presenter,
}

/// Direct pace is calculated against the host's retained monitor.
#[derive(Clone, Copy, Debug, Default)]
pub enum Pace {
    PowerSaving,
    #[default]
    Balanced,
    HighRefresh,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub pace: Pace,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub mask_cap: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            pace: Pace::Balanced,
            minimum: None,
            maximum: None,
            mask_cap: 60.0,
        }
    }
}

fn period(rate: f64) -> Result<Duration, HostError> {
    if !rate.is_finite() || rate <= 0.0 {
        return Err("Direct rates must be finite and positive".into());
    }
    let period = Duration::try_from_secs_f64(rate.recip())?;
    if period.is_zero() || Instant::now().checked_add(period).is_none() {
        return Err("Direct rate cannot be represented by the host clock".into());
    }
    Ok(period)
}

impl Settings {
    pub fn validate(self) -> Result<(), HostError> {
        self.periods(60.0).map(|_| ())
    }
    fn periods(self, refresh: f64) -> Result<(Duration, Duration), HostError> {
        for rate in self.minimum.into_iter().chain(self.maximum) {
            if !rate.is_finite() || rate <= 0.0 {
                return Err("Direct rates must be finite and positive".into());
            }
        }
        if matches!((self.minimum, self.maximum), (Some(min), Some(max)) if min > max) {
            return Err("Direct minimum FPS exceeds maximum FPS".into());
        }
        if !refresh.is_finite() || refresh <= 0.0 {
            return Err("Direct monitor refresh must be finite and positive".into());
        }
        let divisor = match self.pace {
            Pace::PowerSaving => 4.0,
            Pace::Balanced => 2.0,
            Pace::HighRefresh => 1.0,
        };
        let upper = self.maximum.unwrap_or(refresh).min(refresh);
        let lower = self.minimum.unwrap_or(0.0).min(upper);
        let render = period((refresh / divisor).clamp(lower, upper))?;
        let mask = period(self.mask_cap)?;
        // A mask slot can fall just after a render opportunity. Leave room
        // for both full periods inside the maximum retained pose lag.
        if self.mask_cap < MIN_DIRECT_RATE {
            return Err("Direct mask cap must be at least 4 Hz to keep coverage current".into());
        }
        if render > MAX_DIRECT_PERIOD {
            return Err(format!(
                "Direct effective render target is below 4 FPS at {refresh:.6} Hz; raise the FPS limit or select a faster pace"
            ).into());
        }
        Ok((render, mask))
    }
}

pub(crate) const SAMPLE_POLL: Duration = Duration::from_millis(5);
pub(crate) const STARTUP_SAMPLE_LIMIT: Duration = Duration::from_secs(2);
const SAMPLE_LIMIT: Duration = Duration::from_millis(500);
// One operation budget plus two maximum render periods, in eligible time.
const COVERAGE_RECOVERY_LIMIT: Duration = Duration::from_secs(1);
const MIN_DIRECT_RATE: f64 = 4.0;
const MAX_DIRECT_PERIOD: Duration = Duration::from_millis(250);
const MIN_COVERAGE_LAG: Duration = Duration::from_millis(100);
const MAX_COVERAGE_LAG: Duration = Duration::from_millis(500);
const SURFACE_RETRY: Duration = Duration::from_millis(50);

// A presenter and its fixed client transform live for exactly one body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capture {
    lineage: u32,
    ordinal: u64,
    pose_time: Duration,
    extent: ClientExtent,
    transform: ClientTransform,
    generation: u64,
    selection: Option<Selection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClientTransform {
    Identity,
}

impl Capture {
    /// Present on every capture in semantic presentation, and on none otherwise.
    pub fn selection(self) -> Option<Selection> {
        self.selection
    }

    pub(crate) fn with_selection(mut self, selection: Selection) -> Self {
        self.selection = Some(selection);
        self
    }

    /// What the host and a presenter may keep of a frame that has been drawn:
    /// everything but the answer to a hand, which is forgotten with the hand.
    pub fn retained(mut self) -> Self {
        if let Some(selection) = &mut self.selection {
            selection.touch = None;
        }
        self
    }

    pub fn ordinal(self) -> u64 {
        self.ordinal
    }

    pub fn generation(self) -> u64 {
        self.generation
    }

    pub fn pose_time(self) -> Duration {
        self.pose_time
    }

    pub fn follows(self, previous: Self, delta: Duration) -> bool {
        self.lineage == previous.lineage
            && self.extent == previous.extent
            && self.transform == previous.transform
            && previous.ordinal.checked_add(1) == Some(self.ordinal)
            && previous.pose_time.checked_add(delta) == Some(self.pose_time)
    }
}

/// A scheduled submission, admitted by the host. A zero delta samples the
/// retained pose: the image that is already drawn, with the unchanged selection
/// of its [`Capture::retained`]. An ordinary redraw has no step.
#[derive(Clone, Copy, Debug)]
pub struct RenderStep {
    pub delta: Duration,
    /// The frame to draw; its [`Capture::selection`] says what it shows.
    pub pose: Capture,
    /// Submit an alpha sample of this frame. None is outstanding.
    pub sample: bool,
}

struct Coverage {
    provenance: Capture,
    allowance: Duration,
    region: HitRegion,
}

#[derive(Debug)]
pub(crate) struct RecoveryExpired;
impl std::fmt::Display for RecoveryExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Direct coverage recovery expired without usable replacement")
    }
}
impl std::error::Error for RecoveryExpired {}

struct Outstanding {
    retirement: Option<crate::availability::Budget>,
    capture: Capture,
    allowance: Duration,
    expires: Instant,
    poll_at: Instant,
    completed: Option<AlphaSample>,
}

struct CoverageRecovery {
    entered_at: Duration,
    installed_ordinal: u64,
}

pub(crate) struct DirectBody {
    pub extent: ClientExtent,
    pub settings: Settings,
    lineage: u32,
    generation: u64,
    ordinal: u64,
    pose_time: Duration,
    coverage: Option<Coverage>,
    recovery: Option<CoverageRecovery>,
    outstanding: Option<Outstanding>,
    pub startup_sample_deadline: Option<Instant>,
    pub prepared: bool,
    pub presented: bool,
    redraw: Option<Instant>,
    retry_at: Option<Instant>,
    charged: bool,
    mask_period: Duration,
    next_mask: Duration,
    lag_limit: Duration,
    scheduled_attempts: u64,
    coverage_holds: u64,
    sample_only_returns: u64,
    positive_evaluations: u64,
    lattice_skips: u128,
    scheduled_refusals: u64,
    redraw_refusals: u64,
    presents: u64,
    completed: u64,
    applied: u64,
    shape_sets: u64,
    discarded: u64,
    latest_selection_id: u64,
    /// The number of the last selection the log tells about. Those it leaves out
    /// take none, so no gap shows that there was one.
    logged_seq: u64,
    /// What the log may tell about the frame that is returning.
    telling: Telling,
    pending_cut: Option<(Capture, Instant)>,
}

impl DirectBody {
    pub fn new(extent: ClientExtent, lineage: u32, settings: Settings, now: Instant) -> Self {
        Self {
            extent,
            settings,
            lineage,
            generation: 0,
            ordinal: 0,
            pose_time: Duration::ZERO,
            coverage: None,
            recovery: None,
            outstanding: None,
            startup_sample_deadline: Some(now + STARTUP_SAMPLE_LIMIT),
            prepared: false,
            presented: false,
            redraw: None,
            retry_at: None,
            charged: false,
            mask_period: Duration::from_secs_f64(1.0 / 60.0),
            next_mask: Duration::ZERO,
            lag_limit: MIN_COVERAGE_LAG,
            scheduled_attempts: 0,
            coverage_holds: 0,
            sample_only_returns: 0,
            positive_evaluations: 0,
            lattice_skips: 0,
            scheduled_refusals: 0,
            redraw_refusals: 0,
            presents: 0,
            completed: 0,
            applied: 0,
            shape_sets: 0,
            discarded: 0,
            latest_selection_id: 0,
            logged_seq: 0,
            telling: Telling::Everything,
            pending_cut: None,
        }
    }

    pub fn configure_rate(&mut self, refresh: f64) -> Result<Duration, HostError> {
        let (render, mask) = self.settings.periods(refresh)?;
        self.mask_period = mask;
        // This is the allowance for the next capture. Neither installed nor
        // outstanding coverage changes its bound when the rate is recomputed.
        self.lag_limit = render
            .max(mask)
            .saturating_mul(3)
            .clamp(MIN_COVERAGE_LAG, MAX_COVERAGE_LAG);
        same!(
            Out,
            "[DIRECT] Pace={:?} refresh={refresh:.6} Hz target={:.6} FPS mask_cap={:.6} Hz lag_limit={:?}",
            self.settings.pace, 1.0 / render.as_secs_f64(), self.settings.mask_cap, self.lag_limit,
        );
        Ok(render)
    }

    pub fn region(&self) -> Option<&HitRegion> {
        let coverage = self.coverage.as_ref()?;
        self.coverage_remaining(coverage).map(|_| &coverage.region)
    }

    fn coverage_remaining(&self, coverage: &Coverage) -> Option<Duration> {
        let pose = coverage.provenance;
        if pose.ordinal > self.ordinal
            || pose.lineage != self.lineage
            || pose.extent != self.extent
            || pose.transform != ClientTransform::Identity
        {
            return None;
        }
        coverage
            .allowance
            .checked_sub(self.pose_time.checked_sub(pose.pose_time)?)
    }

    pub fn revoke_application(&mut self) -> Result<(), HostError> {
        self.retire_cut("lifecycle revoked");
        self.generation = self
            .generation
            .checked_add(1)
            .ok_or("Direct application generation exhausted")?;
        Ok(())
    }

    fn capture(&self, ordinal: u64, pose_time: Duration) -> Capture {
        Capture {
            lineage: self.lineage,
            ordinal,
            pose_time,
            extent: self.extent,
            transform: ClientTransform::Identity,
            generation: self.generation,
            selection: None,
        }
    }

    pub fn initial_capture(&self) -> Capture {
        self.capture(0, Duration::ZERO)
    }

    pub fn prepared(&mut self, capture: Capture, now: Instant) {
        self.prepared = true;
        let expires = now + STARTUP_SAMPLE_LIMIT;
        self.startup_sample_deadline = Some(expires);
        self.await_sample(capture, now, expires);
    }

    fn await_sample(&mut self, capture: Capture, now: Instant, expires: Instant) {
        debug_assert!(self.outstanding.is_none());
        self.outstanding = Some(Outstanding {
            retirement: None,
            capture: capture.retained(),
            allowance: self.lag_limit,
            expires,
            poll_at: now,
            completed: None,
        });
    }

    pub fn poll_at(&self, now: Instant) -> Option<Instant> {
        self.outstanding.as_ref().map(|slot| {
            if slot.completed.is_some() {
                now
            } else {
                slot.poll_at.min(slot.expires)
            }
        })
    }

    pub fn note_poll(
        &mut self,
        result: Option<AlphaSample>,
        now: Instant,
    ) -> Result<(), HostError> {
        let slot = self
            .outstanding
            .as_mut()
            .ok_or("No direct alpha capture is outstanding")?;
        // The return receipt fixes spacing even if an interruption later
        // diverts this pending result to discard-only retirement.
        slot.poll_at = now + SAMPLE_POLL;
        if result.is_none() && slot.retirement.is_none() && now >= slot.expires {
            return Err(
                Fault::AlphaTimeout.attach("Direct alpha operation expired before completion")
            );
        }
        self.completed += u64::from(result.is_some());
        slot.completed = result;
        Ok(())
    }

    pub fn has_completed_sample(&self) -> bool {
        self.outstanding
            .as_ref()
            .is_some_and(|slot| slot.completed.is_some())
    }

    pub fn apply_sample(
        &mut self,
        now: impl Fn() -> Instant,
        install: impl FnOnce(&HitRegion) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        let mut slot = self.outstanding.take().expect("completed direct capture");
        let sample = slot.completed.take().expect("completed direct alpha");
        let capture = sample.capture.retained();
        if capture != slot.capture
            || capture.ordinal > self.ordinal
            || self
                .coverage
                .as_ref()
                .is_some_and(|old| capture.ordinal <= old.provenance.ordinal)
        {
            return Err("Direct alpha completion has mismatched or out-of-order provenance".into());
        }
        let eligible = capture.generation == self.generation
            && now() < slot.expires
            && self
                .pose_time
                .checked_sub(capture.pose_time)
                .is_some_and(|lag| lag <= slot.allowance);
        let region = eligible
            .then(|| alpha_region(self.extent, sample))
            .transpose()?;
        // Shape conversion itself can consume the rest of the original budget.
        let Some(region) = region.filter(|_| now() < slot.expires) else {
            self.discarded += 1;
            if self.matches_pending_cut(capture) {
                self.log_cut(format_args!("sample discarded ordinal={}", capture.ordinal));
            }
            if self.startup_sample_deadline.is_some() {
                return Err("Direct startup alpha completion lost application authority".into());
            }
            return Ok(());
        };
        if self
            .coverage
            .as_ref()
            .is_none_or(|old| old.region != region)
        {
            install(&region)?;
            self.shape_sets += u64::from(self.startup_sample_deadline.is_none());
        }
        if self.matches_pending_cut(capture) {
            let (cut, returned) = self.pending_cut.take().expect("matching cut");
            if self.telling != Telling::Everything {
                self.log_cut(format_args!(
                    "fresh selection={} cut_ordinal={} sample_ordinal={} wall={:?}",
                    self.logged_seq,
                    cut.ordinal,
                    capture.ordinal,
                    now().saturating_duration_since(returned),
                ));
            } else if let Some(old) = &self.coverage {
                let (interception, pass_through) = coverage_difference(&old.region, &region);
                self.log_cut(format_args!(
                    "fresh selection={} cut_ordinal={} sample_ordinal={} wall={:?} cut_pose={:?} old_pose={:?} sample_pose={:?} interception_px={interception} pass_through_px={pass_through}",
                    self.logged_seq, cut.ordinal, capture.ordinal,
                    now().saturating_duration_since(returned), cut.pose_time, old.provenance.pose_time,
                    capture.pose_time,
                ));
            }
        }
        self.coverage = Some(Coverage {
            provenance: capture,
            allowance: slot.allowance,
            region,
        });
        self.applied += 1;
        Ok(())
    }

    pub fn request_redraw(&mut self, now: Instant) {
        if self.startup_sample_deadline.is_none() {
            self.redraw.get_or_insert(now);
        }
    }

    pub fn redraw_at(&self) -> Option<Instant> {
        self.redraw.map(|due| self.retry_at.unwrap_or(due).max(due))
    }

    pub fn surface_retry_pending(&self) -> bool {
        self.retry_at.is_some()
    }

    pub fn recurring_at(&self, due: Option<Instant>) -> Option<Instant> {
        if self.presented && self.redraw.is_none() {
            due.map(|due| self.retry_at.unwrap_or(due).max(due))
        } else {
            None
        }
    }

    /// None is a held opportunity at the owner boundary, never a redraw.
    pub fn step(
        &mut self,
        elapsed: Duration,
        delta: Duration,
        period: Duration,
    ) -> Result<Option<RenderStep>, HostError> {
        let old = self
            .coverage
            .as_ref()
            .ok_or("Direct animation has no retained alpha coverage")?;
        let remaining = self
            .coverage_remaining(old)
            .ok_or("Direct installed coverage is invalid")?;
        let sample = self.outstanding.is_none() && elapsed >= self.next_mask;
        let ordinary = delta.min(period);
        if ordinary > remaining && self.recovery.is_none() {
            self.recovery = Some(CoverageRecovery {
                entered_at: elapsed,
                installed_ordinal: old.provenance.ordinal,
            });
        }

        let delta = if let Some(recovery) = &self.recovery {
            if old.provenance.ordinal > recovery.installed_ordinal
                && !ordinary.is_zero()
                && ordinary <= remaining
            {
                // Resume on the fresh record with one ordinary step. The
                // evaluated dispatch consumes elapsed, including the hold.
                ordinary
            } else {
                let age = elapsed
                    .checked_sub(recovery.entered_at)
                    .ok_or("Direct coverage recovery clock moved backwards")?;
                if age >= COVERAGE_RECOVERY_LIMIT {
                    return Err(RecoveryExpired.into());
                }
                if !sample {
                    return Ok(None);
                }
                // Refresh coverage of the current pose when the ordinary
                // mask lattice and the single staging slot allow it.
                Duration::ZERO
            }
        } else {
            delta.min(remaining)
        };
        let pose = self
            .pose_time
            .checked_add(delta)
            .ok_or("Direct pose time exhausted")?;
        let ordinal = self
            .ordinal
            .checked_add(1)
            .ok_or("Direct pose ordinal exhausted")?;
        Ok(Some(RenderStep {
            delta,
            pose: self.capture(ordinal, pose),
            sample,
        }))
    }

    pub fn note_coverage_hold(&mut self) {
        self.coverage_holds += 1;
    }

    pub fn note_scheduled_attempt(&mut self) {
        self.scheduled_attempts += 1;
    }

    pub fn note_lattice_skips(&mut self, count: u128) {
        self.lattice_skips += count;
    }

    pub fn finish_present(
        &mut self,
        outcome: Present,
        scheduled: Option<(RenderStep, Duration)>,
        began: Instant,
        returned: Instant,
    ) -> Result<(), HostError> {
        match outcome {
            Present::Returned(submission) => {
                let valid = match (scheduled, submission) {
                    (None, None) => true,
                    (Some((step, _)), Some(actual)) => {
                        step.pose == actual.pose
                            && step.sample == actual.alpha_submitted_at.is_some()
                            && actual
                                .alpha_submitted_at
                                .is_none_or(|at| began <= at && at <= returned)
                    }
                    _ => false,
                };
                if !valid {
                    return Err(
                        "Direct presenter submission did not match the admitted pose or alpha slot"
                            .into(),
                    );
                }
                self.presents += 1;
                self.presented = true;
                self.retry_at = None;
                self.charged = false;
                if let Some((step, elapsed)) = scheduled {
                    self.ordinal = step.pose.ordinal;
                    self.pose_time = step.pose.pose_time;
                    if let Some(submitted) = submission.and_then(|actual| actual.alpha_submitted_at)
                    {
                        let phase =
                            (elapsed - self.next_mask).as_nanos() % self.mask_period.as_nanos();
                        let phase = Duration::new(
                            (phase / 1_000_000_000) as u64,
                            (phase % 1_000_000_000) as u32,
                        );
                        self.next_mask = elapsed
                            .checked_add(self.mask_period - phase)
                            .ok_or("Direct mask timeline exhausted")?;
                        self.await_sample(step.pose, returned, submitted + SAMPLE_LIMIT);
                    }
                    if step.delta.is_zero() {
                        self.sample_only_returns += 1;
                    } else {
                        self.positive_evaluations += 1;
                        if let Some(selection) = step.pose.selection {
                            if selection.id != self.latest_selection_id
                                && self.telling != Telling::Everything
                            {
                                self.log_privately(step.pose, selection, returned, elapsed);
                            } else if selection.id != self.latest_selection_id {
                                self.retire_cut("superseded");
                                self.latest_selection_id = selection.id;
                                self.logged_seq = selection.id;
                                self.pending_cut = Some((step.pose.retained(), returned));
                                self.log_cut(format_args!(
                                    "returned={returned:?} selection={selection:?} ordinal={} eligible_elapsed={elapsed:?} presents={} evaluations={} alpha_accepted={} checked_sets={}",
                                    step.pose.ordinal, self.presents, self.positive_evaluations, self.applied, self.shape_sets,
                                ));
                            }
                        }
                        // Only a positive step admitted by step() on useful
                        // replacement can succeed during recovery.
                        self.recovery = None;
                    }
                } else {
                    self.redraw = None;
                }
                Ok(())
            }
            Present::Retry => self.refusal(scheduled.is_some(), returned, false),
        }
    }
    pub fn refusal(
        &mut self,
        scheduled: bool,
        returned: Instant,
        crossed: bool,
    ) -> Result<(), HostError> {
        if scheduled {
            self.scheduled_refusals += 1
        } else {
            self.redraw_refusals += 1
        }
        kept!(
            Err,
            Kept::Refusal {
                crossed,
                prior: self.charged
            },
            "[DIRECT] Refusal at {returned:?} crossed={crossed} prior={}",
            self.charged
        );
        if !crossed && self.charged {
            return Err("Direct surface retry exhausted".into());
        }
        self.charged |= !crossed;
        self.retry_at = Some(returned + SURFACE_RETRY);
        Ok(())
    }
    pub fn retry(&self) -> Option<Instant> {
        self.retry_at
    }
    pub fn expired(&self, now: Instant) -> bool {
        self.outstanding
            .as_ref()
            .is_some_and(|s| s.retirement.is_none() && now >= s.expires)
    }
    pub fn recovery_due(&self, elapsed: Duration) -> bool {
        self.recovery
            .as_ref()
            .is_some_and(|r| elapsed.saturating_sub(r.entered_at) >= COVERAGE_RECOVERY_LIMIT)
    }
    pub fn retire_on_wake(&mut self) {
        kept!(
            Err,
            Kept::Suspended,
            "[DIRECT] Suspended generation={} ordinal={} pose={:?} recovery_entry={:?} slot={:?}",
            self.generation,
            self.ordinal,
            self.pose_time,
            self.recovery.as_ref().map(|r| r.entered_at),
            self.outstanding.as_ref().map(|s| s.expires)
        );
        if let Some(s) = &mut self.outstanding {
            s.retirement.get_or_insert_with(Default::default);
        }
    }
    pub fn retiring(&self) -> bool {
        self.outstanding
            .as_ref()
            .is_some_and(|s| s.retirement.is_some())
    }
    pub fn retirement_service(&mut self, now: Instant, run: bool) -> Option<Instant> {
        let s = self.outstanding.as_mut()?;
        let budget = s.retirement.as_mut()?;
        budget.run(now, run);
        budget
            .deadline(SAMPLE_LIMIT)
            .map(|limit| s.poll_at.min(limit))
    }
    pub fn admit_retirement(&self, now: Instant) -> Result<(), HostError> {
        let s = self.outstanding.as_ref().ok_or("Missing revoked slot")?;
        if s.retirement
            .as_ref()
            .ok_or("Unrevoked slot")?
            .exhausted(now, SAMPLE_LIMIT)
        {
            return Err(Fault::AlphaTimeout.attach("Direct stale alpha retirement expired"));
        }
        Ok(())
    }
    pub fn discard_retired(&mut self) -> Result<(), HostError> {
        if !self.retiring() || !self.has_completed_sample() {
            return Err("Missing retired alpha".into());
        }
        let slot = self.outstanding.as_ref().unwrap();
        if slot.capture.generation == self.generation {
            return Err("Retirement without application revocation".into());
        }
        let sample = slot.completed.as_ref().unwrap();
        validate_sample(self.extent, sample)?;
        self.apply_sample(Instant::now, |_| {
            Err("Revoked alpha attempted installation".into())
        })
    }

    fn matches_pending_cut(&self, capture: Capture) -> bool {
        self.pending_cut.is_some_and(|(cut, _)| {
            capture.selection.map(|selection| selection.id)
                == cut.selection.map(|selection| selection.id)
                && capture.ordinal >= cut.ordinal
                && capture.generation == cut.generation
        })
    }

    /// What the log may tell about the frame about to be recorded.
    pub(crate) fn tell(&mut self, telling: Telling) {
        self.telling = telling;
    }

    /// A new selection in a run in which a hand could keep her going.
    fn log_privately(
        &mut self,
        capture: Capture,
        selection: Selection,
        returned: Instant,
        elapsed: Duration,
    ) {
        if self.telling != Telling::Nothing {
            self.retire_cut("superseded");
            self.logged_seq += 1;
            self.log_cut(format_args!(
                "returned={returned:?} selection={} pose={:?} facing={:?} view={:?} ordinal={} eligible_elapsed={elapsed:?}",
                self.logged_seq, selection.pose, selection.facing, selection.view, capture.ordinal,
            ));
        }
        self.latest_selection_id = selection.id;
        self.pending_cut =
            (self.telling == Telling::Brief).then_some((capture.retained(), returned));
    }

    fn log_cut(&self, message: std::fmt::Arguments<'_>) {
        crate::developer_input::diagnostic(format_args!("coverage {message}"));
    }

    fn retire_cut(&mut self, reason: &str) {
        if let Some((capture, _)) = self.pending_cut.take() {
            self.log_cut(format_args!(
                "selection={} ordinal={} {reason}",
                self.logged_seq, capture.ordinal
            ));
        }
    }

    pub fn invalidate(&mut self) {
        self.retire_cut("invalidated");
        self.coverage = None;
        self.recovery = None;
        self.redraw = None;
        self.startup_sample_deadline = None;
        self.presented = false;
    }

    pub fn log_summary(&mut self, active_elapsed: Duration) {
        self.retire_cut("owner closing");
        loud!(
            Out,
            "[DIRECT] active_elapsed={active_elapsed:?} evaluated_pose={:?} scheduled_attempts={} coverage_holds={} sample_only_returns={} positive_evaluations={} lattice_skips={} scheduled_refusals={} redraw_refusals={} present_returns={} alpha_completed={} alpha_accepted={} alpha_checked_sets={} alpha_discarded={}",
            self.pose_time, self.scheduled_attempts, self.coverage_holds, self.sample_only_returns,
            self.positive_evaluations, self.lattice_skips, self.scheduled_refusals,
            self.redraw_refusals, self.presents, self.completed, self.applied, self.shape_sets,
            self.discarded,
        );
    }
}

/// Pixel areas of old-only and new-only coverage on the existing client lattice.
fn coverage_difference(old: &HitRegion, new: &HitRegion) -> (u64, u64) {
    let width = |span: &RowSpan| (span.end_x - span.start_x) as u64;
    let mut old_spans = old.spans().iter().peekable();
    let mut new_spans = new.spans().iter().peekable();
    let mut intersection = 0;
    while let (Some(a), Some(b)) = (old_spans.peek(), new_spans.peek()) {
        if a.y == b.y {
            intersection += (a.end_x.min(b.end_x) - a.start_x.max(b.start_x)).max(0) as u64;
        }
        if (a.y, a.end_x) <= (b.y, b.end_x) {
            old_spans.next();
        } else {
            new_spans.next();
        }
    }
    (
        old.spans().iter().map(width).sum::<u64>() - intersection,
        new.spans().iter().map(width).sum::<u64>() - intersection,
    )
}

fn validate_sample(extent: ClientExtent, sample: &AlphaSample) -> Result<usize, HostError> {
    let size = extent.size();
    let [width, height] = sample.extent.map(|edge| edge as usize);
    if width == 0
        || height == 0
        || sample.extent[0].checked_mul(2) != Some(size.width)
        || sample.extent[1].checked_mul(2) != Some(size.height)
        || !(width..=width.next_multiple_of(256)).contains(&sample.stride)
        || sample.stride.checked_mul(height) != Some(sample.bytes.len())
    {
        return Err("Direct alpha sample has incompatible extent or stride".into());
    }
    Ok(width)
}
pub(crate) fn alpha_region(
    extent: ClientExtent,
    sample: AlphaSample,
) -> Result<HitRegion, HostError> {
    let width = validate_sample(extent, &sample)?;
    // Keep the prototype's threshold, expanding both axes conservatively.
    let mut spans = Vec::new();
    for (y, row) in sample.bytes.chunks_exact(sample.stride).enumerate() {
        let mut row = row[..width].iter().enumerate().peekable();
        let mut runs = Vec::new();
        while let Some((start, &alpha)) = row.next() {
            if alpha >= 8 {
                let mut end = start + 1;
                while row.next_if(|(_, alpha)| **alpha >= 8).is_some() {
                    end += 1;
                }
                runs.push((start, end));
            }
        }
        for dy in 0..2 {
            for &(start, end) in &runs {
                spans.push(RowSpan {
                    y: i32::try_from(y * 2 + dy)?,
                    start_x: i32::try_from(start * 2)?,
                    end_x: i32::try_from(end * 2)?,
                });
            }
        }
    }
    HitRegion::new(extent, spans)
        .map_err(|error| format!("Invalid direct alpha coverage: {error:?}").into())
}

pub(crate) fn call<T>(
    phase: &'static str,
    service: impl FnOnce() -> Result<T, HostError>,
) -> Result<T, HostError> {
    match catch_unwind(AssertUnwindSafe(service)) {
        Ok(result) => result.map_err(|error| {
            // The presenter may have attached a class of its own.
            let fault = match Fault::of(&*error) {
                Fault::Other => match phase {
                    "present" | "wake redraw" | "alpha poll" | "retire alpha" => {
                        Fault::PresenterPresent
                    }
                    "reaction" => Fault::PresenterReactionContract,
                    "region" => Fault::PresenterRegionContract,
                    _ => Fault::Other,
                },
                fault => fault,
            };
            fault.attach(format!("Direct presenter {phase}: {error}"))
        }),
        Err(panic) => {
            let detail = panic
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| panic.downcast_ref::<&str>().copied())
                .unwrap_or("unknown panic payload");
            Err(Fault::PresenterPanic
                .attach(format!("Direct presenter {phase} panicked: {detail}")))
        }
    }
}

// Validate the client canvas before native setup. This also bounds the alpha
// conversion and X11 coordinate range independently of presenter output.
pub fn validate_extent(extent: ClientExtent) -> Result<(), HostError> {
    let Size { width, height } = extent.size();
    if width > 1024 || height > 1024 || width % 2 != 0 || height % 2 != 0 {
        return Err("Unsupported direct fixed canvas".into());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn install_test_coverage(
    runtime: &mut crate::ProbeRuntime,
    lineage: u32,
    now: Instant,
    empty: bool,
) {
    let extent = runtime.frames.initial_extent();
    let mut body = DirectBody::new(extent, lineage, Settings::default(), now);
    let capture = body.initial_capture();
    let size = extent.size();
    let stride = (size.width / 2) as usize;
    body.prepared(capture, now);
    body.note_poll(
        Some(AlphaSample {
            capture,
            extent: [size.width / 2, size.height / 2],
            stride,
            bytes: vec![if empty { 0 } else { 255 }; stride * (size.height / 2) as usize],
        }),
        now,
    )
    .unwrap();
    body.apply_sample(|| now, |_| Ok(())).unwrap();
    body.startup_sample_deadline = None;
    body.finish_present(Present::Returned(None), None, now, now)
        .unwrap();
    runtime.direct = Some(body);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        control, geometry, tests::test_window, BodyAvailability, InputPlacement, ProbeRuntime,
    };
    use x11rb::protocol::xproto::{MapNotifyEvent, MAP_NOTIFY_EVENT};

    fn extent() -> ClientExtent {
        ClientExtent::new(Size::new(4, 4)).unwrap()
    }

    fn new_body(lineage: u32, now: Instant) -> DirectBody {
        DirectBody::new(extent(), lineage, Settings::default(), now)
    }

    fn sample_for(capture: Capture, bytes: [u8; 4]) -> AlphaSample {
        AlphaSample {
            capture,
            extent: [2, 2],
            stride: 2,
            bytes: bytes.to_vec(),
        }
    }

    fn sample(bytes: [u8; 4]) -> AlphaSample {
        sample_for(new_body(1, Instant::now()).initial_capture(), bytes)
    }

    fn start_coverage(state: &mut DirectBody, bytes: [u8; 4], now: Instant) {
        let capture = state.initial_capture();
        state.prepared(capture, now);
        state
            .note_poll(Some(sample_for(capture, bytes)), now)
            .unwrap();
        state.apply_sample(|| now, |_| Ok(())).unwrap();
        state.startup_sample_deadline = None;
    }

    fn running_body(lineage: u32, bytes: [u8; 4], now: Instant) -> DirectBody {
        let mut body = new_body(lineage, now);
        start_coverage(&mut body, bytes, now);
        body.finish_present(Present::Returned(None), None, now, now)
            .unwrap();
        body
    }

    #[test]
    fn transitions_are_off_by_default_bounded_and_require_semantics() {
        let defaults = IntentOptions::default();
        assert!(defaults.transition_duration.is_zero());
        defaults.validate().unwrap();
        let options = |semantics, transition_duration| IntentOptions {
            semantics,
            transition_duration,
            ..defaults
        };
        options(true, MAX_TRANSITION_DURATION).validate().unwrap();
        for refused in [
            options(false, Duration::from_millis(1)),
            options(true, MAX_TRANSITION_DURATION + Duration::from_nanos(1)),
        ] {
            assert!(refused.validate().is_err(), "{refused:?}");
        }
    }

    #[test]
    fn cut_provenance_changes_only_on_return_and_matching_alpha_can_be_equal() {
        let now = Instant::now();
        let positive = Duration::from_millis(16);
        let mut body = running_body(1, [255, 0, 0, 0], now);
        let mut step = body.step(positive, positive, positive).unwrap().unwrap();
        let selection = Selection {
            id: 1,
            pose: Pose::Walk,
            ..Selection::default()
        };
        let unstamped = step.pose;
        step.pose = step.pose.with_selection(selection);
        body.finish_present(Present::Retry, Some((step, positive)), now, now)
            .unwrap();
        assert!(body.pending_cut.is_none());
        assert_eq!(body.next_mask, Duration::ZERO);
        let mismatched = Present::Returned(Some(Submission {
            pose: unstamped,
            alpha_submitted_at: Some(now),
        }));
        assert!(body
            .finish_present(mismatched, Some((step, positive)), now, now)
            .is_err());
        assert_eq!(body.ordinal, 0);
        finish_step(&mut body, now, positive, step);
        assert_eq!(body.latest_selection_id, 1);
        assert!(body.pending_cut.is_some());
        assert!(!body.matches_pending_cut(unstamped));
        body.note_poll(Some(sample_for(step.pose, [255, 0, 0, 0])), now)
            .unwrap();
        body.apply_sample(|| now, |_| panic!("equal region does not SET shape"))
            .unwrap();
        assert!(body.pending_cut.is_none());
        assert_eq!(body.shape_sets, 0);
        let a = alpha_region(extent(), sample([255, 0, 255, 0])).unwrap();
        let b = alpha_region(extent(), sample([255, 255, 0, 0])).unwrap();
        assert_eq!(coverage_difference(&a, &b), (4, 4));
        assert_eq!(coverage_difference(&a, &a), (0, 0));
    }

    #[test]
    fn fixed_alpha_uses_checked_stride_half_open_coverage_and_real_empty_sample() {
        let coverage = alpha_region(extent(), sample([8, 7, 0, 255])).unwrap();
        for x in 0..4 {
            for y in 0..4 {
                assert_eq!(
                    coverage.contains(geometry::Point::new(x, y)),
                    x / 2 == y / 2
                );
            }
        }
        assert!(alpha_region(extent(), sample([0; 4]))
            .unwrap()
            .spans()
            .is_empty());
        assert!(alpha_region(
            extent(),
            AlphaSample {
                stride: 1,
                ..sample([0; 4])
            }
        )
        .is_err());
        assert!(alpha_region(
            extent(),
            AlphaSample {
                extent: [1, 2],
                ..sample([0; 4])
            }
        )
        .is_err());
    }

    #[test]
    fn direct_startup_requires_returned_present_and_genuine_checked_empty_coverage() {
        for bytes in [[0; 4], [255; 4]] {
            let now = Instant::now();
            let window = test_window();
            let mut runtime =
                ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
                    .placed_at(crate::tests::TEST_ORIGIN);
            runtime.direct = Some(new_body(window.window, now));
            runtime.arm_map_input_sync(9);
            runtime.body = BodyAvailability::Ready;
            assert!(!runtime.direct_startup_ready(&window));
            start_coverage(runtime.direct.as_mut().unwrap(), bytes, now);
            let map = MapNotifyEvent {
                response_type: MAP_NOTIFY_EVENT,
                sequence: 9,
                window: window.window,
                event: window.window,
                override_redirect: false,
            };
            let synthetic = MapNotifyEvent {
                response_type: MAP_NOTIFY_EVENT | 0x80,
                ..map
            };
            runtime
                .synchronize_placed_map_input_with(&synthetic, &window, 9, |_| {
                    panic!("synthetic map cannot enable input")
                })
                .unwrap();
            assert!(!runtime.body_input_ready());
            runtime
                .synchronize_placed_map_input_with(&map, &window, 9, |region| {
                    assert_eq!(region.spans().is_empty(), bytes == [0; 4]);
                    Ok(10)
                })
                .unwrap();
            assert!(runtime.body_input_ready());
            assert!(!runtime.direct_startup_ready(&window));
            let direct = runtime.direct.as_mut().unwrap();
            direct
                .finish_present(Present::Retry, None, now, now)
                .unwrap();
            assert!(!runtime.direct_startup_ready(&window));
            runtime
                .direct
                .as_mut()
                .unwrap()
                .finish_present(Present::Returned(None), None, now, now)
                .unwrap();
            assert!(runtime.direct_startup_ready(&window));
            assert!(runtime.frames.committed().is_none());
        }
    }

    #[test]
    fn visibility_restore_reuses_frozen_coverage_without_presenter_service() {
        let now = Instant::now();
        let mut window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        runtime.direct = Some(running_body(
            window.window,
            [0; 4],
            now - Duration::from_secs(3600),
        ));
        runtime
            .fence_visibility_input_with(&mut window, || Ok(11), |_, _| Ok(()), |_| Ok(()))
            .unwrap();
        let geometry = geometry::Rect::new(window.x(), window.y(), 4, 4);
        let placement = InputPlacement {
            selected_monitor: 4,
            observed_monitor: 4,
            geometry,
            bounds: crate::desktop::checked_probe_bounds(geometry, extent().size()).unwrap(),
        };
        let evidence = control::VisibilityEvidence {
            destroyed: false,
            wm_state: control::WmState::Normal,
            map_state: control::Evidence::Readable(control::MapState::Viewable),
            hidden: control::Evidence::Readable(false),
            workspace: control::Workspace::Current,
            capability: control::Capability::Supported,
            coherent: true,
        };
        runtime.body = BodyAvailability::Ready;
        runtime
            .restore_visibility_input_with(&window, evidence, &placement, |region| {
                assert!(region.spans().is_empty());
                Ok(12)
            })
            .unwrap();
        assert!(runtime.body_input_ready());
        assert!(runtime.direct_service_at(&window, false, now).is_some());
        assert!(runtime.direct_service_at(&window, true, now).is_none());
        runtime.pending_move = Some(geometry.origin());
        assert!(runtime.direct_service_at(&window, false, now).is_none());
    }

    #[test]
    fn terminal_retry_and_recoverable_unwind_are_reported() {
        let now = Instant::now();
        let mut state = running_body(1, [0; 4], now);
        state.request_redraw(now);
        state
            .finish_present(Present::Retry, None, now, now)
            .unwrap();
        state.request_redraw(now);
        assert_eq!(state.redraw_at(), Some(now + SURFACE_RETRY));
        assert!(state
            .finish_present(Present::Retry, None, now, now + SURFACE_RETRY)
            .is_err());
        let failure = call::<()>("fixture", || panic!("native unwind"));
        assert!(failure.unwrap_err().to_string().contains("native unwind"));
    }

    fn schedule(
        body: &mut DirectBody,
        now: Instant,
        elapsed: Duration,
        delta: Duration,
    ) -> RenderStep {
        let step = body
            .step(elapsed, delta, delta)
            .unwrap()
            .expect("expected one submission");
        finish_step(body, now, elapsed, step);
        step
    }

    fn finish_step(body: &mut DirectBody, now: Instant, elapsed: Duration, step: RenderStep) {
        let submission = Submission {
            pose: step.pose,
            alpha_submitted_at: step.sample.then_some(now),
        };
        body.finish_present(
            Present::Returned(Some(submission)),
            Some((step, elapsed)),
            now,
            now,
        )
        .unwrap();
    }

    #[test]
    fn identical_coverage_advances_provenance_and_changed_empty_is_one_set() {
        let now = Instant::now();
        let mut body = running_body(1, [255; 4], now);
        let d = Duration::from_millis(20);
        let mut sets = 0;
        for (n, bytes) in [(1, [255; 4]), (2, [0; 4]), (3, [0; 4])] {
            let turn = now + d * n;
            let step = schedule(&mut body, turn, d * n, d);
            assert!(step.sample);
            body.note_poll(Some(sample_for(step.pose, bytes)), turn)
                .unwrap();
            body.apply_sample(
                || turn,
                |region| {
                    assert!(region.spans().is_empty());
                    sets += 1;
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(body.coverage.as_ref().unwrap().provenance, step.pose);
        }
        assert_eq!(sets, 1);
        assert!(body.region().unwrap().spans().is_empty());
    }

    #[test]
    fn pre_fence_slot_retires_after_restore_without_applying_or_reuse() {
        let now = Instant::now();
        let mut window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        let mut body = running_body(window.window, [255; 4], now);
        let d = Duration::from_millis(20);
        let revoked = schedule(&mut body, now, d, d);
        runtime.direct = Some(body);
        runtime
            .fence_visibility_input_with(&mut window, || Ok(11), |_, _| Ok(()), |_| Ok(()))
            .unwrap();
        assert!(runtime
            .body_region()
            .unwrap()
            .contains(geometry::Point::new(0, 0)));
        assert_eq!(runtime.direct_service_at(&window, false, now), None);
        runtime.body = BodyAvailability::Ready;
        let geometry = geometry::Rect::new(window.x(), window.y(), 4, 4);
        let placement = InputPlacement {
            selected_monitor: 4,
            observed_monitor: 4,
            geometry,
            bounds: crate::desktop::checked_probe_bounds(geometry, extent().size()).unwrap(),
        };
        runtime
            .restore_visibility_input_with(&window, local_visibility(), &placement, |_| Ok(12))
            .unwrap();
        let body = runtime.direct.as_mut().unwrap();
        assert_ne!(revoked.pose.generation(), body.generation);
        assert!(!body.step(d * 2, d, d).unwrap().unwrap().sample);
        body.note_poll(None, now).unwrap();
        assert_eq!(body.poll_at(now), Some(now + SAMPLE_POLL));
        body.note_poll(Some(sample_for(revoked.pose, [0; 4])), now + SAMPLE_POLL)
            .unwrap();
        body.apply_sample(
            || now + SAMPLE_POLL,
            |_| panic!("revoked alpha attempted SET"),
        )
        .unwrap();
        assert!(body.step(d * 2, d, d).unwrap().unwrap().sample);
        assert!(body.region().unwrap().contains(crate::Point::new(0, 0)));
        assert_eq!(runtime.input_fence.enabled_after, Some(12));
        assert!(runtime.body_input_ready());
    }

    fn local_visibility() -> control::VisibilityEvidence {
        control::VisibilityEvidence {
            destroyed: false,
            wm_state: control::WmState::Normal,
            map_state: control::Evidence::Readable(control::MapState::Viewable),
            hidden: control::Evidence::Readable(false),
            workspace: control::Workspace::Current,
            capability: control::Capability::Supported,
            coherent: true,
        }
    }

    #[test]
    fn alpha_rejects_wrong_slot_order_transform_and_malformed_bytes() {
        let now = Instant::now();
        for corrupt in 0..6 {
            let mut body = running_body(7, [255; 4], now);
            let d = Duration::from_millis(20);
            let step = schedule(&mut body, now, d, d);
            let mut alpha = sample_for(step.pose, [0; 4]);
            match corrupt {
                0 => alpha.capture.lineage = 8,
                1 => alpha.capture.ordinal -= 1,
                2 => alpha.capture.pose_time += d,
                3 => alpha.capture.extent = ClientExtent::new(Size::new(8, 8)).unwrap(),
                4 => alpha.stride = usize::MAX,
                _ => {
                    alpha.bytes.pop();
                }
            }
            body.note_poll(Some(alpha), now).unwrap();
            assert!(body
                .apply_sample(|| now, |_| panic!("invalid alpha attempted SET"))
                .is_err());
            assert_eq!(body.coverage.as_ref().unwrap().provenance.ordinal, 0);
        }
    }

    #[test]
    fn expired_completed_slot_retires_and_stalled_required_slot_terminates() {
        let now = Instant::now();
        let mut body = running_body(7, [255; 4], now);
        let d = Duration::from_millis(20);
        let step = schedule(&mut body, now, d, d);
        let expires = now + SAMPLE_LIMIT;
        body.note_poll(None, expires - Duration::from_millis(1))
            .unwrap();
        assert_eq!(body.poll_at(now), Some(expires));
        assert!(body.note_poll(None, expires).is_err());
        let resumed = expires + Duration::from_secs(3600);
        assert!(body.region().is_some());
        body.note_poll(Some(sample_for(step.pose, [0; 4])), resumed)
            .unwrap();
        body.apply_sample(|| resumed, |_| panic!("expired alpha attempted SET"))
            .unwrap();
        assert!(body.outstanding.is_none());
        assert_eq!(body.discarded, 1);
        for n in 2..=5 {
            schedule(&mut body, resumed, d * n, d);
        }
        let entered = d * 6;
        assert!(body.step(entered, d, d).unwrap().is_none());
        assert!(body.region().is_some());
        assert!(body
            .step(entered + COVERAGE_RECOVERY_LIMIT, d, d)
            .unwrap_err()
            .to_string()
            .contains("coverage recovery expired"));
    }

    #[test]
    fn alpha_expiry_is_rechecked_after_geometry_conversion_before_the_checked_set() {
        let now = Instant::now();
        let mut body = running_body(7, [255; 4], now);
        let d = Duration::from_millis(20);
        let step = schedule(&mut body, now, d, d);
        body.note_poll(Some(sample_for(step.pose, [0; 4])), now)
            .unwrap();
        let age_check = std::cell::Cell::new(now);
        body.apply_sample(
            || age_check.replace(now + SAMPLE_LIMIT),
            |_| panic!("expired conversion attempted checked SET"),
        )
        .unwrap();
        assert_eq!(body.discarded, 1);
        assert_eq!(body.coverage.as_ref().unwrap().provenance.ordinal(), 0);
    }

    #[test]
    fn outstanding_interest_is_bounded_and_suppressed_during_gesture_or_control() {
        let now = Instant::now();
        let window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        let mut body = running_body(window.window, [255; 4], now);
        let d = Duration::from_millis(20);
        schedule(&mut body, now, d, d);
        body.note_poll(None, now).unwrap();
        runtime.direct = Some(body);
        runtime.body = BodyAvailability::Ready;
        runtime.input_fence.enabled_after = Some(10);
        assert_eq!(
            runtime.direct_service_at(&window, false, now),
            Some(now + SAMPLE_POLL)
        );
        assert_eq!(runtime.direct_service_at(&window, true, now), None);
        runtime.pending_move = Some(window.confirmed_origin());
        assert_eq!(runtime.direct_service_at(&window, false, now), None);
        runtime.pending_move = None;
        runtime.interaction.handle_right_press(42);
        assert_eq!(runtime.direct_service_at(&window, false, now), None);
    }

    fn interactive_body(now: Instant) -> (ProbeRuntime, crate::ManagedProbeWindow) {
        let window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        runtime.direct = Some(running_body(window.window, [255; 4], now));
        runtime.body = BodyAvailability::Ready;
        runtime.input_fence.enabled_after = Some(10);
        (runtime, window)
    }

    fn press_body(
        runtime: &mut ProbeRuntime,
        window: &mut crate::ManagedProbeWindow,
        now: Instant,
        button: u8,
    ) {
        use x11rb::protocol::xproto::{ButtonPressEvent, GrabStatus, BUTTON_PRESS_EVENT};

        let origin = window.confirmed_origin();
        let hit = runtime.body_region().unwrap().spans()[0];
        let press = ButtonPressEvent {
            response_type: BUTTON_PRESS_EVENT,
            detail: button,
            root: 1,
            event: window.window,
            root_x: origin.x.try_into().unwrap(),
            root_y: origin.y.try_into().unwrap(),
            event_x: hit.start_x.try_into().unwrap(),
            event_y: hit.y.try_into().unwrap(),
            same_screen: true,
            time: 40,
            ..Default::default()
        };
        runtime
            .body_press_with(
                window,
                &press,
                1,
                false,
                || now,
                |_, _| Ok(origin),
                |_, _| Ok((GrabStatus::SUCCESS, 11)),
                None,
            )
            .unwrap();
    }

    #[test]
    fn both_presses_keep_the_direct_clock_and_pause_the_cpu_clock() {
        let start = Instant::now();
        let period = Duration::from_millis(20);
        for button in [1, 3] {
            for direct in [true, false] {
                let (mut runtime, mut window) = if direct {
                    interactive_body(start)
                } else {
                    let mut runtime = ProbeRuntime::test_input_enabled();
                    runtime.body = BodyAvailability::Ready;
                    (runtime, test_window())
                };
                runtime.frame_timing.rearm_direct(start, period).unwrap();
                runtime
                    .refresh_frame_eligibility(start, &window, false)
                    .unwrap();
                let due = start + period;
                assert_eq!(runtime.frame_timing.deadline(), Some(due));
                press_body(&mut runtime, &mut window, due, button);
                assert!(runtime.pointer.is_grabbed());
                assert_eq!(runtime.frame_timing.deadline(), direct.then_some(due));
                assert_eq!(runtime.frame_eligible(&window, false), direct);
            }
        }
    }

    #[test]
    fn direct_capture_admission_requires_live_matching_host_facts() {
        use crate::geometry::Point;
        use crate::layer::{Layer, ObservedLayer};
        use crate::runtime_movement::MovementOwner;
        use crate::x11::menu::MenuPopup;
        use crate::x11::pointer::CaptureOwner;
        use x11rb::protocol::xproto::GrabStatus;

        let now = Instant::now();
        let (mut runtime, mut window) = interactive_body(now);
        runtime.direct.as_mut().unwrap().request_redraw(now);
        let admitted = |runtime: &ProbeRuntime, window: &crate::ManagedProbeWindow, expected| {
            assert_eq!(runtime.frame_eligible(window, false), expected);
            assert_eq!(
                runtime.direct_service_at(window, false, now),
                expected.then_some(now)
            );
        };
        admitted(&runtime, &window, true);
        assert!(runtime
            .pointer
            .acquire_with(CaptureOwner::BodyLeft, || Err(
                "lost acquisition reply".into()
            ))
            .is_err());
        admitted(&runtime, &window, false);
        runtime.pointer.release_with(|| Ok(())).unwrap();

        press_body(&mut runtime, &mut window, now, 3);
        admitted(&runtime, &window, true);
        let deadline = runtime.safety.deadline.unwrap();
        assert_eq!(runtime.direct_service_at(&window, false, deadline), None);
        assert!(!runtime.input_obligations_settled());
        assert!(runtime.safety.deadline.unwrap() > now);
        assert!(!runtime.frame_eligible(&window, true));
        assert_eq!(runtime.direct_service_at(&window, true, now), None);

        let origin = window.confirmed_origin();
        runtime.pending_move = Some(origin);
        admitted(&runtime, &window, false);
        runtime.pending_move = None;
        window.in_flight_moves.push_back(origin);
        admitted(&runtime, &window, false);
        window.in_flight_moves.clear();
        runtime.confirmation_deadline = Some(deadline);
        admitted(&runtime, &window, false);
        runtime.confirmation_deadline = None;
        runtime.final_target = Some(origin);
        admitted(&runtime, &window, false);
        runtime.final_target = None;
        for owner in [
            MovementOwner::Drag,
            MovementOwner::Gravity,
            MovementOwner::Directed,
        ] {
            runtime.movement_owner = owner;
            admitted(&runtime, &window, false);
        }
        runtime.movement_owner = MovementOwner::None;
        runtime.correction = Some((origin, now));
        admitted(&runtime, &window, false);
        runtime.correction = None;
        runtime
            .layers
            .begin(Layer::Above, ObservedLayer::Normal, now);
        admitted(&runtime, &window, false);
        runtime.layers.abort();
        runtime.display.simulate_absence(true);
        admitted(&runtime, &window, false);
        runtime.display.simulate_absence(false);
        runtime.display.layout = true;
        admitted(&runtime, &window, false);
        runtime.display.layout = false;
        runtime.input_fence.blocked = true;
        admitted(&runtime, &window, false);
        runtime.input_fence.blocked = false;
        runtime.body = BodyAvailability::Unavailable;
        admitted(&runtime, &window, false);
        runtime.body = BodyAvailability::Ready;
        let coverage = runtime.direct.as_mut().unwrap().coverage.take();
        admitted(&runtime, &window, false);
        runtime.direct.as_mut().unwrap().coverage = coverage;

        runtime
            .interaction
            .handle_opening_release(3, 41, 0, origin, true);
        runtime.pointer.automatic_right_finished().unwrap();
        runtime.menu_generation = 2;
        runtime
            .acquire_menu_with(MenuPopup::test_popup(99, 2), Point::new(0, 0), || {
                Ok((GrabStatus::SUCCESS, 12))
            })
            .unwrap();
        admitted(&runtime, &window, true);
        for (window_id, generation) in [(98, 2), (99, 1)] {
            runtime.pointer.release_with(|| Ok(())).unwrap();
            runtime
                .pointer
                .acquire_with(
                    CaptureOwner::Menu {
                        window: window_id,
                        generation,
                    },
                    || Ok((GrabStatus::SUCCESS, 13)),
                )
                .unwrap();
            admitted(&runtime, &window, false);
        }
        runtime.pointer.release_with(|| Ok(())).unwrap();
        runtime
            .pointer
            .acquire_with(
                CaptureOwner::Menu {
                    window: 99,
                    generation: 2,
                },
                || Ok((GrabStatus::SUCCESS, 14)),
            )
            .unwrap();
        runtime.menu_generation += 1;
        admitted(&runtime, &window, false);
        runtime.menu_generation -= 1;
        runtime.pointer.require_transition_release();
        admitted(&runtime, &window, false);
        assert!(runtime
            .cancel_menu_with(
                &mut window,
                |pointer| pointer.release_with(|| Ok(())).map(|_| ()),
                |_| Err("lost popup destruction reply".into()),
            )
            .is_err());
        assert_eq!(runtime.interaction.state(), crate::InteractionState::Idle);
        assert!(runtime.menu.is_some());
        admitted(&runtime, &window, false);
    }

    #[test]
    fn direct_drag_preserves_due_slot_until_transient_obligations_and_return_settle() {
        use crate::availability::{Decision, Return};
        use crate::{HostAction, Point};

        let start = Instant::now();
        let period = Duration::from_millis(20);
        let (mut runtime, mut window) = interactive_body(start);
        runtime.frame_timing.rearm_direct(start, period).unwrap();
        runtime
            .refresh_frame_eligibility(start, &window, false)
            .unwrap();
        let due = start + period;
        let before = start + period / 2;
        press_body(&mut runtime, &mut window, before, 1);
        runtime
            .refresh_frame_eligibility(before, &window, false)
            .unwrap();
        assert!(runtime.frame_eligible(&window, false));
        assert_eq!(runtime.direct_service_at(&window, false, before), Some(due));
        assert!(!runtime.input_obligations_settled());

        let origin = window.confirmed_origin();
        let bounds = geometry::ValidOriginBounds::new(-32768, 32767, -32768, 32767);
        let pointer = Point::new(origin.x + 20, origin.y);
        let HostAction::MoveWindow { target } =
            runtime.interaction.handle_motion(pointer, 41, &bounds)
        else {
            panic!("expected a root-space drag");
        };
        runtime.pending_move = Some(target);
        runtime
            .refresh_frame_eligibility(due, &window, false)
            .unwrap();
        assert_eq!(runtime.frame_timing.deadline(), Some(due));
        assert_eq!(runtime.direct_service_at(&window, false, due), None);

        // Model the existing flush leaving one position request in flight.
        window
            .in_flight_moves
            .push_back(runtime.pending_move.take().unwrap());
        runtime.confirmation_deadline = Some(due + period * 4);
        runtime.safety.observed(true, 12);
        runtime
            .refresh_frame_eligibility(due, &window, false)
            .unwrap();
        assert_eq!(runtime.frame_timing.deadline(), Some(due));
        assert_eq!(runtime.direct_service_at(&window, false, due), None);
        assert!(!runtime.apply_safety(due, Some(11)));
        assert_eq!(runtime.direct_service_at(&window, false, due), None);
        assert!(!runtime.apply_safety(due, Some(12)));
        assert_eq!(runtime.direct_service_at(&window, false, due), Some(due));
        assert!(!runtime.settled_movement_ready(&window, true, false));
        assert_eq!(
            runtime.frame_timing.direct_times(due).unwrap(),
            (period, period, period)
        );

        let returned = due + period / 2;
        runtime.display.pending = Some(Return {
            began: due,
            returned,
            opportunity: Some(Some(period)),
            stop: None,
            decision: Decision::Complete,
        });
        runtime.pending_move = Some(target);
        runtime.safety.observed(true, 13);
        runtime
            .refresh_frame_eligibility(returned, &window, false)
            .unwrap();
        assert_eq!(runtime.display.pending.as_ref().unwrap().stop, None);
        assert_eq!(runtime.frame_timing.deadline(), Some(due));
        runtime.settle_return(false).unwrap();
        assert_eq!(runtime.frame_timing.deadline(), Some(due + period));
        assert_eq!(
            runtime.frame_timing.direct_times(due + period).unwrap().1,
            period
        );

        // An actual display loss still records the stop and settles the admitted return.
        let began = due + period;
        let stopped = began + period / 2;
        runtime.display.pending = Some(Return {
            began,
            returned: stopped,
            opportunity: Some(Some(period * 2)),
            stop: None,
            decision: Decision::Complete,
        });
        runtime.display.simulate_absence(true);
        runtime
            .refresh_frame_eligibility(stopped, &window, false)
            .unwrap();
        assert_eq!(
            runtime.display.pending.as_ref().unwrap().stop,
            Some(stopped)
        );
        runtime.settle_return(false).unwrap();
        assert_eq!(runtime.frame_timing.deadline(), None);
        assert_eq!(
            runtime.frame_timing.elapsed_at(stopped + period).unwrap(),
            stopped - start
        );
    }

    #[test]
    fn direct_startup_and_first_present_keep_separate_dispatch_and_clock_admission() {
        let now = Instant::now();
        let (mut runtime, window) = interactive_body(now);
        runtime.body = BodyAvailability::AwaitingMap;
        let mut body = new_body(window.window, now);
        let capture = body.initial_capture();
        body.prepared(capture, now);
        body.note_poll(Some(sample_for(capture, [0; 4])), now)
            .unwrap();
        runtime.direct = Some(body);
        assert!(!runtime.frame_eligible(&window, false));
        assert_eq!(runtime.direct_service_at(&window, false, now), Some(now));
        runtime.pointer.require_transition_release();
        assert_eq!(runtime.direct_service_at(&window, false, now), None);
        runtime.pointer.release_with(|| Ok(())).unwrap();
        runtime
            .apply_direct_sample_with(
                || now,
                |_| panic!("startup coverage waits for map reconciliation"),
                |_| panic!("valid startup coverage"),
            )
            .unwrap();

        let body = runtime.direct.as_mut().unwrap();
        body.startup_sample_deadline = None;
        body.request_redraw(now);
        runtime.body = BodyAvailability::Ready;
        assert!(runtime.body_input_ready());
        assert!(!runtime.frame_eligible(&window, false));
        assert!(!runtime.direct_startup_ready(&window));
        assert_eq!(runtime.direct_service_at(&window, false, now), Some(now));
        let body = runtime.direct.as_mut().unwrap();
        body.finish_present(Present::Returned(None), None, now, now)
            .unwrap();
        assert!(runtime.frame_eligible(&window, false));
        assert!(runtime.direct_startup_ready(&window));

        let body = runtime.direct.as_mut().unwrap();
        let period = Duration::from_millis(20);
        schedule(body, now, period, period);
        body.retire_on_wake();
        assert!(!runtime.frame_eligible(&window, false));
        assert_eq!(runtime.direct_service_at(&window, false, now), None);
    }

    #[test]
    fn captured_alpha_installs_changed_and_empty_input_without_a_new_fence() {
        use crate::geometry::Point;
        use crate::InteractionState;

        let start = Instant::now();
        let (mut runtime, mut window) = interactive_body(start);
        press_body(&mut runtime, &mut window, start, 3);
        let period = Duration::from_millis(20);
        let point = Point::new(0, 0);
        assert!(runtime.body_region().unwrap().contains(point));
        for (index, bytes) in [[0, 255, 255, 255], [0; 4], [0; 4], [255; 4]]
            .into_iter()
            .enumerate()
        {
            let elapsed = period * (index as u32 + 1);
            let now = start + elapsed;
            let body = runtime.direct.as_mut().unwrap();
            let step = schedule(body, now, elapsed, period);
            body.note_poll(Some(sample_for(step.pose, bytes)), now)
                .unwrap();
            assert_eq!(runtime.direct_service_at(&window, false, now), Some(now));
            assert_eq!(runtime.input_fence.enabled_after, Some(10));
            if index < 3 {
                let mut sets = 0;
                runtime
                    .apply_direct_sample_with(
                        || now,
                        |region| {
                            sets += 1;
                            assert!(!region.contains(point));
                            assert_eq!(region.spans().is_empty(), index == 1);
                            Ok(20)
                        },
                        |_| panic!("valid sample must not fence input"),
                    )
                    .unwrap();
                assert_eq!(sets, usize::from(index < 2));
                assert_eq!(runtime.input_fence.enabled_after, Some(10));
                assert!(runtime.frame_eligible(&window, false));
                assert_eq!(runtime.body_region().unwrap().spans().is_empty(), index > 0);
                assert!(!runtime.body_hit(crate::geometry::CanvasPoint::new(point.x, point.y)));
                assert!(matches!(
                    runtime.interaction.state(),
                    InteractionState::RightPressed { .. }
                ));
                continue;
            }
            let error = runtime
                .apply_direct_sample_with(
                    || now,
                    |region| {
                        assert!(region.contains(point));
                        Err("checked shape failed".into())
                    },
                    |runtime| {
                        assert!(runtime.body_region().is_none());
                        runtime.fence_visibility_input_with(
                            &mut window,
                            || Err("empty shape failed".into()),
                            |_, _| Err("checked ungrab failed".into()),
                            |_| panic!("no popup resources"),
                        )
                    },
                )
                .unwrap_err();
            assert_eq!(error.to_string(), "checked shape failed");
            assert!(runtime.pointer.has_transition_release_debt());
            assert_eq!(
                runtime.pointer.owner(),
                Some(crate::CaptureOwner::OpeningRight)
            );
            assert!(!runtime.input_fence.empty_confirmed);
            assert_eq!(runtime.input_fence.enabled_after, Some(10));
            assert!(!runtime.frame_eligible(&window, false));
            assert_eq!(runtime.direct_service_at(&window, false, now), None);
        }
    }

    #[test]
    fn missing_or_uncertain_coverage_cannot_enable_visibility_or_start_gpu_service() {
        let now = Instant::now();
        let window = test_window();
        let geometry = geometry::Rect::new(window.x(), window.y(), 4, 4);
        let placement = InputPlacement {
            selected_monitor: 4,
            observed_monitor: 4,
            geometry,
            bounds: crate::desktop::checked_probe_bounds(geometry, extent().size()).unwrap(),
        };
        for valid in [false, true] {
            let mut runtime =
                ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
                    .placed_at(crate::tests::TEST_ORIGIN);
            let mut body = running_body(window.window, [0; 4], now);
            if !valid {
                body.coverage = None;
            }
            runtime.direct = Some(body);
            runtime.body = BodyAvailability::Ready;
            runtime.input_fence.blocked = true;
            runtime.input_fence.empty_confirmed = true;
            let mut calls = 0;
            assert!(runtime
                .restore_visibility_input_with(&window, local_visibility(), &placement, |_| {
                    calls += 1;
                    Err("uncertain shape".into())
                })
                .is_err());
            assert_eq!(calls, usize::from(valid));
            assert!(!runtime.body_input_ready());
            assert_eq!(runtime.direct_service_at(&window, false, now), None);
        }
    }

    #[test]
    fn queued_direct_press_uses_server_routing_after_shrink_and_empty_but_release_uses_coverage() {
        let now = Instant::now();
        let window = test_window();
        let point = crate::Point::new(0, 0);
        for next in [[0; 4], [0, 255, 255, 255]] {
            let mut runtime =
                ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
                    .placed_at(crate::tests::TEST_ORIGIN);
            let mut body = running_body(window.window, [255; 4], now);
            let pressed = x11rb::protocol::xproto::ButtonPressEvent {
                response_type: x11rb::protocol::xproto::BUTTON_PRESS_EVENT,
                detail: 1,
                root: 11,
                event: window.window,
                same_screen: true,
                ..Default::default()
            };
            assert!(body.region().unwrap().contains(point));
            let d = Duration::from_millis(20);
            let step = schedule(&mut body, now, d, d);
            body.note_poll(Some(sample_for(step.pose, next)), now)
                .unwrap();
            body.apply_sample(|| now, |_| Ok(())).unwrap();
            runtime.direct = Some(body);
            runtime.body = BodyAvailability::Ready;
            runtime.input_fence.enabled_after = Some(12);
            assert!(!runtime.rejects_body_event(
                &x11rb::protocol::Event::ButtonPress(pressed),
                window.window,
                12
            ));
            assert!(runtime.initial_body_hit(&pressed, 11));
            assert!(!runtime.body_hit(crate::geometry::CanvasPoint::new(point.x, point.y)));
            let on_release = runtime.body_hit(crate::geometry::CanvasPoint::new(point.x, point.y));
            let origin = window.confirmed_origin();
            let bounds = crate::geometry::ValidOriginBounds::new(-32768, 32767, -32768, 32767);
            assert_eq!(
                runtime
                    .interaction
                    .handle_left_press_on_body(origin, true, 20, origin),
                crate::HostAction::AcquireGrab { time: 20 }
            );
            runtime.interaction.on_grab_acquired();
            assert_eq!(
                runtime
                    .interaction
                    .handle_left_release_on_body(origin, on_release, 19, &bounds),
                crate::HostAction::None
            );
            assert_eq!(
                runtime
                    .interaction
                    .handle_left_release_on_body(origin, on_release, 21, &bounds),
                crate::HostAction::ReleaseGrab { time: 21 }
            );
            assert_eq!(
                runtime.interaction.handle_right_press_on_body(22, true),
                crate::HostAction::TrackOpening
            );
            assert_eq!(
                runtime
                    .interaction
                    .handle_opening_release(3, 23, 0, origin, on_release),
                crate::HostAction::OpeningFinished {
                    time: 23,
                    anchor: None
                }
            );
            assert_eq!(
                runtime.interaction.handle_right_press_on_body(24, true),
                crate::HostAction::TrackOpening
            );
            runtime.interaction.opening_chord(25);
            assert_eq!(
                runtime
                    .interaction
                    .handle_opening_release(3, 26, 0, origin, true),
                crate::HostAction::OpeningFinished {
                    time: 26,
                    anchor: None
                }
            );
            assert!(!runtime.initial_body_hit(
                &x11rb::protocol::xproto::ButtonPressEvent {
                    response_type: pressed.response_type | 0x80,
                    ..pressed
                },
                11
            ));

            assert!(!runtime.initial_body_hit(&pressed, 13));
            assert!(!runtime.initial_body_hit(
                &x11rb::protocol::xproto::ButtonPressEvent {
                    same_screen: false,
                    ..pressed
                },
                11
            ));
            assert!(!runtime.initial_body_hit(
                &x11rb::protocol::xproto::ButtonPressEvent {
                    event_x: 4,
                    ..pressed
                },
                11
            ));
            assert!(runtime.rejects_body_event(
                &x11rb::protocol::Event::ButtonPress(pressed),
                window.window,
                11
            ));
            runtime.input_fence.blocked = true;
            assert!(runtime.rejects_body_event(
                &x11rb::protocol::Event::ButtonPress(pressed),
                window.window,
                12
            ));
        }
    }

    #[test]
    fn fractional_rates_and_limits_include_balanced_minimum_sixty() {
        for (pace, divisor) in [
            (Pace::PowerSaving, 4.0),
            (Pace::Balanced, 2.0),
            (Pace::HighRefresh, 1.0),
        ] {
            let settings = Settings {
                pace,
                ..Settings::default()
            };
            for refresh in [59.94, 60.0, 144.0] {
                assert_eq!(
                    settings.periods(refresh).unwrap().0,
                    Duration::from_secs_f64(divisor / refresh)
                );
            }
        }
        let mut settings = Settings {
            minimum: Some(60.0),
            ..Settings::default()
        };
        for (refresh, target) in [(144.0, 72.0), (60.0, 60.0), (59.94, 59.94)] {
            assert_eq!(
                settings.periods(refresh).unwrap().0,
                Duration::from_secs_f64(1.0 / target)
            );
        }
        settings.maximum = Some(24.0);
        assert!(settings.periods(144.0).is_err());
        settings.minimum = None;
        assert_eq!(
            settings.periods(144.0).unwrap().0,
            Duration::from_secs_f64(1.0 / 24.0)
        );
        for invalid in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(Settings {
                mask_cap: invalid,
                ..settings
            }
            .periods(144.0)
            .is_err());
            assert!(Settings {
                minimum: Some(invalid),
                ..settings
            }
            .periods(144.0)
            .is_err());
        }
        settings.maximum = Some(0.5);
        assert!(settings
            .periods(60.0)
            .unwrap_err()
            .to_string()
            .contains("below 4 FPS"));
        settings.maximum = Some(4.0);
        settings.mask_cap = 4.0;
        assert_eq!(
            settings.periods(60.0).unwrap(),
            (MAX_DIRECT_PERIOD, MAX_DIRECT_PERIOD)
        );
        for cap in [1.0, 3.99] {
            settings.mask_cap = cap;
            assert!(settings
                .periods(144.0)
                .unwrap_err()
                .to_string()
                .contains("at least 4 Hz"));
        }
    }

    #[test]
    fn refused_opportunity_and_frozen_redraw_do_not_advance_and_rate_rearms_without_backlog() {
        let now = Instant::now();
        let mut body = running_body(1, [255; 4], now);
        let mut timing = crate::FrameTiming::new(None);
        let period = Duration::from_secs_f64(1.0 / 59.94);
        timing.rearm_direct(now, period).unwrap();
        timing.update_eligibility(now, true).unwrap();
        let late = now + period * 10;
        let (elapsed, delta, period) = timing.direct_times(late).unwrap();
        assert_eq!(
            (elapsed, delta),
            (period * 10, period + Duration::from_millis(100))
        );
        let step = body
            .step(elapsed, delta, period)
            .unwrap()
            .expect("expected one submission");
        body.finish_present(Present::Retry, Some((step, elapsed)), late, late)
            .unwrap();
        timing.finish_direct_opportunity(None, late).unwrap();
        assert_eq!(body.pose_time, Duration::ZERO);
        assert!(body.outstanding.is_none());
        assert_eq!(timing.deadline(), Some(late + period));
        assert_eq!(
            body.recurring_at(timing.deadline()),
            Some(late + SURFACE_RETRY)
        );
        timing.update_eligibility(late, false).unwrap();
        let resumed = late + Duration::from_secs(3600);
        body.request_redraw(resumed);
        body.finish_present(Present::Returned(None), None, resumed, resumed)
            .unwrap();
        assert_eq!(body.pose_time, Duration::ZERO);
        assert_eq!(timing.deadline(), None);
        let changed = Duration::from_secs_f64(1.0 / 144.0);
        timing.rearm_direct(resumed, changed).unwrap();
        timing.update_eligibility(resumed, true).unwrap();
        let due = timing.deadline().unwrap();
        assert!(due > resumed && due <= resumed + changed);
        let (active, delta, rearmed_period) = timing.direct_times(due).unwrap();
        assert_eq!(active, elapsed + (due - resumed));
        assert_eq!(rearmed_period, changed);
        assert_eq!(delta, changed + Duration::from_millis(100));
        let accepted = body
            .step(active, delta, changed)
            .unwrap()
            .expect("expected one submission");
        finish_step(&mut body, due, active, accepted);
        timing.finish_direct_opportunity(Some(active), due).unwrap();
        assert!(timing.deadline().unwrap() > due);
        assert_eq!(accepted.pose.ordinal(), 1);
        assert_eq!(body.pose_time, MIN_COVERAGE_LAG);
        let new_period = Duration::from_secs_f64(1.0 / 72.0);
        timing.rearm_direct(due, new_period).unwrap();
        let next = timing.deadline().unwrap();
        assert!(next > due && next <= due + new_period);
        assert_eq!(timing.direct_times(next).unwrap().0, active + (next - due));
    }

    #[test]
    fn mask_phase_skips_missed_slots_and_only_advances_on_an_admitted_render() {
        let now = Instant::now();
        let mut body = running_body(1, [255; 4], now);
        body.settings.mask_cap = 20.0;
        body.configure_rate(144.0).unwrap();
        let first = schedule(
            &mut body,
            now,
            Duration::from_millis(53),
            Duration::from_millis(8),
        );
        assert_eq!(body.next_mask, Duration::from_millis(100));
        body.note_poll(Some(sample_for(first.pose, [255; 4])), now)
            .unwrap();
        body.apply_sample(|| now, |_| panic!("unchanged geometry attempted SET"))
            .unwrap();
        assert!(
            !body
                .step(
                    Duration::from_millis(99),
                    Duration::from_millis(8),
                    Duration::from_millis(8)
                )
                .unwrap()
                .unwrap()
                .sample
        );
        let next = schedule(
            &mut body,
            now,
            Duration::from_millis(220),
            Duration::from_millis(8),
        );
        assert!(next.sample);
        assert_eq!(body.next_mask, Duration::from_millis(250));
    }

    fn body_at_rate(now: Instant, settings: Settings, refresh: f64) -> (DirectBody, Duration) {
        let mut body = DirectBody::new(extent(), 7, settings, now);
        let period = body.configure_rate(refresh).unwrap();
        start_coverage(&mut body, [255; 4], now);
        body.finish_present(Present::Returned(None), None, now, now)
            .unwrap();
        (body, period)
    }

    #[test]
    fn timely_poll_pending_across_expiry_has_one_ordered_disposition() {
        use crate::availability::{Decision, Return};
        for crossed in [false, true] {
            let t = Instant::now();
            let mut body = running_body(7, [255; 4], t);
            let capture = body.capture(1, body.pose_time);
            body.ordinal = 1;
            body.await_sample(capture, t, t + SAMPLE_LIMIT);
            let began = t + SAMPLE_LIMIT - Duration::from_nanos(1);
            let returned = t + SAMPLE_LIMIT;
            assert!(!body.expired(began) && body.expired(returned));
            let err = body.note_poll(None, returned).unwrap_err();
            let mut r = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
                .placed_at(crate::tests::TEST_ORIGIN);
            r.direct = Some(body);
            r.display.pending = Some(Return {
                began,
                returned,
                decision: Decision::Expired(err),
                opportunity: None,
                stop: None,
            });
            assert_eq!(r.settle_return(crossed).is_ok(), crossed);
            assert!(r.display.pending.is_none());
            if crossed {
                let body = r.direct.as_mut().unwrap();
                body.revoke_application().unwrap();
                body.retire_on_wake();
                assert_eq!(
                    body.retirement_service(returned, true),
                    Some(returned + SAMPLE_POLL)
                );
                assert!(body.admit_retirement(returned + SAMPLE_LIMIT).is_err());
            }
        }
    }

    #[test]
    fn persistence_refusal_debt_and_spacing_have_distinct_authority() {
        for prior in [false, true] {
            let now = Instant::now();
            let mut body = running_body(7, [255; 4], now);
            if prior {
                body.refusal(true, now, false).unwrap()
            }
            let crossed = now + Duration::from_secs(3);
            body.refusal(false, crossed, true).unwrap();
            assert_eq!(body.retry_at, Some(crossed + SURFACE_RETRY));
            assert_eq!(body.charged, prior);
            let wake = crossed + SURFACE_RETRY;
            assert_eq!(body.refusal(false, wake, false).is_err(), prior);
            if !prior {
                assert!(body.refusal(true, wake + SURFACE_RETRY, false).is_err());
            }
        }
        let t = Instant::now();
        let mut body = running_body(1, [0; 4], t);
        body.refusal(true, t, false).unwrap();
        body.finish_present(Present::Returned(None), None, t, t + SURFACE_RETRY)
            .unwrap();
        assert!(!body.charged && body.retry_at.is_none());
    }

    #[test]
    fn persistence_stale_slot_retains_expiry_identity_and_spent_budget() {
        let t = Instant::now();
        for fault in 0..4 {
            let mut body = running_body(7, [255; 4], t);
            let step = body
                .step(SAMPLE_POLL, SAMPLE_POLL, SAMPLE_POLL)
                .unwrap()
                .unwrap();
            finish_step(&mut body, t, SAMPLE_POLL, step);
            body.revoke_application().unwrap();
            body.retire_on_wake();
            let start = t + Duration::from_secs(30);
            body.retirement_service(start, true);
            body.note_poll(None, start).unwrap();
            assert_eq!(
                body.retirement_service(start, true),
                Some(start + SAMPLE_POLL)
            );
            body.retirement_service(start + Duration::from_millis(300), false);
            body.revoke_application().unwrap();
            body.retire_on_wake();
            let resume = start + Duration::from_secs(20);
            body.retirement_service(resume, true);
            let limit = resume + Duration::from_millis(200);
            assert!(body
                .admit_retirement(limit - Duration::from_nanos(1))
                .is_ok());
            assert!(body.admit_retirement(limit).is_err());
            assert!(body
                .admit_retirement(limit + Duration::from_nanos(1))
                .is_err());
            assert_eq!(body.outstanding.as_ref().unwrap().expires, t + SAMPLE_LIMIT);
            let mut sample = sample_for(step.pose, [0; 4]);
            match fault {
                1 => sample.capture.ordinal += 1,
                2 => sample.capture.generation += 1,
                3 => sample.stride = 0,
                _ => {}
            }
            // The last admitted poll can return a completion after the limit.
            body.note_poll(Some(sample), limit + SAMPLE_POLL).unwrap();
            assert_eq!(body.discard_retired().is_err(), fault != 0);
            if fault == 0 {
                assert!(body.outstanding.is_none());
                assert_eq!(body.discarded, 1);
                assert_eq!(body.coverage.as_ref().unwrap().provenance.ordinal, 0);
                assert!(body.discard_retired().is_err());
            }
        }
    }

    #[test]
    fn persistence_replay_both_native_traces_at_the_exact_recovery_boundary() {
        use crate::availability::{Decision, Return};
        let ns = Duration::from_nanos;
        for (starts, delays) in [
            (
                [8547089, 2806517445, 3805491744],
                [2794482177, 996177637, 997642899],
            ),
            (
                [7345061, 3069945784, 4069376208],
                [3059120266, 996486064, 997484728],
            ),
        ] {
            for crossing in [None, Some(0), Some(2)] {
                for jitter in [16767, 16768] {
                    let start = Instant::now();
                    let (mut body, period) = body_at_rate(
                        start,
                        Settings {
                            pace: Pace::HighRefresh,
                            ..Default::default()
                        },
                        144.002415,
                    );
                    assert_eq!(period, ns(6944328));
                    body.next_mask = body.mask_period;
                    let mut r = ProbeRuntime::with_presentation(
                        extent(),
                        crate::FrameTiming::new(Some(period)),
                    )
                    .placed_at(crate::tests::TEST_ORIGIN);
                    r.frame_timing.update_eligibility(start, true).unwrap();
                    r.direct = Some(body);
                    for i in 0..3 {
                        let began = start + ns(starts[i]);
                        let submitted = began + ns(100000);
                        let returned = submitted + ns(delays[i]);
                        let (elapsed, delta, p) = r.frame_timing.direct_times(began).unwrap();
                        let body = r.direct.as_mut().unwrap();
                        let step = body.step(elapsed, delta, p).unwrap().unwrap();
                        let sub = Submission {
                            pose: step.pose,
                            alpha_submitted_at: step.sample.then_some(submitted),
                        };
                        body.finish_present(
                            Present::Returned(Some(sub)),
                            Some((step, elapsed)),
                            began,
                            returned,
                        )
                        .unwrap();
                        let phase = body.next_mask;
                        r.display.pending = Some(Return {
                            began,
                            returned,
                            opportunity: Some((!step.delta.is_zero()).then_some(elapsed)),
                            stop: None,
                            decision: Decision::Complete,
                        });
                        r.settle_return(crossing == Some(i)).unwrap();
                        if crossing == Some(i) {
                            assert_eq!(r.frame_timing.settled_elapsed(), elapsed);
                            assert!(r.frame_timing.deadline().is_none());
                            let body = r.direct.as_mut().unwrap();
                            body.revoke_application().unwrap();
                            body.retire_on_wake();
                            if step.sample {
                                body.note_poll(Some(sample_for(step.pose, [255; 4])), returned)
                                    .unwrap();
                                body.discard_retired().unwrap();
                            }
                            let wake = returned + Duration::from_secs(20);
                            body.finish_present(Present::Returned(None), None, wake, wake)
                                .unwrap();
                            assert_eq!(body.next_mask, phase);
                            assert_eq!(body.pose_time, step.pose.pose_time());
                            assert_eq!(body.recovery.is_some(), i == 2);
                            r.frame_timing.update_eligibility(wake, true).unwrap();
                            assert!(r.frame_timing.deadline().unwrap() > wake);
                            break;
                        }
                        if step.sample {
                            let body = r.direct.as_mut().unwrap();
                            body.note_poll(
                                Some(sample_for(step.pose, [255; 4])),
                                returned + ns(50000),
                            )
                            .unwrap();
                            body.apply_sample(
                                || returned + ns(100000),
                                |_| panic!("expired installation"),
                            )
                            .unwrap();
                        }
                    }
                    if crossing.is_none() {
                        let due = r.frame_timing.deadline().unwrap() + ns(jitter);
                        let (elapsed, delta, p) = r.frame_timing.direct_times(due).unwrap();
                        let result = r.direct.as_mut().unwrap().step(elapsed, delta, p);
                        if jitter == 16768 {
                            assert!(result.err().unwrap().is::<RecoveryExpired>());
                        } else {
                            let step = result.unwrap().unwrap();
                            assert!(step.delta.is_zero() && step.sample);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn power_saving_60_to_144_keeps_the_original_coverage_until_replacement() {
        let now = Instant::now();
        let settings = Settings {
            pace: Pace::PowerSaving,
            ..Settings::default()
        };
        let (mut body, first_period) = body_at_rate(now, settings, 60.0);
        let previous_allowance = first_period * 3;
        let initial = body.coverage.as_ref().unwrap().provenance;
        let pending = schedule(&mut body, now + first_period, first_period, first_period);
        let elapsed = first_period * 2;
        schedule(&mut body, now + elapsed, elapsed, first_period);
        assert!(elapsed > MIN_COVERAGE_LAG);
        assert_eq!(
            body.coverage.as_ref().unwrap().allowance,
            previous_allowance
        );
        let pending_expiry = body.outstanding.as_ref().unwrap().expires;
        for refresh in [144.0, 60.0, 144.0, 60.0, 144.0] {
            body.configure_rate(refresh).unwrap();
            assert!(body.region().is_some());
            let retained = body.coverage.as_ref().unwrap();
            assert_eq!(retained.provenance, initial);
            assert_eq!(retained.allowance, previous_allowance);
            let slot = body.outstanding.as_ref().unwrap();
            assert_eq!(slot.allowance, previous_allowance);
            assert_eq!(slot.expires, pending_expiry);
        }
        let fast = body.configure_rate(144.0).unwrap();
        let elapsed = elapsed + fast;
        schedule(&mut body, now + elapsed, elapsed, fast);
        body.note_poll(Some(sample_for(pending.pose, [255; 4])), now + elapsed)
            .unwrap();
        body.apply_sample(
            || now + elapsed,
            |_| panic!("identical region attempted SET"),
        )
        .unwrap();
        assert_eq!(
            body.coverage.as_ref().unwrap().allowance,
            previous_allowance
        );
        let elapsed = elapsed + fast;
        let replacement = schedule(&mut body, now + elapsed, elapsed, fast);
        assert!(replacement.sample);
        body.note_poll(Some(sample_for(replacement.pose, [0; 4])), now + elapsed)
            .unwrap();
        body.apply_sample(
            || now + elapsed,
            |region| {
                assert!(region.spans().is_empty());
                Ok(())
            },
        )
        .unwrap();
        let retained = body.coverage.as_ref().unwrap();
        assert_eq!(retained.provenance, replacement.pose);
        assert_eq!(retained.allowance, MIN_COVERAGE_LAG);
        assert_eq!(
            (
                body.completed,
                body.applied,
                body.shape_sets,
                body.discarded
            ),
            (3, 3, 1, 0)
        );
    }

    #[test]
    fn looser_rate_cannot_renew_or_resurrect_a_record_or_pending_sample() {
        let now = Instant::now();
        let settings = Settings {
            pace: Pace::PowerSaving,
            ..Settings::default()
        };
        let (mut body, fast) = body_at_rate(now, settings, 144.0);
        let pending = schedule(&mut body, now + fast, fast, fast);
        assert!(pending.sample);
        let original = body.coverage.as_ref().unwrap().provenance;
        let elapsed = fast * 3;
        schedule(&mut body, now + elapsed, elapsed, fast);
        schedule(&mut body, now + elapsed, elapsed, fast);
        for refresh in [60.0, 144.0, 60.0, 144.0, 60.0] {
            body.configure_rate(refresh).unwrap();
            let retained = body.coverage.as_ref().unwrap();
            assert_eq!(retained.provenance, original);
            assert_eq!(retained.allowance, MIN_COVERAGE_LAG);
            assert_eq!(
                body.outstanding.as_ref().unwrap().allowance,
                MIN_COVERAGE_LAG
            );
        }
        assert!(body.region().is_some());
        assert!(body.step(fast * 4, fast, fast).unwrap().is_none());
        assert_eq!(
            body.recovery.as_ref().unwrap().installed_ordinal,
            original.ordinal
        );
        // Inject actual invalid lag into the test owner. A new rate confers
        // neither retained authority nor permission for the old capture.
        body.pose_time = pending.pose.pose_time + MIN_COVERAGE_LAG + Duration::from_nanos(1);
        body.configure_rate(60.0).unwrap();
        assert!(body.region().is_none());
        body.note_poll(Some(sample_for(pending.pose, [0; 4])), now + elapsed)
            .unwrap();
        body.apply_sample(
            || now + elapsed,
            |_| panic!("old pending sample attempted SET"),
        )
        .unwrap();
        assert!(body.outstanding.is_none());
        assert!(body.region().is_none());
        assert_eq!(body.discarded, 1);
        assert!(body
            .step(fast * 5, fast, fast)
            .unwrap_err()
            .to_string()
            .contains("installed coverage is invalid"));
    }

    #[test]
    fn transition_to_a_longer_step_stays_within_prior_allowance_until_new_sample() {
        let now = Instant::now();
        let (mut body, _) = body_at_rate(now, Settings::default(), 60.0);
        let slow = body.configure_rate(8.0).unwrap();
        assert_eq!(slow, MAX_DIRECT_PERIOD);
        let step = schedule(&mut body, now + slow, slow, slow);
        assert!(step.sample);
        assert_eq!(step.delta, Duration::ZERO);
        assert_eq!(step.pose.pose_time(), Duration::ZERO);
        assert_eq!(body.coverage.as_ref().unwrap().allowance, MIN_COVERAGE_LAG);
        assert_eq!(body.sample_only_returns, 1);
        body.note_poll(Some(sample_for(step.pose, [255; 4])), now + slow)
            .unwrap();
        body.apply_sample(|| now + slow, |_| panic!("identical region attempted SET"))
            .unwrap();
        assert_eq!(body.coverage.as_ref().unwrap().allowance, MAX_COVERAGE_LAG);
        assert!(body.recovery.is_some());
        let next = schedule(&mut body, now + slow * 2, slow * 2, slow);
        assert_eq!(next.delta, slow);
        assert!(body.recovery.is_none());
    }

    #[test]
    fn supported_low_mask_cap_remains_healthy_at_independent_render_rates() {
        let now = Instant::now();
        for target in [4.0, 5.0, 30.0, 72.0, 144.0] {
            let settings = Settings {
                pace: Pace::HighRefresh,
                maximum: Some(target),
                mask_cap: 4.0,
                minimum: None,
            };
            let (mut body, render) = body_at_rate(now, settings, 144.0);
            let mut prior_mask_deadline = Duration::ZERO;
            let mut sample_count = 0;
            for n in 1..=200 {
                let elapsed = render * n;
                let turn = now + elapsed;
                let step = schedule(&mut body, turn, elapsed, render);
                if step.sample {
                    assert!(elapsed >= prior_mask_deadline);
                    prior_mask_deadline = body.next_mask;
                    assert!(body.outstanding.is_some());
                    assert!(
                        !body
                            .step(elapsed, Duration::ZERO, render)
                            .unwrap()
                            .unwrap()
                            .sample
                    );
                    body.note_poll(Some(sample_for(step.pose, [255; 4])), turn)
                        .unwrap();
                    body.apply_sample(|| turn, |_| panic!("identical region attempted SET"))
                        .unwrap();
                    sample_count += 1;
                }
            }
            assert_eq!(body.pose_time, render * 200);
            assert!(body.region().is_some());
            assert!(sample_count > 1);
            assert_eq!(sample_count == 200, target == 4.0);
        }
    }

    #[test]
    fn low_rate_has_full_normal_steps_and_bounds_lateness_refusal_and_pause() {
        let now = Instant::now();
        let settings = Settings {
            maximum: Some(5.0),
            ..Settings::default()
        };
        let (mut body, period) = body_at_rate(now, settings, 60.0);
        let mut timing = crate::FrameTiming::new(None);
        timing.rearm_direct(now, period).unwrap();
        timing.update_eligibility(now, true).unwrap();
        for n in 1..=2 {
            let due = now + period * n;
            let (elapsed, delta, period) = timing.direct_times(due).unwrap();
            assert_eq!((elapsed, delta), (period * n, period));
            let step = schedule(&mut body, due, elapsed, delta);
            body.note_scheduled_attempt();
            let skipped = timing
                .finish_direct_opportunity(Some(elapsed), due)
                .unwrap();
            assert_eq!(skipped, 0);
            body.note_poll(Some(sample_for(step.pose, [255; 4])), due)
                .unwrap();
            body.apply_sample(|| due, |_| Ok(())).unwrap();
        }

        let late = now + period * 10;
        let (elapsed, delta, period) = timing.direct_times(late).unwrap();
        assert_eq!(
            (elapsed, delta),
            (period * 10, period + Duration::from_millis(100))
        );
        let step = body
            .step(elapsed, delta, period)
            .unwrap()
            .expect("expected one submission");
        body.note_scheduled_attempt();
        body.finish_present(Present::Retry, Some((step, elapsed)), late, late)
            .unwrap();
        let skipped = timing.finish_direct_opportunity(None, late).unwrap();
        assert_eq!(skipped, 7);
        body.note_lattice_skips(skipped);
        assert_eq!(body.pose_time, period * 2);
        assert!(body.outstanding.is_none());
        assert_eq!(
            (
                body.scheduled_attempts,
                body.lattice_skips,
                body.scheduled_refusals,
                body.presents
            ),
            (3, 7, 1, 3)
        );

        timing.update_eligibility(late, false).unwrap();
        let resume = late + Duration::from_secs(300);
        body.finish_present(Present::Returned(None), None, resume, resume)
            .unwrap();
        timing.update_eligibility(resume, true).unwrap();
        let due = timing.deadline().unwrap();
        assert_eq!(due, resume + period);
        let (elapsed, delta, period) = timing.direct_times(due).unwrap();
        let bounded = period + Duration::from_millis(100);
        assert_eq!((elapsed, delta), (period * 11, bounded));
        let step = body
            .step(elapsed, delta, period)
            .unwrap()
            .expect("expected one submission");
        finish_step(&mut body, due, elapsed, step);
        assert_eq!(body.pose_time, period * 2 + bounded);
        timing
            .finish_direct_opportunity(Some(elapsed), due)
            .unwrap();
        body.note_poll(Some(sample_for(step.pose, [255; 4])), due)
            .unwrap();
        body.apply_sample(|| due, |_| Ok(())).unwrap();
        let next = timing.deadline().unwrap();
        let (elapsed, delta, period) = timing.direct_times(next).unwrap();
        assert_eq!((elapsed, delta), (period * 12, period));
        timing.update_eligibility(next, false).unwrap();
        assert_eq!(timing.settled_elapsed(), period * 12);
    }

    #[test]
    fn review_drift_probe() {
        for fps in [4.0, 30.0, 72.0, 144.0] {
            let settings = Settings {
                maximum: Some(fps),
                ..Settings::default()
            };
            let period = Duration::from_secs_f64(1.0 / fps);
            let start = Instant::now();
            for mode in ["on_time", "jitter", "rounded", "skipped"] {
                let (mut body, configured) = body_at_rate(start, settings, 288.0);
                assert_eq!(configured, period);
                let mut timing = crate::FrameTiming::new(Some(period));
                timing.update_eligibility(start, true).unwrap();
                let mut total_skips = 0;
                let mut previous_return = start;
                let mut random = 17_u32;
                let mut active = Duration::ZERO;
                for n in 1..=10_000 {
                    let due = timing.deadline().unwrap();
                    random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let began = match mode {
                        "jitter" => due + Duration::from_micros(u64::from((random >> 12) % 1000)),
                        "rounded" => {
                            previous_return
                                + Duration::from_millis(
                                    (due - previous_return).as_nanos().div_ceil(1_000_000) as u64,
                                )
                        }
                        _ => due,
                    };
                    let (elapsed, delta, period) = timing.direct_times(began).unwrap();
                    let service = if mode == "skipped" && n % 4 == 0 {
                        period + Duration::from_micros(200)
                    } else {
                        Duration::from_micros(200)
                    };
                    previous_return = began + service;
                    total_skips += timing
                        .finish_direct_opportunity(Some(elapsed), previous_return)
                        .unwrap();
                    let step = body
                        .step(elapsed, delta, period)
                        .unwrap()
                        .expect("expected one submission");
                    finish_step(&mut body, began, elapsed, step);
                    if step.sample {
                        body.note_poll(Some(sample_for(step.pose, [255; 4])), previous_return)
                            .unwrap();
                        body.apply_sample(|| previous_return, |_| panic!("geometry unchanged"))
                            .unwrap();
                    }
                    assert!(body.region().is_some());
                    active = elapsed;
                }
                let pose = body.pose_time;
                let loss = active - pose;
                eprintln!("{fps:>3} FPS {mode:<8} skips={total_skips:>4} last_dispatch={active:?} pose={pose:?} loss={loss:?}");
                assert_eq!(body.ordinal, 10_000);
                assert_eq!(total_skips, if mode == "skipped" { 2500 } else { 0 });
                // At 4 FPS a missed slot is a 500 ms gap, beyond the
                // 350 ms limit. The final skip follows the final evaluation.
                let expected_loss = if fps == 4.0 && mode == "skipped" {
                    Duration::from_millis(150) * 2499
                } else {
                    Duration::ZERO
                };
                assert_eq!(loss, expected_loss);
            }
        }
    }

    #[test]
    fn ordinary_refusal_preserves_elapsed_for_the_next_evaluated_pose() {
        let start = Instant::now();
        let (mut body, period) = body_at_rate(start, Settings::default(), 60.0);
        let mut timing = crate::FrameTiming::new(Some(period));
        timing.update_eligibility(start, true).unwrap();
        let request = timing.deadline().unwrap();
        let (elapsed, delta, period) = timing.direct_times(request).unwrap();
        let step = body
            .step(elapsed, delta, period)
            .unwrap()
            .expect("expected one submission");
        body.finish_present(Present::Retry, Some((step, elapsed)), request, request)
            .unwrap();
        timing.finish_direct_opportunity(None, request).unwrap();
        assert_eq!(body.pose_time, Duration::ZERO);
        assert!(body.outstanding.is_none());

        let next = body.recurring_at(timing.deadline()).unwrap();
        let (elapsed, delta, period) = timing.direct_times(next).unwrap();
        assert_eq!(delta, period + SURFACE_RETRY);
        let step = body
            .step(elapsed, delta, period)
            .unwrap()
            .expect("expected one submission");
        timing
            .finish_direct_opportunity(Some(elapsed), next)
            .unwrap();
        finish_step(&mut body, next, elapsed, step);
        assert_eq!(body.pose_time, elapsed);
        assert_eq!(body.ordinal, 1);
    }

    #[test]
    fn extra_elapsed_uses_only_existing_coverage_headroom() {
        let now = Instant::now();
        let mut body = running_body(1, [255; 4], now);
        let period = Duration::from_millis(20);
        let elapsed = Duration::from_millis(75);
        let pending = schedule(&mut body, now, elapsed, elapsed);
        let expires = body.outstanding.as_ref().unwrap().expires;
        let turn = now + Duration::from_millis(40);
        let elapsed = elapsed + Duration::from_millis(40);
        let step = body
            .step(elapsed, Duration::from_millis(40), period)
            .unwrap()
            .unwrap();
        assert_eq!(step.delta, Duration::from_millis(25));
        assert!(!step.sample);
        finish_step(&mut body, turn, elapsed, step);
        assert_eq!(body.pose_time, MIN_COVERAGE_LAG);
        assert_eq!(
            body.coverage.as_ref().unwrap().provenance.pose_time(),
            Duration::ZERO
        );
        assert_eq!(body.coverage.as_ref().unwrap().allowance, MIN_COVERAGE_LAG);
        let slot = body.outstanding.as_ref().unwrap();
        assert_eq!(slot.expires, expires);
        assert_eq!(slot.capture, pending.pose);
        assert!(body
            .step(elapsed + period, period, period)
            .unwrap()
            .is_none());
        assert_eq!(body.pose_time, MIN_COVERAGE_LAG);
        assert!(body.region().is_some());
        body.note_poll(Some(sample_for(pending.pose, [255; 4])), turn + SAMPLE_POLL)
            .unwrap();
        body.apply_sample(
            || turn + SAMPLE_POLL,
            |_| panic!("unchanged geometry attempted SET"),
        )
        .unwrap();
        let next = body
            .step(elapsed + period * 2, period * 2, period)
            .unwrap()
            .unwrap();
        assert_eq!(next.delta, period);
        assert!(body.recovery.is_some());
        finish_step(&mut body, turn + period * 2, elapsed + period * 2, next);
        assert!(body.recovery.is_none());
    }

    #[test]
    fn recovery_consumes_holds_and_refusal_but_evaluates_only_after_replacement() {
        let start = Instant::now();
        let settings = Settings {
            pace: Pace::HighRefresh,
            ..Settings::default()
        };
        let (mut body, period) = body_at_rate(start, settings, 144.0);
        let mut timing = crate::FrameTiming::new(Some(period));
        timing.update_eligibility(start, true).unwrap();

        // A late dispatch can use the full allowance while its sample is pending.
        let began = start + Duration::from_millis(100);
        let (elapsed, delta, period) = timing.direct_times(began).unwrap();
        let first = body.step(elapsed, delta, period).unwrap().unwrap();
        assert_eq!(first.delta, MIN_COVERAGE_LAG);
        let returned = began + Duration::from_micros(200);
        timing
            .finish_direct_opportunity(Some(elapsed), returned)
            .unwrap();
        finish_step(&mut body, began, elapsed, first);
        let expires = body.outstanding.as_ref().unwrap().expires;

        let due = timing.deadline().unwrap();
        assert!(due < began + SAMPLE_POLL);
        let (elapsed, delta, period) = timing.direct_times(due).unwrap();
        assert!(body.step(elapsed, delta, period).unwrap().is_none());
        body.note_coverage_hold();
        timing.finish_direct_opportunity(None, due).unwrap();
        assert!(timing.deadline().unwrap() > due);
        assert_eq!(body.ordinal, first.pose.ordinal());
        assert_eq!(body.pose_time, first.pose.pose_time());
        assert_eq!(body.outstanding.as_ref().unwrap().expires, expires);

        let poll = returned + SAMPLE_POLL;
        body.note_poll(None, poll).unwrap();
        assert_eq!(body.poll_at(poll), Some(poll + SAMPLE_POLL));
        let poll = poll + SAMPLE_POLL;
        body.note_poll(Some(sample_for(first.pose, [255; 4])), poll)
            .unwrap();
        body.apply_sample(|| poll, |_| panic!("identical region attempted SET"))
            .unwrap();

        let due = timing.deadline().unwrap();
        let (elapsed, delta, period) = timing.direct_times(due).unwrap();
        let refused = body.step(elapsed, delta, period).unwrap().unwrap();
        assert!(refused.delta <= period);
        timing.finish_direct_opportunity(None, due).unwrap();
        body.finish_present(Present::Retry, Some((refused, elapsed)), due, due)
            .unwrap();
        assert!(body.recovery.is_some());
        assert_eq!(body.pose_time, first.pose.pose_time());
        assert!(body.outstanding.is_none());

        // Resume with the already installed replacement even when the next
        // eligible decision lies at the episode boundary.
        let boundary = start + body.recovery.as_ref().unwrap().entered_at + COVERAGE_RECOVERY_LIMIT;
        let (elapsed, delta, period) = timing.direct_times(boundary).unwrap();
        let resumed = body.step(elapsed, delta, period).unwrap().unwrap();
        assert_eq!(resumed.delta, period);
        timing
            .finish_direct_opportunity(Some(elapsed), boundary)
            .unwrap();
        finish_step(&mut body, boundary, elapsed, resumed);
        assert!(body.recovery.is_none());
        assert_eq!(body.pose_time, first.pose.pose_time() + period);
        assert_eq!(body.coverage_holds, 1);
        assert_eq!(body.positive_evaluations, 2);
        let next = timing.deadline().unwrap();
        let (_, next_delta, _) = timing.direct_times(next).unwrap();
        assert!(next_delta <= period);
    }

    #[test]
    fn unusable_and_discarded_recovery_samples_cannot_extend_the_episode() {
        let now = Instant::now();
        let mut body = running_body(7, [255; 4], now);
        let period = Duration::from_millis(30);
        let first = schedule(
            &mut body,
            now,
            Duration::from_millis(20),
            Duration::from_millis(20),
        );
        schedule(
            &mut body,
            now,
            Duration::from_millis(100),
            Duration::from_millis(80),
        );
        let entered = Duration::from_millis(130);
        assert!(body.step(entered, period, period).unwrap().is_none());
        let at = now + Duration::from_millis(20);
        body.note_poll(Some(sample_for(first.pose, [255; 4])), at)
            .unwrap();
        body.apply_sample(|| at, |_| panic!("unchanged geometry attempted SET"))
            .unwrap();
        assert_eq!(body.coverage.as_ref().unwrap().provenance, first.pose);
        assert_eq!(
            body.coverage_remaining(body.coverage.as_ref().unwrap()),
            Some(Duration::from_millis(20))
        );

        body.next_mask = entered + period;
        assert!(body.step(entered, period, period).unwrap().is_none());
        for n in 1..=2 {
            let began = now + SAMPLE_LIMIT * n;
            let elapsed = entered + period * n;
            let step = body.step(elapsed, period, period).unwrap().unwrap();
            assert_eq!(step.delta, Duration::ZERO);
            assert_eq!(step.pose.pose_time(), Duration::from_millis(100));
            assert!(step.sample);
            finish_step(&mut body, began, elapsed, step);
            assert_eq!(body.outstanding.as_ref().unwrap().capture, step.pose);
            let expired = began + SAMPLE_LIMIT;
            body.note_poll(Some(sample_for(step.pose, [0; 4])), expired)
                .unwrap();
            body.apply_sample(|| expired, |_| panic!("expired sample attempted SET"))
                .unwrap();
            assert_eq!(body.recovery.as_ref().unwrap().entered_at, entered);
            assert_eq!(body.coverage.as_ref().unwrap().provenance, first.pose);
        }
        assert_eq!(body.discarded, 2);
        assert_eq!(body.sample_only_returns, 2);
        assert!(body.region().is_some());
        assert!(body
            .step(entered + COVERAGE_RECOVERY_LIMIT, period, period)
            .unwrap_err()
            .to_string()
            .contains("coverage recovery expired"));
    }

    #[test]
    fn daily_blocking_save_excludes_only_ineligible_coverage_time() {
        let start = Instant::now();
        let mut r = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        let (mut body, period) = body_at_rate(start, Settings::default(), 60.);
        schedule(&mut body, start, MIN_COVERAGE_LAG, MIN_COVERAGE_LAG);
        let entered = Duration::from_millis(140);
        assert!(body.step(entered, period, period).unwrap().is_none());
        let expiry = body.outstanding.as_ref().unwrap().expires;
        let pose = body.pose_time;
        r.direct = Some(body);
        r.frame_timing.rearm_direct(start, period).unwrap();
        r.frame_timing.update_eligibility(start, true).unwrap();
        let before = start + entered + Duration::from_millis(700);
        let deadline = before + Duration::from_millis(150);
        r.confirmation_deadline = Some(deadline);
        let mut clock = before;
        r.save_with(clock, |_| clock += Duration::from_millis(1500))
            .unwrap();
        assert_eq!(r.confirmation_deadline, Some(deadline));
        r.frame_timing.update_eligibility(clock, true).unwrap();
        assert_eq!(r.frame_timing.elapsed_at(clock).unwrap(), before - start);
        let body = r.direct.as_mut().unwrap();
        assert_eq!(body.outstanding.as_ref().unwrap().expires, expiry);
        assert!(body
            .step(
                r.frame_timing
                    .elapsed_at(clock + Duration::from_millis(299))
                    .unwrap(),
                period,
                period
            )
            .unwrap()
            .is_none());
        assert_eq!(body.pose_time, pose);
        assert!(body
            .step(
                r.frame_timing
                    .elapsed_at(clock + Duration::from_millis(300))
                    .unwrap(),
                period,
                period
            )
            .unwrap_err()
            .is::<RecoveryExpired>());
    }

    #[test]
    fn recovery_wait_survives_fence_pause_and_rate_change_without_reviving_old_capture() {
        let start = Instant::now();
        let mut window = test_window();
        let mut runtime = ProbeRuntime::with_presentation(extent(), crate::FrameTiming::new(None))
            .placed_at(crate::tests::TEST_ORIGIN);
        let (mut body, period) = body_at_rate(start, Settings::default(), 60.0);
        let step = schedule(&mut body, start, MIN_COVERAGE_LAG, MIN_COVERAGE_LAG);
        let entered = Duration::from_millis(140);
        assert!(body.step(entered, period, period).unwrap().is_none());
        let expires = body.outstanding.as_ref().unwrap().expires;
        runtime.direct = Some(body);
        runtime.body = BodyAvailability::Ready;
        runtime.input_fence.enabled_after = Some(11);
        runtime.frame_timing.rearm_direct(start, period).unwrap();
        runtime
            .refresh_frame_eligibility(start, &window, false)
            .unwrap();
        runtime
            .interrupt_frame_eligibility(start + entered)
            .unwrap();
        runtime
            .fence_visibility_input_with(&mut window, || Ok(12), |_, _| Ok(()), |_| Ok(()))
            .unwrap();
        assert_eq!(
            runtime.direct_service_at(&window, false, start + entered),
            None
        );
        let resume = start + Duration::from_secs(3600);
        runtime.body = BodyAvailability::Ready;
        let geometry = geometry::Rect::new(window.x(), window.y(), 4, 4);
        let placement = InputPlacement {
            selected_monitor: 4,
            observed_monitor: 4,
            geometry,
            bounds: crate::desktop::checked_probe_bounds(geometry, extent().size()).unwrap(),
        };
        runtime
            .restore_visibility_input_with(&window, local_visibility(), &placement, |region| {
                assert!(region.contains(crate::Point::new(0, 0)));
                Ok(13)
            })
            .unwrap();
        assert!(runtime.body_input_ready());

        let body = runtime.direct.as_mut().unwrap();
        let replacement_period = body.configure_rate(144.0).unwrap();
        assert_eq!(body.outstanding.as_ref().unwrap().expires, expires);
        body.note_poll(Some(sample_for(step.pose, [0; 4])), resume)
            .unwrap();
        body.apply_sample(|| resume, |_| panic!("old generation attempted SET"))
            .unwrap();
        body.finish_present(Present::Returned(None), None, resume, resume)
            .unwrap();
        assert_eq!(body.recovery.as_ref().unwrap().entered_at, entered);
        assert_eq!(body.pose_time, MIN_COVERAGE_LAG);

        runtime
            .frame_timing
            .rearm_direct(resume, replacement_period)
            .unwrap();
        runtime
            .refresh_frame_eligibility(resume, &window, false)
            .unwrap();
        let next = runtime.frame_timing.deadline().unwrap();
        let (elapsed, delta, period) = runtime.frame_timing.direct_times(next).unwrap();
        assert!(elapsed > entered && elapsed <= entered + period);
        let body = runtime.direct.as_mut().unwrap();
        let sample = body.step(elapsed, delta, period).unwrap().unwrap();
        assert!(sample.sample);
        assert_eq!(sample.delta, Duration::ZERO);
        assert_eq!(sample.pose.ordinal(), step.pose.ordinal() + 1);
        assert_eq!(sample.pose.generation(), body.generation);
        assert_ne!(sample.pose.generation(), step.pose.generation());
        assert_eq!(sample.pose.pose_time(), step.pose.pose_time());
        runtime
            .frame_timing
            .finish_direct_opportunity(None, next)
            .unwrap();
        finish_step(body, next, elapsed, sample);
        assert!(body.recovery.is_some());
        assert_eq!(body.recovery.as_ref().unwrap().entered_at, entered);
        let poll = next + SAMPLE_POLL;
        body.note_poll(Some(sample_for(sample.pose, [0; 4])), poll)
            .unwrap();
        let error = body
            .apply_sample(|| poll, |_| Err("injected checked SET failure".into()))
            .unwrap_err();
        assert_eq!(error.to_string(), "injected checked SET failure");
        assert_eq!(body.coverage.as_ref().unwrap().provenance.ordinal(), 0);
        assert_eq!(body.shape_sets, 0);
        assert!(body.recovery.is_some());
        assert_eq!(runtime.input_fence.enabled_after, Some(13));
        runtime.invalidate_frame_and_fence_with(|state| {
            assert!(!state.body_input_ready());
            assert!(state.input_fence.blocked);
            assert!(state.direct.as_ref().unwrap().region().is_none());
            assert!(state.frame_timing.deadline().is_none());
            Ok(())
        });
    }
}

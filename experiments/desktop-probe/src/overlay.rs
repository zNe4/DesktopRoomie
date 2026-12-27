//! Bounded expressive overlays drawn on top of the selected pose.
//!
//! An overlay temporarily replaces a small set of rig properties that only the
//! presenter knows. The host owns activation, clocks, release and cleanup, with
//! at most one overlay per channel. Overlays never affect the pose, posture,
//! movement, transitions or frame pacing. ("Layer" means X11 stacking here.)
use std::time::Duration;

use crate::intentional::ReactionRuleId;
use crate::reaction::{MAX_REACTION_COOLDOWN, MAX_REACTION_RULES};
use crate::transition::smoothstep;
use crate::HostError;

/// Maximum channels a presenter may declare.
pub const MAX_OVERLAY_CHANNELS: usize = 8;
/// Presenter overlay handles are below this bound.
pub const MAX_OVERLAYS: u32 = 32;

const FADE: std::ops::RangeInclusive<Duration> =
    Duration::from_millis(50)..=Duration::from_millis(1000);
const MAX_FADED: Duration = Duration::from_secs(10);
const MAX_FULL: Duration = Duration::from_secs(2);

/// Opaque presenter-issued handle to an admitted overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OverlayHandle(pub u32);

/// A set of overlay channels; bit `n` is channel `n`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChannelMask(pub u8);

impl ChannelMask {
    pub const NONE: Self = Self(0);

    pub fn contains(self, channel: usize) -> bool {
        channel < MAX_OVERLAY_CHANNELS && self.0 & (1 << channel) != 0
    }

    /// Names only the first `count` channels.
    pub(crate) fn within(self, count: u8) -> bool {
        u32::from(self.0) >> u32::from(count).min(8) == 0
    }
}

/// Channels each pose lets overlays use. A reaction carries its own mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoseChannels {
    pub idle: ChannelMask,
    pub walk: ChannelMask,
    pub sit_down: ChannelMask,
    pub sitting: ChannelMask,
    pub stand_up: ChannelMask,
    pub pet: ChannelMask,
}

impl PoseChannels {
    pub const NONE: Self = Self {
        idle: ChannelMask::NONE,
        walk: ChannelMask::NONE,
        sit_down: ChannelMask::NONE,
        sitting: ChannelMask::NONE,
        stand_up: ChannelMask::NONE,
        pet: ChannelMask::NONE,
    };

    pub(crate) fn within(self, count: u8) -> bool {
        [
            self.idle,
            self.walk,
            self.sit_down,
            self.sitting,
            self.stand_up,
            self.pet,
        ]
        .into_iter()
        .all(|mask| mask.within(count))
    }
}

/// Whole-millisecond timing. A full overlay cuts in and out; a faded one
/// spends its first `fade_in` and last `fade_out` at partial weight, on the
/// curve of [`OverlayTiming::weight`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayTiming {
    Full {
        duration: Duration,
    },
    Faded {
        duration: Duration,
        fade_in: Duration,
        fade_out: Duration,
    },
}

impl OverlayTiming {
    pub fn duration(self) -> Duration {
        match self {
            Self::Full { duration } | Self::Faded { duration, .. } => duration,
        }
    }

    /// Strength at `elapsed`, always 1 for `Full`. A faded overlay rises over
    /// `fade_in` and falls over `fade_out`, starting at `released` or, without
    /// an early release, in time to end at `duration`. Presenters must use this
    /// curve, because the host releases overlays along it. How a strength is
    /// applied to the drawing is their own.
    pub fn weight(self, elapsed: Duration, released: Option<Duration>) -> f32 {
        let Self::Faded {
            duration,
            fade_in,
            fade_out,
        } = self
        else {
            return 1.0;
        };
        let [fade_in, fade_out] = [fade_in, fade_out].map(|fade| fade.as_secs_f64());
        let natural = duration.as_secs_f64() - fade_out;
        let release = released.map_or(natural, |released| released.as_secs_f64());
        let elapsed = elapsed.as_secs_f64();
        let rise = smoothstep(elapsed.min(release) / fade_in);
        (rise * (1.0 - smoothstep((elapsed - release) / fade_out))) as f32
    }

    fn valid(self) -> bool {
        let whole = |value: Duration| value.subsec_nanos().is_multiple_of(1_000_000);
        match self {
            Self::Full { duration } => {
                whole(duration) && !duration.is_zero() && duration <= MAX_FULL
            }
            Self::Faded {
                duration,
                fade_in,
                fade_out,
            } => {
                [duration, fade_in, fade_out].into_iter().all(whole)
                    && FADE.contains(&fade_in)
                    && FADE.contains(&fade_out)
                    && fade_in + fade_out <= duration
                    && duration <= MAX_FADED
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedOverlay {
    pub handle: OverlayHandle,
    pub channel: u8,
    pub timing: OverlayTiming,
}

/// A reaction rule that plays overlays instead of a performance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedOverlays {
    pub rule_id: ReactionRuleId,
    pub cooldown: Duration,
    /// One to eight overlays on distinct channels; empty entries are ignored.
    pub overlays: [Option<ResolvedOverlay>; MAX_OVERLAY_CHANNELS],
}

impl ResolvedOverlays {
    pub(crate) fn valid(&self, channels: u8, available: ChannelMask) -> bool {
        let mut free = available;
        let mut any = false;
        for overlay in self.overlays.iter().flatten() {
            let channel = usize::from(overlay.channel);
            if overlay.handle.0 >= MAX_OVERLAYS
                || overlay.channel >= channels
                || !free.contains(channel)
                || !overlay.timing.valid()
            {
                return false;
            }
            free.0 &= !(1 << channel);
            any = true;
        }
        any && self.rule_id.0 < MAX_REACTION_RULES && self.cooldown <= MAX_REACTION_COOLDOWN
    }
}

/// One overlay of one frame. Its channel is its index in [`OverlaySamples`], and
/// its strength is [`OverlayTiming::weight`] at `elapsed` and `released`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlaySample {
    /// The activation, unique for the life of the host.
    pub id: u64,
    pub handle: OverlayHandle,
    pub elapsed: Duration,
    /// Elapsed time at which a faded overlay was released early.
    pub released: Option<Duration>,
}

pub type OverlaySamples = [Option<OverlaySample>; MAX_OVERLAY_CHANNELS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Live {
    id: u64,
    handle: OverlayHandle,
    timing: OverlayTiming,
    /// Pose time of the first returned frame that showed this overlay.
    started_at: Option<Duration>,
    /// Elapsed time in its last returned frame.
    shown: Option<Duration>,
    released: Option<Duration>,
}

impl Live {
    fn elapsed(&self, pose_time: Duration) -> Result<Option<Duration>, HostError> {
        self.started_at
            .map(|start| {
                pose_time
                    .checked_sub(start)
                    .ok_or_else(|| "Direct overlay clock reversed".into())
            })
            .transpose()
    }

    fn end(&self) -> Duration {
        match (self.timing, self.released) {
            (OverlayTiming::Faded { fade_out, .. }, Some(released)) => released + fade_out,
            (timing, _) => timing.duration(),
        }
    }

    /// Leave a channel the selected pose does not allow. `None` drops it now.
    fn suppress(mut self) -> Option<Self> {
        let OverlayTiming::Faded {
            duration, fade_out, ..
        } = self.timing
        else {
            return None;
        };
        let shown = self.shown.filter(|shown| !shown.is_zero())?;
        // During the natural fade-out this is exactly the curve already playing.
        self.released = self.released.or(Some(shown.min(duration - fade_out)));
        Some(self)
    }
}

/// Live overlays, separate from the submitted selection: clearing them must
/// not alter what a retained redraw repeats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Overlays([Option<Live>; MAX_OVERLAY_CHANNELS]);

impl Overlays {
    pub(crate) fn occupied(&self) -> ChannelMask {
        let mut mask = ChannelMask::default();
        for (channel, live) in self.0.iter().enumerate() {
            mask.0 |= u8::from(live.is_some()) << channel;
        }
        mask
    }

    /// Start a validated resolution. Every channel is free.
    pub(crate) fn start(&mut self, id: u64, resolved: &ResolvedOverlays) {
        for overlay in resolved.overlays.iter().flatten() {
            self.0[usize::from(overlay.channel)] = Some(Live {
                id,
                handle: overlay.handle,
                timing: overlay.timing,
                started_at: None,
                shown: None,
                released: None,
            });
        }
    }

    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    /// Apply a newly selected pose's mask. Suppression is final.
    pub(crate) fn restrict(&mut self, allowed: ChannelMask) {
        for (channel, live) in self.0.iter_mut().enumerate() {
            if !allowed.contains(channel) {
                *live = live.and_then(Live::suppress);
            }
        }
    }

    pub(crate) fn sample(&self, pose_time: Duration) -> Result<OverlaySamples, HostError> {
        let mut samples = OverlaySamples::default();
        for (sample, live) in samples.iter_mut().zip(&self.0) {
            let Some(live) = live else { continue };
            // Until its first frame returns, an overlay waits at zero.
            let elapsed = live.elapsed(pose_time)?.unwrap_or_default();
            *sample = (elapsed < live.end()).then_some(OverlaySample {
                id: live.id,
                handle: live.handle,
                elapsed,
                released: live.released,
            });
        }
        Ok(samples)
    }

    /// Record a returned positive frame. Samples match by activation, so a late
    /// frame can neither start, advance nor end another overlay.
    pub(crate) fn returned(
        &mut self,
        samples: &OverlaySamples,
        pose_time: Duration,
    ) -> Result<(), HostError> {
        let mut next = *self;
        for (slot, sample) in next.0.iter_mut().zip(samples) {
            let Some(live) = slot else { continue };
            let elapsed = live.elapsed(pose_time)?;
            if sample.is_some_and(|sample| sample.id == live.id) {
                live.started_at.get_or_insert(pose_time);
                live.shown = Some(elapsed.unwrap_or_default());
            } else if elapsed.is_some_and(|elapsed| elapsed >= live.end()) {
                *slot = None;
            }
        }
        *self = next;
        Ok(())
    }
}

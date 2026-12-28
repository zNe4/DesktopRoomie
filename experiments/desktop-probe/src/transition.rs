//! Bounded pose transitions between consecutive single-pose selections.
//!
//! The host owns every transition fact: sources, timing, interruption and the
//! depth bound. A presenter receives a plain `Copy` expression of leaf poses
//! and blend stages and evaluates it without any clock or history of its own.
use std::time::Duration;

use crate::intentional::{Pose, Selection};
use crate::HostError;

/// Fail-closed upper bound for the configured startup transition duration.
pub const MAX_TRANSITION_DURATION: Duration = Duration::from_millis(500);
/// Maximum leaf poses in one transition expression.
pub const MAX_TRANSITION_LEAVES: usize = 4;
/// Maximum left-nested blend stages.
pub const MAX_TRANSITION_STAGES: usize = MAX_TRANSITION_LEAVES - 1;

/// One pose inside a transition. View and facing are the selection's own, so a
/// blend across either is unrepresentable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoseLeaf {
    pub pose: Pose,
    pub phase: Duration,
}

/// Blends the accumulated pose toward `to` by [`BlendStage::weight`]. Properties
/// that cannot blend switch at [`BlendStage::uses_to`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlendStage {
    pub to: PoseLeaf,
    pub elapsed: Duration,
    pub duration: Duration,
}

/// Eases from 0 to 1 with no slope at either end.
pub(crate) fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl BlendStage {
    /// Share of `to` in the blend, exactly 0 and 1 at the ends. Presenters must
    /// use this curve; how they blend two poses with it is their own.
    pub fn weight(self) -> f32 {
        if self.elapsed >= self.duration {
            return 1.0;
        }
        smoothstep(self.elapsed.as_secs_f64() / self.duration.as_secs_f64()) as f32
    }

    /// Exact midpoint at which every discrete property takes the `to` side.
    /// Presenters must use the same integer test.
    pub fn uses_to(self) -> bool {
        self.elapsed.as_nanos().saturating_mul(2) >= self.duration.as_nanos()
    }
}

/// A transition in progress, folded left to right from `base` over
/// `stages[..stage_count]`, which are `Some`; the rest are `None`. The last
/// stage's target is the selection's own pose and phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransitionExpr {
    pub base: PoseLeaf,
    pub stages: [Option<BlendStage>; MAX_TRANSITION_STAGES],
    /// In `1..=MAX_TRANSITION_STAGES`.
    pub stage_count: u8,
}

impl TransitionExpr {
    /// The pose under a zero-weight top stage supplied the visible frame.
    pub(crate) fn zero_weight_source(self) -> Option<Pose> {
        let top = usize::from(self.stage_count).checked_sub(1)?;
        let stage = self.stages.get(top).copied().flatten()?;
        if !stage.elapsed.is_zero() {
            return None;
        }
        Some(if top == 0 {
            self.base.pose
        } else {
            self.stages[top - 1]?.to.pose
        })
    }

    /// The expression that blends one pose into another.
    pub fn new(base: PoseLeaf, stage: BlendStage) -> Self {
        Self {
            base,
            stages: [Some(stage), None, None],
            stage_count: 1,
        }
    }

    /// Blend out of this committed, well-formed frame toward a new pose.
    ///
    /// The frame's exact pose is kept unless that would exceed the leaf bound.
    /// Then only the deepest pair collapses, to the side that already supplies
    /// its discrete state.
    pub fn interrupted_by(self, stage: BlendStage) -> Self {
        let Self {
            mut base,
            mut stages,
            stage_count,
        } = self;
        let mut count = usize::from(stage_count);
        // A stage committed at zero elapsed contributed nothing to the frame.
        if stages[count - 1].is_some_and(|top| top.elapsed.is_zero()) {
            count -= 1;
        }
        if count == MAX_TRANSITION_STAGES {
            if let Some(deepest) = stages[0].filter(|deepest| deepest.uses_to()) {
                base = deepest.to;
            }
            stages.rotate_left(1);
            count -= 1;
        }
        stages[count] = Some(stage);
        Self {
            base,
            stages,
            stage_count: count as u8 + 1,
        }
    }
}

/// How the phase of one performance advances with time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Track {
    /// Grows without limit.
    #[default]
    Open,
    /// Stops at exactly this phase.
    Ends(Duration),
    /// Repeats `start..end` once it gets there. `end` itself is never shown.
    Loops { start: Duration, end: Duration },
}

impl Track {
    pub(crate) fn at(self, played: Duration) -> Duration {
        match self {
            Self::Open => played,
            Self::Ends(end) => played.min(end),
            Self::Loops { start, end } if played >= end => {
                let cycle = (end - start).as_nanos();
                // The remainder is below one cycle, which is at most a minute.
                start + Duration::from_nanos(((played - start).as_nanos() % cycle) as u64)
            }
            Self::Loops { .. } => played,
        }
    }
    /// What is left of a performance that ends.
    pub(crate) fn left(self, phase: Duration) -> Option<Duration> {
        match self {
            Self::Ends(end) => Some(end.saturating_sub(phase)),
            _ => None,
        }
    }
}

/// What an incoming pose blends from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// One unblended pose that keeps playing under the incoming one.
    Live {
        origin: PoseLeaf,
        origin_pose_time: Duration,
        /// Retained because the action that declared it may already be gone.
        track: Track,
    },
    /// An interrupted blend, held at its last committed frame.
    Frozen(TransitionExpr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Transition {
    source: Source,
    pub(crate) source_exit_ms: Option<u16>,
    duration: Duration,
}

/// The last positive frame returned by the presenter: the only state a new
/// transition may start from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Committed {
    pub pose_time: Duration,
    pub track: Track,
    pub visible_exit_ms: Option<u16>,
}

impl Transition {
    /// Transition out of the last committed selection, lasting no longer than
    /// the incoming finite pose.
    pub(crate) fn from_committed(
        selection: Selection,
        committed: Committed,
        configured: Duration,
        incoming_left: Option<Duration>,
    ) -> Self {
        let source = match selection.transition {
            Some(expression) => Source::Frozen(expression),
            None => Source::Live {
                origin: PoseLeaf {
                    pose: selection.pose,
                    phase: selection.phase,
                },
                origin_pose_time: committed.pose_time,
                track: committed.track,
            },
        };
        Self {
            source,
            source_exit_ms: committed.visible_exit_ms,
            duration: incoming_left.map_or(configured, |end| configured.min(end)),
        }
    }

    /// Whether every pose that this blends from passes the test.
    pub(crate) fn leaves(&self, test: impl Fn(Pose) -> bool) -> bool {
        match self.source {
            Source::Live { origin, .. } => test(origin.pose),
            Source::Frozen(blend) => {
                let stages = blend.stages[..usize::from(blend.stage_count)].iter();
                test(blend.base.pose) && stages.flatten().all(|stage| test(stage.to.pose))
            }
        }
    }

    /// The expression at `pose_time`, or `None` once the blend has completed.
    /// `elapsed` is measured from the incoming pose's first committed frame.
    pub(crate) fn expression(
        &self,
        incoming: PoseLeaf,
        elapsed: Duration,
        pose_time: Duration,
    ) -> Result<Option<TransitionExpr>, HostError> {
        if elapsed >= self.duration {
            return Ok(None);
        }
        let stage = BlendStage {
            to: incoming,
            elapsed,
            duration: self.duration,
        };
        Ok(Some(match self.source {
            Source::Live {
                mut origin,
                origin_pose_time,
                track,
            } => {
                let played = pose_time
                    .checked_sub(origin_pose_time)
                    .ok_or("Direct transition clock reversed")?;
                let phase = origin
                    .phase
                    .checked_add(played)
                    .ok_or("Direct transition phase exhausted")?;
                origin.phase = track.at(phase);
                TransitionExpr::new(origin, stage)
            }
            Source::Frozen(committed) => committed.interrupted_by(stage),
        }))
    }
}

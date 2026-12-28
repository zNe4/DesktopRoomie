//! How a hand that strokes her moves her: a bounded place and movement for each
//! frame of a sustained Pet.
//!
//! This only perceives. Whether a stroke is one, and whether she stays, is
//! decided elsewhere; what moves, and how far, is the presenter's own content.
//! No value here is ever logged, and a drawn frame is not kept with one.
use std::fmt;
use std::time::Duration;

use crate::geometry::{Point, Size};
use crate::intentional::{Facing, Pose, ReactionHandle, Selection, View};
use crate::transition::smoothstep;
use crate::HostError;

const MILLION: f64 = 1e6;
/// Unit strength of [`TouchSample::strength`], and the radius of its vectors.
pub const TOUCH_UNIT: u32 = 1_000_000;
/// One frame counts at most this much movement, in canvas edges.
const MAX_STEP: f64 = 0.25;

/// What a sustained performance does with the hand that keeps it going. The
/// edge is the shorter side of the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchResponse {
    /// Neutral place of the hand, in millionths of the canvas from the top left
    /// while she faces left, inside the canvas. Mirrored when facing right. It
    /// is fixed to the canvas and never follows her pose, or she would answer
    /// her own movement.
    pub origin: [u32; 2],
    /// At this distance from it the place is at 71 % of its range. Millionths
    /// of the edge, 50 000 to 2 000 000.
    pub reach: u32,
    /// At this speed the movement is at 71 % of its range. Millionths of the
    /// edge per second, 100 000 to 10 000 000.
    pub speed: u32,
    /// 50 to 3000.
    pub fade_in_ms: u16,
    /// 50 to 3000, which is the longest her answer may outlast the hand.
    pub fade_out_ms: u16,
    /// Time constant of the place. 20 to 2000.
    pub place_smooth_ms: u16,
    /// Time constant of the movement. 20 to 2000.
    pub motion_smooth_ms: u16,
}

impl TouchResponse {
    pub(crate) fn valid(&self) -> bool {
        self.origin.iter().all(|o| (1..TOUCH_UNIT).contains(o))
            && (50_000..=2_000_000).contains(&self.reach)
            && (100_000..=10_000_000).contains(&self.speed)
            && (50..=3000).contains(&self.fade_in_ms)
            && (50..=3000).contains(&self.fade_out_ms)
            && (20..=2000).contains(&self.place_smooth_ms)
            && (20..=2000).contains(&self.motion_smooth_ms)
    }
}

/// The hand in one frame. Both vectors are millionths in the unit disk, in the
/// frame of her body: `+x` to the side she faces, `+y` up on the screen.
///
/// Apply it to the finished pose or blend, after `attention` and before any
/// overlay. Draw it and forget it: a presenter may neither keep nor log it. What
/// it keeps of a frame is [`crate::direct::Capture::retained`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct TouchSample {
    /// The performance that answers. It is in the pose or its blend, and its
    /// action may already be over.
    pub handle: ReactionHandle,
    /// Where the hand is, from [`TouchResponse::origin`].
    pub place: [i32; 2],
    /// How the hand moves. Zero while it rests.
    pub motion: [i32; 2],
    /// 1 to [`TOUCH_UNIT`]. It already contains the share of `handle` in the
    /// blend, so use it as it is.
    pub strength: u32,
}

impl fmt::Debug for TouchSample {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TouchSample(<redacted>)")
    }
}

/// Share of `handle` in this frame, at whatever phases.
fn share(selection: &Selection, handle: ReactionHandle) -> f64 {
    let leaf = |pose| f64::from(u8::from(pose == Pose::Reaction(handle)));
    let Some(blend) = selection.transition else {
        return leaf(selection.pose);
    };
    (blend.stages.iter())
        .take(usize::from(blend.stage_count))
        .flatten()
        .fold(leaf(blend.base.pose), |share, stage| {
            let weight = smoothstep(stage.elapsed.as_secs_f64() / stage.duration.as_secs_f64());
            share * (1.0 - weight) + leaf(stage.to.pose) * weight
        })
}

/// The sustained performance that is playing, and the hand on her. It has no
/// `Debug`, like everything else here that holds a position.
#[derive(Clone, Copy)]
pub(crate) struct Stroked {
    pub handle: ReactionHandle,
    pub response: TouchResponse,
    pub hand: Hand,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hand {
    /// No contact, or one that can no longer keep her going.
    Gone,
    /// The contact lasts, but the hand is briefly off her.
    Away,
    /// In root pixels.
    At(Point),
}

/// The canvas on the desktop, where it is confirmed to be.
#[derive(Clone, Copy)]
pub(crate) struct Canvas {
    pub origin: Point,
    pub size: Size,
}

/// It outlives its action: it stays until her posture has blended in, or it
/// would vanish in one frame.
#[derive(Clone, Copy)]
struct Answer {
    handle: ReactionHandle,
    response: TouchResponse,
    /// Linear progress of the fade; its smoothstep counts.
    progress: f64,
    /// Where the hand was in the last frame, if it was on her.
    hand: Option<Point>,
    place: Option<[f64; 2]>,
    /// Edges per second, not yet limited, so that single events average out.
    velocity: [f64; 2],
}

/// What the next frame continues from. As with attention, only a returned frame
/// moves it on, so a refused one leaves no trace.
#[derive(Default)]
pub(crate) struct Touch {
    committed: (Duration, Option<Answer>),
    pending: Option<(Duration, Option<Answer>)>,
}

impl Touch {
    pub(crate) fn commit(&mut self, time: Duration) {
        if let Some(next) = self.pending.take().filter(|next| next.0 == time) {
            self.committed = next;
        }
    }

    /// The hand is gone at once. What is left of her answer fades out.
    pub(crate) fn forget_hand(&mut self) {
        self.pending = None;
        if let Some(answer) = &mut self.committed.1 {
            answer.hand = None;
        }
    }

    /// Whether anything of a hand is left, for tests of its erasure.
    #[cfg(test)]
    pub(crate) fn remembers(&self) -> [bool; 2] {
        let answer = self.committed.1;
        [
            answer.is_some() || self.pending.is_some(),
            answer.is_some_and(|answer| answer.hand.is_some()),
        ]
    }

    /// `cut`: this frame replaces the last one without a blend.
    pub(crate) fn stage(
        &mut self,
        stroked: Option<Stroked>,
        selection: &Selection,
        cut: bool,
        canvas: Canvas,
        [time, delta]: [Duration; 2],
    ) -> Result<Option<TouchSample>, HostError> {
        let (last, answer) = self.committed;
        if time < last {
            return Err("Touch pose time regressed".into());
        }
        self.pending = Some((time, None));
        if cut || selection.view != View::Front || selection.pin.is_some() {
            return Ok(None);
        }
        // An earlier performance fades out before another one answers.
        let answer = answer.filter(|answer| share(selection, answer.handle) > 0.0);
        let stroked = stroked.filter(|s| answer.is_none_or(|answer| answer.handle == s.handle));
        let hand = stroked.map_or(Hand::Gone, |stroked| stroked.hand);
        let begins = stroked.filter(|_| hand != Hand::Gone).map(|s| Answer {
            handle: s.handle,
            response: s.response,
            progress: 0.0,
            hand: None,
            place: None,
            velocity: [0.0; 2],
        });
        let Some(mut next) = answer.or(begins) else {
            return Ok(None);
        };
        let share = share(selection, next.handle);
        if share <= 0.0 {
            return Ok(None);
        }
        next.follow(hand, selection.facing, canvas, delta);
        if hand == Hand::Gone && next.progress == 0.0 {
            return Ok(None);
        }
        self.pending = Some((time, Some(next)));
        Ok(next.project(share))
    }
}

/// Softly limited to the unit disk. `scale` gives 71 % of it.
fn soft(v: [f64; 2], scale: u32) -> [f64; 2] {
    let depth = v[0].hypot(v[1]).hypot(f64::from(scale) / MILLION);
    v.map(|v| v / depth)
}

impl Answer {
    /// Exactly as fast at any frame rate.
    fn follow(&mut self, hand: Hand, facing: Facing, canvas: Canvas, delta: Duration) {
        let r = self.response;
        let ms = delta.as_secs_f64() * 1e3;
        let step = |smooth_ms: u16| -(-ms / f64::from(smooth_ms)).exp_m1();
        let mut velocity = [0.0; 2];
        let mut now = None;
        if let Hand::At(at) = hand {
            let [width, height] = [canvas.size.width, canvas.size.height].map(f64::from);
            let edge = width.min(height);
            let [u, v] = r.origin.map(|v| f64::from(v) / MILLION);
            let (forward, u) = match facing {
                Facing::Left => (-1.0, u),
                Facing::Right => (1.0, 1.0 - u),
            };
            let from = |x: f64, y: f64| {
                let [right, down] = [f64::from(at.x) - x, f64::from(at.y) - y];
                [forward * right / edge, -down / edge]
            };
            let [left, top] = [canvas.origin.x, canvas.origin.y].map(f64::from);
            let target = soft(from(left + u * width, top + v * height), r.reach);
            let (place, step) = (self.place.unwrap_or(target), step(r.place_smooth_ms));
            self.place = Some([0, 1].map(|k| place[k] + step * (target[k] - place[k])));
            if let Some(last) = self.hand {
                // The hand's own movement on the desktop, not hers.
                let moved = from(last.x.into(), last.y.into());
                let fit = MAX_STEP / moved[0].hypot(moved[1]).max(MAX_STEP);
                velocity = moved.map(|moved| moved * fit * 1e3 / ms);
            }
            now = Some(at);
        }
        // Off her, her place holds and the movement dies down.
        self.hand = now;
        let step = step(r.motion_smooth_ms);
        self.velocity = [0, 1].map(|k| self.velocity[k] + step * (velocity[k] - self.velocity[k]));
        self.progress = if hand == Hand::Gone {
            (self.progress - ms / f64::from(r.fade_out_ms)).max(0.0)
        } else {
            (self.progress + ms / f64::from(r.fade_in_ms)).min(1.0)
        };
    }

    fn project(&self, share: f64) -> Option<TouchSample> {
        // Truncating never leaves the unit disk.
        let whole = |v: [f64; 2]| v.map(|v| (v * MILLION).trunc() as i32);
        let strength = smoothstep(self.progress) * share * MILLION;
        let strength = strength.round().clamp(0.0, MILLION) as u32;
        (strength > 0).then(|| TouchSample {
            handle: self.handle,
            place: whole(self.place.unwrap_or_default()),
            motion: whole(soft(self.velocity, self.response.speed)),
            strength,
        })
    }
}

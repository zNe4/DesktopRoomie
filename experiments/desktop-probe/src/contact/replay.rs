//! Petting without a desktop, for previews and tests.
use std::time::{Duration, Instant};

use super::Contact;
use crate::attention::{CursorSample, Gate, ReplayResolver, Scene};
use crate::geometry::{Point, Size, ValidOriginBounds};
use crate::intentional::{
    ActionOrigin, Admission, AdmitOutcome, Capabilities, Command, Hold, Intentional, Selection,
};
use crate::pet_gesture::{PetStroke, Seek, Stroke};
use crate::HostError;

/// The runtime's own strokes, contact and sustained Pet on a synthetic clock and
/// hand. It opens no display. Every position given to it counts as on her body.
/// The hand is also the desktop cursor: she looks at it, if she looks at any,
/// until it leaves her and is nowhere.
pub struct PettingReplay {
    intent: Intentional,
    stroke: PetStroke,
    contact: Option<Contact>,
    at: Option<Point>,
    size: Size,
    epoch: Instant,
    last: Duration,
}

impl PettingReplay {
    /// Starts on a returned frame of `source`, an unblended pose.
    pub fn new(
        caps: Capabilities,
        source: Selection,
        edge: u32,
        transition: Duration,
    ) -> Result<Self, HostError> {
        caps.validate()?;
        if !caps.sustained_pet {
            return Err("No stroke can keep this character going".into());
        }
        if transition > crate::transition::MAX_TRANSITION_DURATION {
            return Err("Transition is too long".into());
        }
        let size = Size::new(edge, edge);
        crate::direct::validate_extent(
            crate::presentation::ClientExtent::new(size).map_err(|_| "invalid extent")?,
        )?;
        let period = Duration::from_millis(10);
        let mut intent = Intentional::new(None, period, caps, 0).with_transitions(transition);
        intent.replay_source(source)?;
        Ok(Self {
            intent,
            stroke: PetStroke::new(edge),
            contact: None,
            at: None,
            size,
            epoch: Instant::now(),
            last: Duration::ZERO,
        })
    }

    /// The hand moved to a point on her, or with `None` left her. Whether that
    /// started a Pet.
    pub fn hand(
        &mut self,
        at: Option<[i32; 2]>,
        time: Duration,
        resolve: &ReplayResolver<'_>,
    ) -> Result<bool, HostError> {
        let now = self.epoch + time;
        let event = u32::try_from(time.as_millis()).map_err(|_| "Replay is too long")?;
        let root = at.map(|[x, y]| Point::new(x, y));
        self.at = root;
        let (intent, stroke) = (&mut self.intent, &mut self.stroke);
        if super::has_hand(&self.contact, intent) {
            super::event(&mut self.contact, stroke, intent, root, event, true, now)?;
            return Ok(false);
        }
        if intent.manual_reaction_active() {
            stroke.reset();
            return Ok(false);
        }
        let Some(root) = root else {
            stroke.leave(event);
            return Ok(false);
        };
        let seek = Seek::Start {
            slow: intent.seeks_slow(),
        };
        let Some(kind) = stroke.motion(root, event, now, intent.pet_terminal(), seek) else {
            return Ok(false);
        };
        let accepted = self.pet(ActionOrigin::Stroke, kind == Stroke::Slow, now, resolve)?;
        if accepted {
            self.contact = super::begin(&self.intent, &mut self.stroke, now);
        } else {
            self.stroke.rejected(now);
        }
        Ok(accepted)
    }

    /// Pet from her menu. Whether she accepted.
    pub fn menu(
        &mut self,
        time: Duration,
        resolve: &ReplayResolver<'_>,
    ) -> Result<bool, HostError> {
        self.pet(ActionOrigin::Popup, false, self.epoch + time, resolve)
    }

    fn pet(
        &mut self,
        origin: ActionOrigin,
        slow: bool,
        now: Instant,
        resolve: &ReplayResolver<'_>,
    ) -> Result<bool, HostError> {
        let host = Admission {
            origin: Point::new(0, 0),
            bounds: ValidOriginBounds::new(0, 0, 0, 0),
            ground: false,
            paused: false,
            ready: true,
        };
        let mut resolve =
            |trigger, ctx, seed, cooling: &dyn Fn(_) -> bool| resolve(trigger, ctx, seed, cooling);
        let outcome = if slow {
            self.intent.admit_slow_stroke(host, &mut resolve, now)?
        } else {
            (self.intent).admit_at(Command::Pet, origin, host, &mut resolve, now)?
        };
        Ok(!matches!(outcome, AdmitOutcome::Rejected(_)))
    }

    /// The frame at `time`, which counts as returned.
    pub fn frame(&mut self, time: Duration) -> Result<Selection, HostError> {
        let now = self.epoch + time;
        let delta = time.checked_sub(self.last).ok_or("reversed frame")?;
        super::serve(&mut self.contact, &mut self.stroke, &mut self.intent, now)?;
        let selection = self.intent.sample(time, delta)?;
        let senses = self.intent.senses_cursor() && !delta.is_zero();
        let cursor = (self.at).map_or(CursorSample::Unavailable, CursorSample::Available);
        let scene = Scene {
            origin: Point::new(0, 0),
            size: self.size,
            gate: Gate::Open,
            cursor: senses.then_some(cursor),
        };
        let selection = self.intent.attend(selection, time, delta, &scene)?;
        let (hand, canvas) = (super::hand(&self.contact), scene.canvas());
        let selection = (self.intent).touched(selection, time, delta, hand, canvas)?;
        if !delta.is_zero() {
            self.intent.returned(selection, time, now)?;
        }
        self.last = time;
        Ok(selection)
    }

    /// `held` while a hand keeps her going, `leaving` or, after the longest
    /// contact, `spent` during the exit, and otherwise `none`.
    pub fn phase(&self) -> &'static str {
        match self.intent.sustained() {
            Some((_, Hold::Looping)) => "held",
            Some((_, Hold::Leaving)) => "leaving",
            Some((_, Hold::Spent)) => "spent",
            None => "none",
        }
    }
}

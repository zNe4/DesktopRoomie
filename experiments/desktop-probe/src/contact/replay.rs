//! Petting without a desktop, for previews and tests.
use std::time::{Duration, Instant};

use super::Contact;
use crate::attention::{CursorSample, Gate, ReplayResolver, Scene};
use crate::direct::TouchRegion;
use crate::geometry::{CanvasPoint, Point, Size, ValidOriginBounds};
use crate::intentional::{
    ActionOrigin, Admission, AdmitOutcome, Capabilities, Command, Hold, Intentional, Selection,
};
use crate::pet_gesture::{PetStroke, Seek, Stroke};
use crate::HostError;

/// Where a hand is, on the desktop and in her window. While the window moves,
/// the two move differently.
#[derive(Clone, Copy)]
pub struct ReplayHand {
    pub desktop: [i32; 2],
    pub window: [i32; 2],
}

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
    regions: u8,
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
        if !caps.sustained_pet && !caps.pet_regions {
            return Err("No stroke can keep this character going or depends on its place".into());
        }
        if transition > crate::transition::MAX_TRANSITION_DURATION {
            return Err("Transition is too long".into());
        }
        let size = Size::new(edge, edge);
        crate::direct::validate_extent(
            crate::presentation::ClientExtent::new(size).map_err(|_| "invalid extent")?,
        )?;
        let period = Duration::from_millis(10);
        let regions = caps.regions;
        let mut intent = Intentional::new(None, period, caps, 0).with_transitions(transition);
        intent.replay_source(source)?;
        Ok(Self {
            intent,
            stroke: PetStroke::new(edge),
            contact: None,
            at: None,
            size,
            regions,
            epoch: Instant::now(),
            last: Duration::ZERO,
        })
    }

    /// The hand moved to a point on her, or with `None` left her. Whether that
    /// started a Pet. Where she is stroked cannot be told.
    pub fn hand(
        &mut self,
        at: Option<[i32; 2]>,
        time: Duration,
        resolve: &ReplayResolver<'_>,
    ) -> Result<bool, HostError> {
        let hand = at.map(|at| ReplayHand {
            desktop: at,
            window: at,
        });
        self.hand_by_place(hand, time, resolve, &|_| TouchRegion::Unavailable)
    }

    /// As [`PettingReplay::hand`], with `region_at` in the place of
    /// [`crate::direct::Presenter::region_at`]. It is asked as the runtime asks
    /// it: once for each recognized stroke, if a rule for petting depends on
    /// the place, and never for a hand that brings her back.
    pub fn hand_by_place(
        &mut self,
        at: Option<ReplayHand>,
        time: Duration,
        resolve: &ReplayResolver<'_>,
        region_at: &dyn Fn([i32; 2]) -> TouchRegion,
    ) -> Result<bool, HostError> {
        let now = self.epoch + time;
        let event = u32::try_from(time.as_millis()).map_err(|_| "Replay is too long")?;
        let root = at.map(|at| Point::new(at.desktop[0], at.desktop[1]));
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
        let Some((root, [x, y])) = root.zip(at.map(|at| at.window)) else {
            stroke.leave(event);
            return Ok(false);
        };
        let on_her = intent.pets_by_place().then_some(CanvasPoint::new(x, y));
        let seek = Seek::Start {
            slow: intent.seeks_slow(),
        };
        let terminal = intent.pet_terminal();
        let Some((kind, middle)) = stroke.motion(root, on_her, event, now, terminal, seek) else {
            return Ok(false);
        };
        let region = middle.map_or(TouchRegion::Unavailable, |at| region_at(at.pixel()));
        let region = crate::direct::declared_region(region, self.regions)?;
        let stroke = Some((kind == Stroke::Slow, region));
        let accepted = self.pet(stroke, now, resolve)?;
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
        self.pet(None, self.epoch + time, resolve)
    }

    /// By a stroke, slow or not and its place, or from her menu.
    fn pet(
        &mut self,
        stroke: Option<(bool, TouchRegion)>,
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
        let intent = &mut self.intent;
        let outcome = match stroke {
            Some((slow, region)) => intent.admit_stroke(slow, region, host, &mut resolve, now)?,
            None => intent.admit_at(Command::Pet, ActionOrigin::Popup, host, &mut resolve, now)?,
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

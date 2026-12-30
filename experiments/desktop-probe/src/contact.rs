//! The hand that keeps a sustained Pet going. Volatile and never logged.
use std::time::Instant;

use crate::geometry::Point;
use crate::intentional::{Hold, Intentional, Sustain};
use crate::pet_gesture::{dead_zone, offset, PetStroke, Seek};
use crate::touch::Hand;
use crate::HostError;

mod replay;
pub use replay::{PettingReplay, ReplayHand};

/// It has no `Debug`, so nothing can print where the hand is.
pub(crate) struct Contact {
    /// Its limits. The longest contact outlives the Pet that declared them.
    sustain: Sustain,
    dead_zone: f64,
    /// Where it last counted as moving, and when.
    anchor: Point,
    moved_at: Instant,
    away_since: Option<Instant>,
    /// Where it is now, on her. Only for a performance that answers it.
    at: Option<Point>,
}

impl Contact {
    pub(crate) fn new(sustain: Sustain, edge: u32, root: Point, now: Instant) -> Self {
        Self {
            sustain,
            dead_zone: dead_zone(edge.into()),
            anchor: root,
            moved_at: now,
            away_since: None,
            at: sustain.response.is_some().then_some(root),
        }
    }

    /// It is on her. Coming back is not movement in itself: her own outline can
    /// pass under a resting hand.
    pub(crate) fn touch(&mut self, root: Point, now: Instant) {
        self.away_since = None;
        self.at = self.sustain.response.is_some().then_some(root);
        let (dx, dy) = offset(self.anchor, root);
        if dx.hypot(dy) >= self.dead_zone {
            (self.anchor, self.moved_at) = (root, now);
        }
    }

    /// It left her, or a button or the menu took it.
    pub(crate) fn away(&mut self, now: Instant) {
        self.away_since.get_or_insert(now);
        self.at = None;
    }

    /// It rested or was away for too long, whichever came first.
    pub(crate) fn over(&self, now: Instant) -> bool {
        let since = |at| now.saturating_duration_since(at);
        since(self.moved_at) >= self.sustain.still
            || (self.away_since).is_some_and(|at| since(at) >= self.sustain.away)
    }
}

/// What the next frame may know of the hand.
pub(crate) fn hand(contact: &Option<Contact>) -> Hand {
    match contact {
        None => Hand::Gone,
        Some(contact) => contact.at.map_or(Hand::Away, Hand::At),
    }
}

/// Whether events go to a hand that is on her, or that could bring her back.
pub(crate) fn has_hand(contact: &Option<Contact>, intent: &Intentional) -> bool {
    contact.is_some() || matches!(intent.sustained(), Some((_, Hold::Leaving)))
}

/// After a stroke was accepted: the hand that keeps her going, if one can.
pub(crate) fn begin(intent: &Intentional, stroke: &mut PetStroke, now: Instant) -> Option<Contact> {
    let root = stroke.fresh_root();
    stroke.reset();
    let (sustain, _) = intent.sustained()?;
    Some(Contact::new(sustain, stroke.edge(), root?, now))
}

/// An event for that hand. `root` is where it is on her body, `None` if it is
/// not on her or not free to stroke. Merely crossing her never brings her back.
pub(crate) fn event(
    contact: &mut Option<Contact>,
    stroke: &mut PetStroke,
    intent: &mut Intentional,
    root: Option<Point>,
    time: u32,
    moved: bool,
    now: Instant,
) -> Result<(), HostError> {
    let Some(root) = root else {
        stroke.leave(time);
        if let Some(contact) = contact {
            contact.away(now);
        }
        return Ok(());
    };
    let seek = match contact {
        Some(contact) => {
            contact.touch(root, now);
            Seek::Nothing
        }
        None => Seek::Resume,
    };
    if !moved {
        stroke.enter(root, time);
    } else if (stroke.motion(root, None, time, now, None, seek)).is_some() {
        stroke.reset();
        *contact = (intent.resume()?).map(|s| Contact::new(s, stroke.edge(), root, now));
    }
    Ok(())
}

/// With every waiting event handled: is the hand still there? Nothing about a
/// hand outlasts its use, even if no event ever comes again. For petting by
/// place that does not last there is only an unfinished stroke to forget, and
/// without either of them nothing to do.
pub(crate) fn serve(
    contact: &mut Option<Contact>,
    stroke: &mut PetStroke,
    intent: &mut Intentional,
    now: Instant,
) -> Result<(), HostError> {
    if !intent.sustains() && !intent.pets_by_place() {
        return Ok(());
    }
    if intent.sustains() && contact.as_ref().is_none_or(|hand| hand.over(now)) {
        // She never goes on by herself, however the hand was lost.
        intent.leave(false)?;
        if contact.take().is_some() {
            stroke.reset();
        }
    }
    stroke.expire(now);
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;

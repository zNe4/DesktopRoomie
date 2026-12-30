//! Where she is on the desktop, and nothing else.
use crate::geometry::Point;

/// Her place is the top left of her canvas in whole desktop pixels. It can be
/// negative or partly off the desktop, as in a carry.
///
/// Rules of movement read it. That something has to follow it, and may refuse
/// to, is not known here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct World {
    position: Point,
}

impl World {
    pub(crate) const fn new(position: Point) -> Self {
        Self { position }
    }

    pub(crate) const fn position(self) -> Point {
        self.position
    }

    /// A rule or the pointer moved her.
    pub(crate) fn decide(&mut self, to: Point) {
        self.position = to;
    }

    /// She was found there, and nothing asked for is still to come.
    pub(crate) fn adopt(&mut self, seen: Point) {
        self.position = seen;
    }
}

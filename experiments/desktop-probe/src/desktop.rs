//! The desktop she lives on, and the temporary rule of where she may be on it.
//!
//! [`DesktopTopology`] is what the monitors are. [`SingleMonitor`] is a policy
//! laid over them, and only it knows of work areas and of a retained monitor.
//! Neither knows of a window system.
use crate::geometry::{
    compute_valid_origin_bounds, Point, Rect, Size, ValidOriginBounds as Bounds,
};
use crate::HostError;

/// Which way is out of the desktop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// One straight piece of the outer boundary. `coord` is its `x` for a left or
/// right side and its `y` otherwise; it runs along the other axis from `start`
/// up to but not including `end`, and is never empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BoundaryEdge {
    pub side: Side,
    pub coord: i32,
    pub start: i32,
    pub end: i32,
}

/// A monitor by its edges, which are known to be representable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Edges {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// The exact union of the active monitors, from one answer of the display
/// server. It is built whole and never edited.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DesktopTopology {
    monitors: Vec<Edges>,
}

impl DesktopTopology {
    /// An empty monitor covers nothing and is left out. `None` if an edge of
    /// any other cannot be represented: there is no topology of a part.
    pub(crate) fn new(monitors: impl IntoIterator<Item = Rect>) -> Option<Self> {
        let mut monitors = monitors
            .into_iter()
            .filter(|m| m.width != 0 && m.height != 0)
            .map(|m| {
                Some(Edges {
                    left: m.x,
                    top: m.y,
                    right: m.checked_right()?,
                    bottom: m.checked_bottom()?,
                })
            })
            .collect::<Option<Vec<_>>>()?;
        monitors.sort_unstable();
        Some(Self { monitors })
    }

    /// The outer edges of the union, sorted. Where two monitors touch or
    /// overlap there is none. This only compares edges and calculates nothing.
    pub(crate) fn boundary(&self) -> Vec<BoundaryEdge> {
        let mut pieces = Vec::new();
        for m in &self.monitors {
            for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
                self.exposed(*m, side, &mut pieces);
            }
        }
        pieces.sort_unstable();
        let mut joined: Vec<BoundaryEdge> = Vec::new();
        for piece in pieces {
            match joined.last_mut() {
                Some(last)
                    if (last.side, last.coord) == (piece.side, piece.coord)
                        && piece.start <= last.end =>
                {
                    last.end = last.end.max(piece.end);
                }
                _ => joined.push(piece),
            }
        }
        joined
    }

    /// The parts of one side of `m` with no monitor directly outside.
    fn exposed(&self, m: Edges, side: Side, pieces: &mut Vec<BoundaryEdge>) {
        let (coord, from, to) = match side {
            Side::Left => (m.left, m.top, m.bottom),
            Side::Right => (m.right, m.top, m.bottom),
            Side::Top => (m.top, m.left, m.right),
            Side::Bottom => (m.bottom, m.left, m.right),
        };
        let mut covered: Vec<_> = self
            .monitors
            .iter()
            .filter(|o| match side {
                Side::Left => o.left < coord && coord <= o.right,
                Side::Right => o.left <= coord && coord < o.right,
                Side::Top => o.top < coord && coord <= o.bottom,
                Side::Bottom => o.top <= coord && coord < o.bottom,
            })
            .map(|o| match side {
                Side::Left | Side::Right => (o.top.max(from), o.bottom.min(to)),
                Side::Top | Side::Bottom => (o.left.max(from), o.right.min(to)),
            })
            .filter(|(start, end)| start < end)
            .collect();
        covered.sort_unstable();
        let mut start = from;
        for (a, b) in covered {
            if start < a {
                pieces.push(BoundaryEdge {
                    side,
                    coord,
                    start,
                    end: a,
                });
            }
            start = start.max(b);
        }
        if start < to {
            pieces.push(BoundaryEdge {
                side,
                coord,
                start,
                end: to,
            });
        }
    }
}

/// She stays on the monitor she started on. This is a policy and no property
/// of the desktop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SingleMonitor {
    usable: Rect,
    /// Every other monitor, sorted, empty ones included.
    others: Vec<Rect>,
    overhang_allowed: bool,
}

impl SingleMonitor {
    /// `usable`: the part of the retained monitor she may rest on. `monitors`:
    /// every active monitor with its identity, of which 0 is none. A carry may
    /// hang over only if `retained` names exactly one of them.
    pub(crate) fn new(
        usable: Rect,
        monitors: impl IntoIterator<Item = (u32, Rect)>,
        retained: u32,
    ) -> Self {
        let (mut others, mut found) = (Vec::new(), 0usize);
        for (id, rect) in monitors {
            if id == retained {
                found += 1;
            } else {
                others.push(rect);
            }
        }
        others.sort_unstable_by_key(|r| (r.x, r.y, r.width, r.height));
        Self {
            usable,
            others,
            overhang_allowed: retained != 0 && found == 1,
        }
    }

    pub(crate) fn usable(&self) -> Rect {
        self.usable
    }

    /// Where the top left of a canvas of this size may rest.
    pub(crate) fn resting(&self, size: Size) -> Result<Bounds, HostError> {
        checked_probe_bounds(self.usable, size)
    }

    /// How far a carry by `pin` may take her out of `rest`, or `None` where
    /// she must stay inside.
    pub(crate) fn overhang(&self, rest: Bounds, size: Size, pin: Point) -> Option<Bounds> {
        self.overhang_allowed
            .then(|| overhang(rest, size, pin, &self.others))?
    }
}

/// Places at which a canvas of this size lies in `area`, all of them within
/// the coordinates a window can have.
pub(crate) fn checked_probe_bounds(area: Rect, size: Size) -> Result<Bounds, HostError> {
    let bounds = compute_valid_origin_bounds(area, size)?;
    for coordinate in [bounds.min_x, bounds.max_x, bounds.min_y, bounds.max_y] {
        i16::try_from(coordinate)
            .map_err(|_| "Selected-monitor placement exceeds supported X11 coordinate range")?;
    }
    Ok(bounds)
}

/// The places of a carried canvas whose pin stays over the area of `rest`.
/// `None` if she could be seen on one of `others` from there.
pub(crate) fn overhang(rest: Bounds, size: Size, pin: Point, others: &[Rect]) -> Option<Bounds> {
    let axis = |lo: i32, hi: i32, d: u32, p: i32| -> Option<(i32, i32)> {
        if p <= 0 || p as u32 >= d.checked_sub(1)? {
            return None;
        }
        let l = i64::from(lo) - i64::from(p);
        let r = i64::from(hi) + i64::from(d) - 1 - i64::from(p);
        Some((i16::try_from(l).ok()?.into(), i16::try_from(r).ok()?.into()))
    };
    let (l, r) = axis(rest.min_x, rest.max_x, size.width, pin.x)?;
    let (t, d) = axis(rest.min_y, rest.max_y, size.height, pin.y)?;
    for m in others {
        if m.width == 0
            || m.height == 0
            || (m.checked_right()? > l
                && m.checked_bottom()? > t
                && i64::from(m.x) < i64::from(r) + i64::from(size.width)
                && i64::from(m.y) < i64::from(d) + i64::from(size.height))
        {
            return None;
        }
    }
    Some(Bounds::new(l, r, t, d))
}

#[cfg(test)]
#[path = "probe_tests/desktop_tests.rs"]
mod tests;

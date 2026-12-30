//! The outer boundary against a pixel-by-pixel answer, and the policy against
//! the functions it replaced.
use super::*;
use crate::x11::monitors::{DesktopLayout, ThrowLayout};
use std::collections::BTreeSet;

/// Repeatable numbers, so that a failure can be repeated too.
struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// From `low` to `high`, both included.
    fn between(&mut self, low: i32, high: i32) -> i32 {
        low + (self.next() % (high - low + 1) as u64) as i32
    }
    fn rect(&mut self) -> Rect {
        let (x, y) = (self.between(-6, 6), self.between(-6, 6));
        // One in eight has no width, one in eight no height.
        let (w, h) = (self.between(0, 7), self.between(0, 7));
        Rect::new(x, y, w as u32, h as u32)
    }
    fn rects(&mut self, most: i32) -> Vec<Rect> {
        let mut rects: Vec<_> = (0..self.between(0, most)).map(|_| self.rect()).collect();
        if !rects.is_empty() && self.between(0, 6) == 0 {
            rects.push(rects[0]); // mirrored
        }
        rects
    }
}

fn boundary(rects: &[Rect]) -> Vec<BoundaryEdge> {
    DesktopTopology::new(rects.iter().copied())
        .expect("representable")
        .boundary()
}

fn edge(side: Side, coord: i32, start: i32, end: i32) -> BoundaryEdge {
    BoundaryEdge {
        side,
        coord,
        start,
        end,
    }
}

/// Every unit of the outer boundary, found by asking each covered pixel for
/// its four neighbors.
fn by_pixel(rects: &[Rect]) -> BTreeSet<(Side, i32, i32)> {
    let covered: BTreeSet<_> = rects
        .iter()
        .flat_map(|r| {
            let (w, h) = (r.width as i32, r.height as i32);
            (r.x..r.x + w).flat_map(move |x| (r.y..r.y + h).map(move |y| (x, y)))
        })
        .collect();
    let mut units = BTreeSet::new();
    for &(x, y) in &covered {
        for (outside, unit) in [
            ((x - 1, y), (Side::Left, x, y)),
            ((x + 1, y), (Side::Right, x + 1, y)),
            ((x, y - 1), (Side::Top, y, x)),
            ((x, y + 1), (Side::Bottom, y + 1, x)),
        ] {
            if !covered.contains(&outside) {
                units.insert(unit);
            }
        }
    }
    units
}

#[test]
fn b7_the_boundary_is_what_every_pixel_says() {
    let mut random = Random(53);
    for _ in 0..20_000 {
        let rects = random.rects(5);
        let edges = boundary(&rects);
        let units: Vec<_> = edges
            .iter()
            .flat_map(|e| (e.start..e.end).map(|at| (e.side, e.coord, at)))
            .collect();
        let unique: BTreeSet<_> = units.iter().copied().collect();
        assert_eq!(units.len(), unique.len(), "told twice: {rects:?}");
        assert_eq!(unique, by_pixel(&rects), "{rects:?}");
        assert!(edges.iter().all(|e| e.start < e.end), "{rects:?}");
        // Sorted, and nothing left to join.
        assert!(edges.windows(2).all(|w| w[0] < w[1]
            && ((w[0].side, w[0].coord) != (w[1].side, w[1].coord) || w[0].end < w[1].start)));
        let mut shuffled = rects.clone();
        shuffled.reverse();
        assert_eq!(boundary(&shuffled), edges);
    }
}

#[test]
fn b7_named_desktops_have_the_expected_edges() {
    use Side::*;
    // 360 px of the larger monitor hang below the smaller one.
    let pair = [Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440)];
    assert_eq!(
        boundary(&pair),
        [
            edge(Left, 0, 0, 1080),
            edge(Left, 1920, 1080, 1440),
            edge(Right, 4480, 0, 1440),
            edge(Top, 0, 0, 4480),
            edge(Bottom, 1080, 0, 1920),
            edge(Bottom, 1440, 1920, 4480),
        ]
    );
    let one = Rect::new(-10, -10, 10, 10);
    let alone = boundary(&[one]);
    assert_eq!(alone.len(), 4);
    // Mirrors, an empty monitor inside, on the edge or far away, and no monitor.
    assert_eq!(boundary(&[one, one]), alone);
    for empty in [
        Rect::new(-5, -5, 0, 5),
        Rect::new(-10, -10, 10, 0),
        Rect::new(500, 500, 0, 0),
    ] {
        assert_eq!(boundary(&[one, empty]), alone);
        assert_eq!(boundary(&[empty]), []);
    }
    assert_eq!(boundary(&[]), []);
    // A T: the seam under the bar is no edge, the free parts beside it are.
    let t = [Rect::new(0, 0, 30, 10), Rect::new(10, 10, 10, 10)];
    let below: Vec<_> = boundary(&t)
        .into_iter()
        .filter(|e| e.side == Bottom)
        .collect();
    assert_eq!(
        below,
        [
            edge(Bottom, 10, 0, 10),
            edge(Bottom, 10, 20, 30),
            edge(Bottom, 20, 10, 20)
        ]
    );
    // Corners that only touch, and islands, keep all their sides.
    let corner = [Rect::new(0, 0, 10, 10), Rect::new(10, 10, 10, 10)];
    let island = [Rect::new(0, 0, 10, 10), Rect::new(11, 0, 10, 10)];
    assert_eq!(boundary(&corner).len(), 8);
    // Their upper and lower sides lie on one line each, with a gap between.
    assert_eq!(boundary(&island).len(), 8);
}

#[test]
fn b7_edges_that_cannot_be_represented_refuse_the_whole_desktop() {
    let ok = |rects: &[Rect]| DesktopTopology::new(rects.iter().copied()).is_some();
    let normal = Rect::new(0, 0, 10, 10);
    assert!(ok(&[]) && ok(&[normal]));
    assert!(!ok(&[Rect::new(i32::MAX, 0, 1, 1)]));
    assert!(!ok(&[normal, Rect::new(0, i32::MAX, 1, 1)]));
    assert!(!ok(&[Rect::new(1, 1, u32::MAX, 1), normal]));
    // An empty one covers nothing, wherever it is.
    assert!(ok(&[Rect::new(i32::MAX, i32::MAX, 0, u32::MAX)]));
    // The whole range, and everything RandR can send.
    let all = Rect::new(i32::MIN, i32::MIN, u32::MAX, u32::MAX);
    assert_eq!(
        boundary(&[all, normal]),
        [
            edge(Side::Left, i32::MIN, i32::MIN, i32::MAX),
            edge(Side::Right, i32::MAX, i32::MIN, i32::MAX),
            edge(Side::Top, i32::MIN, i32::MIN, i32::MAX),
            edge(Side::Bottom, i32::MAX, i32::MIN, i32::MAX),
        ]
    );
    for x in [i16::MIN, i16::MAX] {
        for y in [i16::MIN, i16::MAX] {
            let max = u16::MAX.into();
            assert!(ok(&[Rect::new(x.into(), y.into(), max, max)]));
        }
    }
}

/// What the Host did before this module, word for word.
mod before {
    use super::*;
    pub fn others(monitors: &[(u32, Rect)], retained: u32) -> Vec<Rect> {
        let mut others: Vec<Rect> = monitors
            .iter()
            .filter(|m| m.0 != retained)
            .map(|m| m.1)
            .collect();
        if retained == 0 || monitors.iter().filter(|m| m.0 == retained).count() != 1 {
            others.push(Rect::default());
        }
        others.sort_by_key(|r| (r.x, r.y, r.width, r.height));
        others
    }
    pub fn envelope(b: Bounds, size: Size, k: Point, others: &[Rect]) -> Option<Bounds> {
        let axis = |lo: i32, hi: i32, d: u32, p: i32| -> Option<(i32, i32)> {
            if p <= 0 || p as u32 >= d.checked_sub(1)? {
                return None;
            }
            let l = i64::from(lo) - i64::from(p);
            let r = i64::from(hi) + i64::from(d) - 1 - i64::from(p);
            Some((i16::try_from(l).ok()?.into(), i16::try_from(r).ok()?.into()))
        };
        let (l, r) = axis(b.min_x, b.max_x, size.width, k.x)?;
        let (t, d) = axis(b.min_y, b.max_y, size.height, k.y)?;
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
}

/// Monitors with ids from a small set, so that 0 and repeated ones occur.
fn named(random: &mut Random) -> Vec<(u32, Rect)> {
    (0..random.between(1, 4))
        .map(|_| {
            let (x, y) = (random.between(-9, 9) * 40, random.between(-9, 9) * 40);
            // Now and then a side is empty.
            let mut side = || (random.between(0, 12) as u32 * 40).min(160);
            let rect = Rect::new(x, y, side(), side());
            (random.between(0, 6) as u32, rect)
        })
        .collect()
}

#[test]
fn b8_resting_overhang_and_change_reports_are_as_before() {
    let mut random = Random(8);
    let (mut free, mut confined) = (0, 0);
    let mut last: Option<(SingleMonitor, Rect, Vec<Rect>)> = None;
    for _ in 0..40_000 {
        let monitors = named(&mut random);
        let (retained, own) = monitors[random.between(0, monitors.len() as i32 - 1) as usize];
        // A work area that is the monitor, or leaves room for a panel.
        let usable = match random.between(0, 2) {
            0 => own,
            _ => Rect::new(own.x, own.y + 5, own.width, own.height.saturating_sub(5)),
        };
        let policy = SingleMonitor::new(usable, monitors.iter().copied(), retained);
        let others = before::others(&monitors, retained);
        assert_eq!(policy.usable(), usable);
        // An empty monitor exactly at the origin looked like the old mark of
        // doubt. It forbids overhang either way.
        if !monitors.iter().any(|m| m.1 == Rect::default()) {
            if let Some((policy_before, usable_before, others_before)) = &last {
                let changed = (usable_before, others_before) != (&usable, &others);
                assert_eq!(policy_before != &policy, changed, "{monitors:?}");
            }
            last = Some((policy.clone(), usable, others.clone()));
        }
        // The same monitors in another order are no change, now as before.
        let turned: Vec<_> = monitors.iter().rev().copied().collect();
        assert_eq!(before::others(&turned, retained), others);
        assert_eq!(SingleMonitor::new(usable, turned, retained), policy);
        let size = Size::new(random.between(8, 60) as u32, random.between(8, 60) as u32);
        let rest = compute_valid_origin_bounds(usable, size);
        assert_eq!(policy.resting(size).ok(), rest.ok(), "{monitors:?}");
        let Ok(rest) = rest else { continue };
        let pin = Point::new(random.between(-1, 61), random.between(-1, 61));
        let over = policy.overhang(rest, size, pin);
        assert_eq!(
            over,
            before::envelope(rest, size, pin, &others),
            "{monitors:?} retained={retained} size={size} pin={pin}"
        );
        if over.is_some() {
            free += 1;
        } else {
            confined += 1;
        }
    }
    // The comparison saw every kind of answer.
    assert!(free > 500 && confined > 500, "{free} {confined}");
}

#[test]
fn b8_an_ambiguous_retained_monitor_never_allows_overhang() {
    let own = Rect::new(0, 0, 400, 400);
    let far = Rect::new(5000, 0, 400, 400);
    let (size, pin) = (Size::new(100, 100), Point::new(50, 50));
    let over = |monitors: &[(u32, Rect)], retained| {
        let policy = SingleMonitor::new(own, monitors.iter().copied(), retained);
        let rest = policy.resting(size).unwrap();
        policy.overhang(rest, size, pin).is_some()
    };
    assert!(over(&[(7, own)], 7));
    assert!(over(&[(7, own), (8, far)], 7));
    // Two others with the same id say nothing about hers.
    assert!(over(&[(7, own), (8, far), (8, far)], 7));
    assert!(!over(&[(0, own)], 0));
    assert!(!over(&[(7, own), (7, own)], 7));
    assert!(!over(&[(7, own), (7, far)], 7));
    // Others that are empty, unrepresentable or in reach.
    assert!(!over(&[(7, own), (8, Rect::new(5000, 0, 0, 400))], 7));
    assert!(!over(&[(7, own), (8, Rect::new(i32::MAX, 0, 9, 9))], 7));
    assert!(!over(&[(7, own), (8, Rect::new(400, 0, 400, 400))], 7));
}

/// The throw rule is no part of the policy and stayed where it was. Each pixel
/// of the desktop belongs to exactly one monitor, and none lies outside.
#[test]
fn b8_throws_need_monitors_that_cover_every_pixel_once() {
    let mut random = Random(38);
    let mut eligible = 0;
    let root = Size::new(4, 3);
    for _ in 0..60_000 {
        // Cut the root in two at random, then sometimes disturb one piece.
        let cut = random.between(0, 4);
        let mut monitors = vec![
            Rect::new(0, 0, cut as u32, 3),
            Rect::new(cut, 0, 4 - cut as u32, 3),
        ];
        monitors.retain(|m| m.width != 0 || random.between(0, 3) == 0);
        if random.between(0, 1) == 0 {
            let (w, h) = (random.between(0, 4), random.between(0, 3));
            let at = random.between(0, monitors.len() as i32 - 1) as usize;
            let (x, y) = (random.between(-1, 3), random.between(-1, 2));
            monitors[at] = Rect::new(x, y, w as u32, h as u32);
        }
        let mut hits = [[0; 6]; 9];
        for m in &monitors {
            for x in m.x..m.x + m.width as i32 {
                for y in m.y..m.y + m.height as i32 {
                    hits[(x + 1) as usize][(y + 1) as usize] += 1;
                }
            }
        }
        let exact = hits.iter().enumerate().all(|(x, column)| {
            (column.iter().enumerate())
                .all(|(y, &n)| n == i32::from((1..=4).contains(&x) && (1..=3).contains(&y)))
        }) && monitors.iter().all(|m| m.width != 0 && m.height != 0);
        assert_eq!(ThrowLayout::new(root, monitors.clone()).is_some(), exact);
        eligible += usize::from(exact);
    }
    assert!(eligible > 1_000 && eligible < 59_000);
}

#[test]
fn b8_a_desktop_it_cannot_represent_still_has_a_policy() {
    let own = Rect::new(0, 0, 400, 400);
    let wide = Rect::new(i32::MAX, 0, 9, 9);
    let layout = DesktopLayout {
        policy: SingleMonitor::new(own, [(7, own), (8, wide)], 7),
        monitors: vec![own, wide],
        primary_monitor: None,
        current_desktop: 0,
        desktop_workarea: None,
    };
    assert_eq!(layout.topology(), None);
    assert_eq!(layout.usable_area(), own);
    assert!(layout.policy.resting(Size::new(100, 100)).is_ok());
    assert!(crate::desktop_report(&layout).contains("not representable"));
}

#[test]
fn the_diagnosis_names_every_monitor_and_outer_edge() {
    let monitors = vec![Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 2560, 1440)];
    let layout = DesktopLayout {
        policy: SingleMonitor::new(monitors[0], [(7, monitors[0]), (8, monitors[1])], 7),
        monitors,
        primary_monitor: None,
        current_desktop: 0,
        desktop_workarea: None,
    };
    assert_eq!(
        crate::desktop_report(&layout),
        "  Active monitor:         1920x1080 at +0+0\n\
         \x20 Active monitor:         2560x1440 at +1920+0\n\
         \x20 Outer edge left:        x=0, y=0..1080\n\
         \x20 Outer edge left:        x=1920, y=1080..1440\n\
         \x20 Outer edge right:       x=4480, y=0..1440\n\
         \x20 Outer edge top:         y=0, x=0..4480\n\
         \x20 Outer edge bottom:      y=1080, x=0..1920\n\
         \x20 Outer edge bottom:      y=1440, x=1920..4480\n"
    );
}

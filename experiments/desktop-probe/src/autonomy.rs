//! Quiet routine policy. The owner supplies settled facts, time and outcomes.

use std::time::{Duration, Instant};

use crate::geometry::{Point, ValidOriginBounds};
use crate::intentional::{ActionOutcome, Command, Terminal};

pub(super) struct RoutineFacts {
    pub(super) origin: Point,
    pub(super) bounds: ValidOriginBounds,
    pub(super) edge: u32,
    pub(super) ground: bool,
    pub(super) standing: bool,
    pub(super) can_change_posture: bool,
    pub(super) speed: f64,
}

pub(super) struct QuietRoutine {
    deadline: Option<Instant>,
    action: Option<u64>,
    anchor: Option<Point>,
    placement_desktop: Option<u32>,
    walk_inhibited: bool,
    rng: u64,
}

impl QuietRoutine {
    pub(super) fn new(seed: u64) -> Self {
        Self {
            deadline: None,
            action: None,
            anchor: None,
            placement_desktop: None,
            walk_inhibited: false,
            rng: seed,
        }
    }

    fn random(&mut self, max: u64) -> u64 {
        // SplitMix64, with a seed supplied once by the owner.
        self.rng = self.rng.wrapping_add(0x9e3779b97f4a7c15);
        let mut bits = self.rng;
        bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d049bb133111eb);
        (bits ^ (bits >> 31)) % max
    }

    pub(super) fn invalidate(&mut self) {
        self.deadline = None;
    }

    pub(super) fn accepted(&mut self, id: u64) {
        assert!(
            self.action.replace(id).is_none(),
            "routine action already outstanding"
        );
        self.invalidate();
    }

    pub(super) fn terminal(&mut self, outcome: ActionOutcome) {
        assert_eq!(self.action.take(), Some(outcome.id));
        if matches!(
            (outcome.command, outcome.terminal),
            (Command::Walk(_), Terminal::Failed(_))
        ) {
            self.walk_inhibited = true;
        }
        self.invalidate();
    }

    pub(super) fn placement(&mut self, destination: Option<u32>) {
        self.placement_desktop = destination;
    }

    pub(super) fn settled(&mut self, desktop: u32, origin: Point) {
        if self.placement_desktop == Some(desktop) {
            self.placed(origin);
        } else {
            self.anchor.get_or_insert(origin);
        }
    }

    #[cfg(test)]
    pub(super) fn anchor(&self) -> Option<Point> {
        self.anchor
    }

    #[cfg(test)]
    pub(super) fn walk_inhibited(&self) -> bool {
        self.walk_inhibited
    }

    pub(super) fn placed(&mut self, origin: Point) {
        self.anchor = Some(origin);
        self.placement(None);
        self.bounds_changed();
        self.invalidate();
    }

    pub(super) fn bounds_changed(&mut self) {
        self.walk_inhibited = false;
    }

    pub(super) fn deadline(
        &mut self,
        facts: Option<&RoutineFacts>,
        now: Instant,
    ) -> Option<Instant> {
        let available = facts.is_some_and(|f| f.standing || f.can_change_posture);
        if !available || self.action.is_some() {
            self.invalidate();
            return None;
        }
        if self.deadline.is_none() {
            let standing = facts.expect("available facts").standing;
            let seconds = if standing {
                25 + self.random(51)
            } else {
                45 + self.random(46)
            };
            self.deadline = Some(now + Duration::from_secs(seconds));
        }
        self.deadline
    }

    pub(super) fn decide(&mut self, facts: &RoutineFacts, now: Instant) -> Option<Command> {
        if self.deadline.is_none_or(|at| now < at) {
            return None;
        }
        self.invalidate();
        if !facts.standing {
            return facts.can_change_posture.then_some(Command::Stand);
        }
        // Quiet 6, short walk 3, sit 1. An unavailable choice stays quiet.
        match self.random(10) {
            0 if facts.can_change_posture => Some(Command::Sit),
            1..=3 if !self.walk_inhibited => self.target(facts).map(Command::Walk),
            _ => None,
        }
    }

    fn target(&mut self, facts: &RoutineFacts) -> Option<Point> {
        let bounds = facts.bounds;
        if facts.ground && facts.origin.y != bounds.max_y {
            return None;
        }
        let mut home = bounds.clamp(self.anchor.unwrap_or(facts.origin));
        if facts.ground {
            home.y = bounds.max_y;
        }
        let edge = f64::from(facts.edge);
        let radius_x = (1.25 * edge).round().clamp(64.0, 640.0) as i32;
        let radius_y = (0.6 * edge).round().clamp(32.0, 320.0) as i32;
        let min_walk = (0.2 * edge).round().max(24.0).max(facts.speed);
        let max_walk = facts.speed * 3.0;
        if min_walk > max_walk {
            return None;
        }
        let region = ValidOriginBounds::new(
            bounds.min_x.max(home.x.saturating_sub(radius_x)),
            bounds.max_x.min(home.x.saturating_add(radius_x)),
            if facts.ground {
                home.y
            } else {
                bounds.min_y.max(home.y.saturating_sub(radius_y))
            },
            if facts.ground {
                home.y
            } else {
                bounds.max_y.min(home.y.saturating_add(radius_y))
            },
        );
        let leg = min_walk..=max_walk;
        if !region.contains(facts.origin) {
            return recovery_target(facts.origin, home, bounds, region, leg);
        }
        // Restrict sampling to the neighborhood reachable in one short walk.
        let reach = max_walk.ceil() as i32;
        let mut axis = |origin: i32, min: i32, max: i32| {
            let lo = min.max(origin.saturating_sub(reach));
            let hi = max.min(origin.saturating_add(reach));
            (lo <= hi).then(|| {
                let offset = self.random((i64::from(hi) - i64::from(lo) + 1) as u64);
                i32::try_from(i64::from(lo) + offset as i64).expect("bounded axis")
            })
        };
        for _ in 0..8 {
            let target = Point::new(
                axis(facts.origin.x, region.min_x, region.max_x)?,
                if facts.ground {
                    home.y
                } else {
                    axis(facts.origin.y, region.min_y, region.max_y)?
                },
            );
            if leg.contains(&distance(facts.origin, target)) && representable(target) {
                return Some(target);
            }
        }
        None
    }
}

fn distance(from: Point, to: Point) -> f64 {
    (f64::from(to.x) - f64::from(from.x)).hypot(f64::from(to.y) - f64::from(from.y))
}

fn representable(point: Point) -> bool {
    i16::try_from(point.x).is_ok() && i16::try_from(point.y).is_ok()
}

fn recovery_target(
    origin: Point,
    home: Point,
    bounds: ValidOriginBounds,
    region: ValidOriginBounds,
    leg: std::ops::RangeInclusive<f64>,
) -> Option<Point> {
    let home_distance = distance(origin, home);
    let fraction = (leg.end() / home_distance).min(1.0);
    // Check the lattice points adjacent to the endpoint. Clamping to the
    // segment's coordinate limits prevents rounding past home.
    let axis = |start: i32, end: i32| {
        let at = f64::from(start) + (f64::from(end) - f64::from(start)) * fraction;
        [at.floor() as i32, at.ceil() as i32].map(|p| p.clamp(start.min(end), start.max(end)))
    };
    let region_distance = |p| distance(p, region.clamp(p));
    axis(origin.x, home.x)
        .into_iter()
        .flat_map(|x| axis(origin.y, home.y).map(|y| Point::new(x, y)))
        .filter(|&p| {
            bounds.contains(p)
                && representable(p)
                && leg.contains(&distance(origin, p))
                && distance(p, home) < home_distance
                && region_distance(p) <= region_distance(origin)
        })
        .min_by(|&a, &b| {
            region_distance(a)
                .total_cmp(&region_distance(b))
                .then_with(|| distance(a, home).total_cmp(&distance(b, home)))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intentional::ActionOrigin;

    fn facts() -> RoutineFacts {
        RoutineFacts {
            origin: Point::new(500, 480),
            bounds: ValidOriginBounds::new(-900, 1200, -750, 480),
            edge: 380,
            ground: false,
            standing: true,
            can_change_posture: true,
            speed: 105.0,
        }
    }

    #[test]
    fn one_deadline_rearms_after_unavailability_terminal_or_quiet_choice() {
        let now = Instant::now();
        let facts = facts();
        let mut routine = QuietRoutine::new(4);
        let at = routine.deadline(Some(&facts), now).unwrap();
        assert_eq!(
            routine.deadline(Some(&facts), now + Duration::from_secs(1)),
            Some(at)
        );
        assert_eq!(routine.decide(&facts, now), None);
        assert_eq!(routine.deadline(None, at), None);
        let restart = at + Duration::from_secs(400);
        let next = routine.deadline(Some(&facts), restart).unwrap();
        assert!(next > restart);
        routine.walk_inhibited = true;
        let standing_only = RoutineFacts {
            can_change_posture: false,
            ..facts
        };
        assert_eq!(routine.decide(&standing_only, next), None);
        assert!(routine.deadline(Some(&standing_only), next).unwrap() > next);
        routine.accepted(1);
        assert_eq!(routine.deadline(Some(&facts), restart), None);
        routine.terminal(ActionOutcome {
            id: 1,
            origin: ActionOrigin::Routine,
            command: Command::Sit,
            terminal: Terminal::Completed,
        });
        let seated = RoutineFacts {
            standing: false,
            ..facts
        };
        let rest = routine.deadline(Some(&seated), next).unwrap();
        assert!(rest > next);
        assert_eq!(routine.decide(&seated, rest), Some(Command::Stand));
        assert_eq!(routine.decide(&seated, rest), None);
        let manual_sit = RoutineFacts {
            can_change_posture: false,
            ..seated
        };
        assert_eq!(routine.deadline(Some(&manual_sit), rest), None);
    }

    #[test]
    fn bounded_targets_respect_home_checked_geometry_and_floor() {
        let mut routine = QuietRoutine::new(9);
        let facts = facts();
        let home = Point::new(700, 400);
        routine.settled(0, home);
        for ground in [false, true] {
            let facts = RoutineFacts { ground, ..facts };
            let mut count = 0;
            for _ in 0..32 {
                if let Some(target) = routine.target(&facts) {
                    count += 1;
                    assert!(facts.bounds.contains(target));
                    assert!((target.x - home.x).abs() <= 475);
                    assert!((target.y - home.y).abs() <= 228);
                    if ground {
                        assert_eq!(target.y, facts.bounds.max_y);
                    }
                    let (dx, dy) = (target.x - facts.origin.x, target.y - facts.origin.y);
                    assert!((105.0..=315.0).contains(&f64::from(dx).hypot(f64::from(dy))));
                }
            }
            assert!(count > 0);
        }
        let off_floor = RoutineFacts {
            ground: true,
            origin: Point::new(500, 470),
            ..facts
        };
        assert!(routine.target(&off_floor).is_none());
        let tiny = RoutineFacts {
            bounds: ValidOriginBounds::new(500, 501, 480, 481),
            ..facts
        };
        assert!(routine.target(&tiny).is_none());
        assert_eq!(routine.anchor, Some(home));
    }

    #[test]
    fn displaced_floor_walks_reenter_the_roaming_region_without_reanchoring() {
        let home = Point::new(1500, 400);
        for x in [700, 600] {
            let mut routine = QuietRoutine::new(9);
            routine.settled(0, home);
            let mut facts = RoutineFacts {
                origin: Point::new(x, 480),
                bounds: ValidOriginBounds::new(0, 1540, 0, 480),
                ground: true,
                ..facts()
            };
            for _ in 0..3 {
                let previous = facts.origin;
                facts.origin = routine.target(&facts).unwrap();
                assert_eq!(facts.origin.y, 480);
                if previous.x >= 1025 {
                    assert!((1025..=1540).contains(&facts.origin.x));
                    break;
                }
                assert!((105..=315).contains(&(facts.origin.x - previous.x)));
            }
            assert!((1025..=1540).contains(&facts.origin.x));
            assert_eq!(routine.anchor(), Some(home));
        }
    }

    #[test]
    fn diagonal_recovery_progresses_inside_clipped_negative_bounds_or_stays_quiet() {
        let mut routine = QuietRoutine::new(2);
        let home = Point::new(100, 100);
        routine.settled(0, home);
        let facts = RoutineFacts {
            origin: Point::new(-820, -620),
            bounds: ValidOriginBounds::new(-900, -100, -750, -80),
            ..facts()
        };
        let effective = facts.bounds.clamp(home);
        let region = ValidOriginBounds::new(-575, -100, -308, -80);
        let target = routine.target(&facts).unwrap();
        assert!(facts.bounds.contains(target));
        assert!(target.x > facts.origin.x && target.y > facts.origin.y);
        assert!((105.0..=315.0).contains(&distance(facts.origin, target)));
        assert!(distance(target, effective) < distance(facts.origin, effective));
        assert!(
            distance(target, region.clamp(target))
                < distance(facts.origin, region.clamp(facts.origin))
        );
        assert_eq!(routine.anchor(), Some(home));
        assert_eq!(
            recovery_target(
                Point::new(0, 0),
                Point::new(2, 2),
                ValidOriginBounds::new(0, 2, 0, 2),
                ValidOriginBounds::new(1, 2, 1, 2),
                24.0..=30.0
            ),
            None
        );
        let mut inhibited = QuietRoutine::new(3); // First due choice is Walk.
        inhibited.settled(0, home);
        inhibited.accepted(1);
        inhibited.terminal(ActionOutcome {
            id: 1,
            origin: ActionOrigin::Routine,
            command: Command::Walk(target),
            terminal: Terminal::Failed("refused"),
        });
        let due = inhibited.deadline(Some(&facts), Instant::now()).unwrap();
        assert_eq!(inhibited.decide(&facts, due), None);
    }

    #[test]
    fn only_correlated_placement_reanchors_and_refusal_survives_workspace_return() {
        let mut routine = QuietRoutine::new(2);
        let home = Point::new(20, 40);
        let other = Point::new(40, 80);
        routine.settled(0, home);
        routine.accepted(1);
        routine.terminal(ActionOutcome {
            id: 1,
            origin: ActionOrigin::Routine,
            command: Command::Walk(other),
            terminal: Terminal::Failed("refusal"),
        });
        routine.settled(1, other);
        routine.settled(0, other);
        assert!(routine.walk_inhibited);
        assert_eq!(routine.anchor, Some(home));
        routine.bounds_changed();
        assert!(!routine.walk_inhibited);
        assert_eq!(routine.anchor, Some(home));
        routine.placement(Some(2));
        routine.settled(1, other);
        assert_eq!(routine.anchor, Some(home));
        routine.placement(None);
        routine.settled(2, other);
        assert_eq!(routine.anchor, Some(home));
        routine.placement(Some(2));
        routine.settled(2, other);
        routine.settled(2, home);
        assert_eq!(routine.anchor, Some(other));
    }
}

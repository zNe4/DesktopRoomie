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
    pub(super) speed: Option<f64>,
    /// Structural `IdleCue` availability for standing and routine-seated posture.
    pub(super) idle_cue_standing: bool,
    pub(super) idle_cue_sitting: bool,
}

/// Seated cue margins inside the routine-seated interval.
const SEATED_CUE_MARGIN: Duration = Duration::from_secs(10);

pub(super) struct QuietRoutine {
    deadline: Option<Instant>,
    action: Option<u64>,
    anchor: Option<Point>,
    placement_desktop: Option<u32>,
    walk_inhibited: bool,
    rng: u64,
    // One routine-seated episode: created together, cleared together.
    stand_at: Option<Instant>,
    seated_cue_at: Option<Instant>,
    seated_cue_used: bool,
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
            stand_at: None,
            seated_cue_at: None,
            seated_cue_used: false,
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

    /// Internal: clear only the armed deadline. The routine-seated episode
    /// survives its own actions and temporary pauses.
    fn disarm(&mut self) {
        self.deadline = None;
    }

    fn end_episode(&mut self) {
        self.stand_at = None;
        self.seated_cue_at = None;
        self.seated_cue_used = false;
    }

    /// External interruption: clear the deadline and the seated episode.
    pub(super) fn invalidate(&mut self) {
        self.disarm();
        self.end_episode();
    }

    pub(super) fn accepted(&mut self, id: u64, command: Command) {
        assert!(
            self.action.replace(id).is_none(),
            "routine action already outstanding"
        );
        if command == Command::Stand {
            self.end_episode();
        }
        self.disarm();
    }

    pub(super) fn terminal(&mut self, outcome: ActionOutcome) {
        assert_eq!(self.action.take(), Some(outcome.id));
        if matches!(
            (outcome.command, outcome.terminal),
            (Command::Walk(_), Terminal::Failed(_))
        ) {
            self.walk_inhibited = true;
        }
        self.disarm();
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

    #[cfg(test)]
    pub(super) fn state(&self) -> u64 {
        self.rng
    }

    /// Nothing is left of a wait or of a seated episode.
    #[cfg(test)]
    pub(super) fn reset_already(&self) -> bool {
        self.deadline.is_none()
            && self.stand_at.is_none()
            && self.seated_cue_at.is_none()
            && !self.seated_cue_used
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
        // Leaving routine-seated posture ends the episode whenever facts are
        // observed, before the disarm-only path.
        if facts.is_some_and(|f| f.standing || !f.can_change_posture) {
            self.end_episode();
        }
        // Nothing to choose from: no timer at all.
        let available = facts.is_some_and(|f| {
            f.can_change_posture || f.standing && (f.speed.is_some() || f.idle_cue_standing)
        });
        if !available || self.action.is_some() {
            self.disarm();
            return None;
        }
        if self.deadline.is_none() {
            let facts = facts.expect("available facts");
            self.deadline = Some(if facts.standing {
                now + Duration::from_secs(25 + self.random(51))
            } else {
                self.seated_deadline(facts, now)
            });
        }
        self.deadline
    }

    fn seated_deadline(&mut self, facts: &RoutineFacts, now: Instant) -> Instant {
        let stand_at = match self.stand_at {
            Some(stand_at) => stand_at,
            None => {
                let stand_at = now + Duration::from_secs(45 + self.random(46));
                self.stand_at = Some(stand_at);
                // With no seated cue, exactly the single legacy draw.
                if facts.idle_cue_sitting && stand_at - now >= SEATED_CUE_MARGIN * 2 {
                    let earliest = now + SEATED_CUE_MARGIN;
                    let span = (stand_at - SEATED_CUE_MARGIN) - earliest;
                    let offset = self.random(span.as_millis() as u64 + 1);
                    self.seated_cue_at = Some(earliest + Duration::from_millis(offset));
                }
                stand_at
            }
        };
        if now >= stand_at {
            now
        } else if let Some(cue_at) = self.seated_cue_at.filter(|_| !self.seated_cue_used) {
            cue_at.min(stand_at)
        } else {
            stand_at
        }
    }

    pub(super) fn decide(&mut self, facts: &RoutineFacts, now: Instant) -> Option<Command> {
        if self.deadline.is_none_or(|at| now < at) {
            return None;
        }
        self.disarm();
        if !facts.standing {
            if !facts.can_change_posture {
                return None;
            }
            let stand_due = self.stand_at.is_none_or(|at| now >= at);
            if !stand_due
                && self
                    .seated_cue_at
                    .is_some_and(|at| !self.seated_cue_used && now >= at)
            {
                // At most one cue per episode; its outcome never redraws stand_at.
                self.seated_cue_used = true;
                self.seated_cue_at = None;
                return Some(Command::IdleCue);
            }
            return stand_due.then_some(Command::Stand);
        }
        // Quiet 6, short walk 3, sit 1. An unavailable choice stays quiet. A
        // quiet roll may become an IdleCue; without cues the RNG is unchanged.
        match self.random(10) {
            0 if facts.can_change_posture => Some(Command::Sit),
            1..=3 if !self.walk_inhibited => self.target(facts).map(Command::Walk),
            4..=9 if facts.idle_cue_standing && self.random(2) == 0 => Some(Command::IdleCue),
            _ => None,
        }
    }

    fn target(&mut self, facts: &RoutineFacts) -> Option<Point> {
        let speed = facts.speed?;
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
        let min_walk = (0.2 * edge).round().max(24.0).max(speed);
        let max_walk = speed * 3.0;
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
            speed: Some(105.0),
            idle_cue_standing: false,
            idle_cue_sitting: false,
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
        routine.accepted(1, Command::Sit);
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
    fn both_waits_reach_exactly_their_ends() {
        let now = Instant::now();
        for (standing, ends) in [(true, (25, 75)), (false, (45, 90))] {
            let facts = RoutineFacts {
                standing,
                ..facts()
            };
            let waits = (0..2000).map(|seed| {
                let due = QuietRoutine::new(seed).deadline(Some(&facts), now);
                (due.unwrap() - now).as_secs()
            });
            assert_eq!(
                (waits.clone().min(), waits.max()),
                (Some(ends.0), Some(ends.1))
            );
        }
    }

    // --- S5-A Q1: IdleCue scheduling ----------------------------------------

    fn seated(cue: bool) -> RoutineFacts {
        RoutineFacts {
            standing: false,
            idle_cue_sitting: cue,
            ..facts()
        }
    }

    fn outcome(id: u64, command: Command) -> ActionOutcome {
        ActionOutcome {
            id,
            origin: ActionOrigin::Routine,
            command,
            terminal: Terminal::Completed,
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn q1_n01_seated_cue_preserves_stand_at_fires_once_and_survives_pauses() {
        let now = Instant::now();
        let facts = seated(true);
        let mut routine = QuietRoutine::new(11);
        let first = routine.deadline(Some(&facts), now).unwrap();
        let stand_at = routine.stand_at.unwrap();
        let cue_at = routine.seated_cue_at.unwrap();
        assert!((now + SECOND * 45..=now + SECOND * 90).contains(&stand_at));
        assert!(now + SEATED_CUE_MARGIN <= cue_at && cue_at <= stand_at - SEATED_CUE_MARGIN);
        assert_eq!(first, cue_at);
        // A temporary pause disarms only; resumption re-arms the same episode.
        assert_eq!(routine.deadline(None, now + SECOND), None);
        assert_eq!(
            (routine.stand_at, routine.seated_cue_at),
            (Some(stand_at), Some(cue_at))
        );
        assert_eq!(
            routine.deadline(Some(&facts), now + SECOND * 2),
            Some(cue_at)
        );
        assert_eq!(routine.decide(&facts, cue_at), Some(Command::IdleCue));
        assert!(routine.seated_cue_used && routine.seated_cue_at.is_none());
        // Acceptance and per-turn unavailability while the cue plays keep stand_at.
        routine.accepted(7, Command::IdleCue);
        assert_eq!(routine.deadline(Some(&facts), cue_at), None);
        assert_eq!(routine.deadline(None, cue_at + SECOND), None);
        assert_eq!(routine.stand_at, Some(stand_at));
        routine.terminal(outcome(7, Command::IdleCue));
        // No redraw and no second cue: the episode's stand deadline is armed.
        assert_eq!(
            routine.deadline(Some(&facts), cue_at + SECOND * 2),
            Some(stand_at)
        );
        assert_eq!(routine.decide(&facts, stand_at), Some(Command::Stand));
        routine.accepted(8, Command::Stand);
        assert_eq!(
            (
                routine.stand_at,
                routine.seated_cue_at,
                routine.seated_cue_used
            ),
            (None, None, false)
        );
    }

    #[test]
    fn q1_n01_noop_preserves_stand_at_and_expiry_during_a_cue_stands_at_its_terminal() {
        let now = Instant::now();
        let facts = seated(true);
        let mut routine = QuietRoutine::new(5);
        let cue_at = routine.deadline(Some(&facts), now).unwrap();
        let stand_at = routine.stand_at.unwrap();
        // NoOp: the owner re-arms immediately; the episode is unchanged.
        assert_eq!(routine.decide(&facts, cue_at), Some(Command::IdleCue));
        assert_eq!(routine.deadline(Some(&facts), cue_at), Some(stand_at));
        // A long cue: stand_at passes while the cue is outstanding.
        let mut routine = QuietRoutine::new(5);
        routine.deadline(Some(&facts), now).unwrap();
        assert_eq!(routine.decide(&facts, cue_at), Some(Command::IdleCue));
        routine.accepted(3, Command::IdleCue);
        let terminal = stand_at + SECOND * 30;
        assert_eq!(routine.deadline(Some(&facts), stand_at), None);
        routine.terminal(outcome(3, Command::IdleCue));
        assert_eq!(routine.deadline(Some(&facts), terminal), Some(terminal));
        assert_eq!(routine.decide(&facts, terminal), Some(Command::Stand));
        // A pause covering both cue and stand deadlines resumes with Stand only.
        let mut routine = QuietRoutine::new(5);
        routine.deadline(Some(&facts), now).unwrap();
        assert_eq!(routine.deadline(None, now), None);
        let late = stand_at + SECOND;
        assert_eq!(routine.deadline(Some(&facts), late), Some(late));
        assert_eq!(routine.decide(&facts, late), Some(Command::Stand));
    }

    #[test]
    fn q1_n01_external_invalidation_and_leaving_routine_sitting_end_the_episode() {
        let now = Instant::now();
        let facts = seated(true);
        let mut routine = QuietRoutine::new(21);
        routine.deadline(Some(&facts), now).unwrap();
        let stand_at = routine.stand_at.unwrap();
        routine.invalidate();
        assert_eq!(
            (
                routine.deadline,
                routine.stand_at,
                routine.seated_cue_at,
                routine.seated_cue_used
            ),
            (None, None, None, false)
        );
        routine.deadline(Some(&facts), now + SECOND).unwrap();
        assert_ne!(routine.stand_at, Some(stand_at));
        // Placement is external as well.
        routine.placed(Point::new(1, 2));
        assert!(routine.stand_at.is_none() && routine.seated_cue_at.is_none());

        // I1: routine-seated -> stdin stand -> stdin sit (manual) leaves no
        // stale stand_at, with or without a standing observation between.
        let manual = RoutineFacts {
            can_change_posture: false,
            ..facts
        };
        for observe_standing in [true, false] {
            let mut routine = QuietRoutine::new(21);
            routine.deadline(Some(&facts), now).unwrap();
            // Developer actions are outstanding: no facts, disarm only.
            assert_eq!(routine.deadline(None, now + SECOND), None);
            assert!(routine.stand_at.is_some());
            if observe_standing {
                routine.deadline(
                    Some(&RoutineFacts {
                        standing: true,
                        ..facts
                    }),
                    now + SECOND,
                );
                assert!(routine.stand_at.is_none());
            }
            assert_eq!(routine.deadline(Some(&manual), now + SECOND * 2), None);
            assert!(routine.stand_at.is_none() && routine.seated_cue_at.is_none());
        }
    }

    #[test]
    fn q1_routine_rng_is_unchanged_without_cues() {
        let now = Instant::now();
        // Seated: exactly the single legacy draw.
        for seed in 0..32 {
            let mut routine = QuietRoutine::new(seed);
            let mut reference = QuietRoutine::new(seed);
            let expected = now + Duration::from_secs(45 + reference.random(46));
            assert_eq!(routine.deadline(Some(&seated(false)), now), Some(expected));
            assert_eq!(routine.rng, reference.rng);
            assert!(routine.seated_cue_at.is_none());
            let mut cued = QuietRoutine::new(seed);
            cued.deadline(Some(&seated(true)), now);
            assert_eq!(cued.stand_at, Some(expected));
            assert!(cued.seated_cue_at.is_some());
        }
        // Standing: the legacy decision and RNG sequence, roll by roll.
        let legacy = |routine: &mut QuietRoutine, facts: &RoutineFacts| match routine.random(10) {
            0 if facts.can_change_posture => Some(Command::Sit),
            1..=3 if !routine.walk_inhibited => routine.target(facts).map(Command::Walk),
            _ => None,
        };
        let facts = facts();
        let mut routine = QuietRoutine::new(99);
        let mut reference = QuietRoutine::new(99);
        for _ in 0..200 {
            routine.deadline = Some(now);
            assert_eq!(routine.decide(&facts, now), legacy(&mut reference, &facts));
            assert_eq!(routine.rng, reference.rng);
        }
        // With standing cues, only quiet rolls become IdleCue.
        let cues = RoutineFacts {
            idle_cue_standing: true,
            ..facts
        };
        let (mut emitted, mut walked) = (0, 0);
        for seed in 0..400 {
            let mut routine = QuietRoutine::new(seed);
            let mut reference = QuietRoutine::new(seed);
            let roll = reference.random(10);
            routine.deadline = Some(now);
            match routine.decide(&cues, now) {
                Some(Command::IdleCue) => {
                    assert!((4..=9).contains(&roll));
                    emitted += 1;
                }
                Some(Command::Walk(_)) => walked += 1,
                _ => {}
            }
        }
        assert!(emitted > 0 && walked > 0);
        // A manually seated character has no routine and no cue.
        let manual = RoutineFacts {
            can_change_posture: false,
            ..seated(true)
        };
        assert_eq!(QuietRoutine::new(1).deadline(Some(&manual), now), None);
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
        inhibited.accepted(1, Command::Walk(target));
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
        routine.accepted(1, Command::Walk(other));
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

    #[test]
    fn the_routine_offers_only_what_she_can_do() {
        for bits in 0..8 {
            let [walks, sits, cues] = [1, 2, 4].map(|bit| bits & bit != 0);
            let facts = RoutineFacts {
                speed: walks.then_some(105.0),
                can_change_posture: sits,
                idle_cue_standing: cues,
                ..facts()
            };
            let mut now = Instant::now();
            let mut routine = QuietRoutine::new(1);
            if bits == 0 {
                // Nothing to choose from, so nothing wakes the host.
                assert_eq!(routine.deadline(Some(&facts), now), None);
                continue;
            }
            let mut seen = [false; 3];
            for _ in 0..500 {
                now = routine.deadline(Some(&facts), now).unwrap();
                match routine.decide(&facts, now) {
                    None => {}
                    Some(Command::Walk(_)) => seen[0] = true,
                    Some(Command::Sit) => seen[1] = true,
                    Some(Command::IdleCue) => seen[2] = true,
                    other => panic!("{other:?}"),
                }
            }
            assert_eq!(seen, [walks, sits, cues]);
        }
    }
}

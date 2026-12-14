//! Deliberate buttonless strokes, measured in root coordinates and X event time.

use std::time::{Duration, Instant};

use crate::geometry::Point;

const MAX_GAP_MS: u32 = 250;
const EPISODE_MS: u32 = 1500;
const PET_COOLDOWN: Duration = Duration::from_millis(1500);
const REJECT_COOLDOWN: Duration = Duration::from_millis(600);

#[derive(Clone, Copy)]
struct Sample {
    root: Point,
    time: u32,
}

struct Episode {
    started: u32,
    reference: Point,
    peak: Point,
    direction: Option<(f64, f64)>,
    reversals: u8,
}

impl Episode {
    fn new(sample: Sample) -> Self {
        Self {
            started: sample.time,
            reference: sample.root,
            peak: sample.root,
            direction: None,
            reversals: 0,
        }
    }

    fn advance(&mut self, root: Point, deadband: f64, leg: f64) -> bool {
        let (dx, dy) = offset(self.reference, root);
        if dx.hypot(dy) < deadband {
            return false;
        }
        self.reference = root;
        let (dx, dy) = offset(self.peak, root);
        let length = dx.hypot(dy);
        let Some((unit_x, unit_y)) = self.direction else {
            if length >= leg {
                self.direction = Some((dx / length, dy / length));
                self.peak = root;
            }
            return false;
        };
        let projection = unit_x * dx + unit_y * dy;
        if projection > 0.0 {
            self.peak = root;
        } else if length >= leg && projection <= -0.5 * length {
            self.reversals += 1;
            self.direction = Some((dx / length, dy / length));
            self.peak = root;
        }
        self.reversals >= 2
    }
}

fn offset(from: Point, to: Point) -> (f64, f64) {
    (
        f64::from(to.x) - f64::from(from.x),
        f64::from(to.y) - f64::from(from.y),
    )
}

// A separation of half the X timestamp range or more is ambiguous or backwards.
fn elapsed(now: u32, then: u32) -> Option<u32> {
    let delta = now.wrapping_sub(then);
    (delta < (1 << 31)).then_some(delta)
}

pub(super) struct PetStroke {
    edge: f64,
    episode: Option<Episode>,
    observed: Option<Point>,
    last_motion: Option<Sample>,
    last_event: Option<u32>,
    outside: bool,
    recognized: bool,
    rejected_at: Option<Instant>,
}

impl PetStroke {
    pub(super) fn new(edge: u32) -> Self {
        Self {
            edge: f64::from(edge),
            episode: None,
            observed: None,
            last_motion: None,
            last_event: None,
            outside: false,
            recognized: false,
            rejected_at: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.episode = None;
        self.observed = None;
        self.last_motion = None;
        self.last_event = None;
        self.outside = false;
        self.recognized = false;
    }

    fn ordered(&mut self, time: u32) -> bool {
        if self
            .last_event
            .is_some_and(|last| elapsed(time, last).is_none())
        {
            self.reset();
            return false;
        }
        self.last_event = Some(time);
        true
    }

    pub(super) fn leave(&mut self, time: u32) {
        if self.ordered(time) {
            self.outside = true;
        }
    }

    fn reenter(&mut self, sample: Sample) {
        if std::mem::take(&mut self.outside)
            && self.last_motion.is_none_or(|last| {
                let (dx, dy) = offset(last.root, sample.root);
                dx.hypot(dy) > self.edge * 0.75
                    || elapsed(sample.time, last.time).is_none_or(|ms| ms > MAX_GAP_MS)
            })
        {
            self.episode = None;
            self.recognized = false;
        }
    }

    pub(super) fn enter(&mut self, root: Point, time: u32) {
        if self.ordered(time) {
            let sample = Sample { root, time };
            self.reenter(sample);
            self.observed = Some(root);
        }
    }

    pub(super) fn motion(
        &mut self,
        root: Point,
        time: u32,
        now: Instant,
        pet_terminal: Option<Instant>,
    ) -> bool {
        if !self.ordered(time) {
            return false;
        }
        let sample = Sample { root, time };
        self.reenter(sample);
        self.observed = Some(root);
        let previous = self.last_motion.replace(sample);
        if previous.is_some_and(|last| elapsed(time, last.time).is_none_or(|ms| ms > MAX_GAP_MS)) {
            self.episode = None;
            self.recognized = false;
        }
        if self.recognized {
            return false;
        }
        if pet_terminal.is_some_and(|at| now < at + PET_COOLDOWN)
            || self
                .rejected_at
                .is_some_and(|at| now < at + REJECT_COOLDOWN)
        {
            self.episode = None;
            return false;
        }
        if self
            .episode
            .as_ref()
            .is_some_and(|episode| elapsed(time, episode.started).is_none_or(|ms| ms > EPISODE_MS))
        {
            self.episode = None;
        }
        let episode = self.episode.get_or_insert_with(|| Episode::new(sample));
        let deadband = (0.01 * self.edge).round().max(3.0);
        let leg = (0.07 * self.edge).round().clamp(18.0, 80.0);
        if episode.advance(root, deadband, leg) {
            self.episode = None;
            self.recognized = true;
            return true;
        }
        false
    }

    pub(super) fn fresh_root(&self) -> Option<Point> {
        self.observed.filter(|_| self.recognized && !self.outside)
    }

    pub(super) fn rejected(&mut self, now: Instant) {
        self.reset();
        self.rejected_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(stroke: &mut PetStroke, points: &[Point], start: u32, now: Instant) -> usize {
        points
            .iter()
            .enumerate()
            .filter(|(n, p)| stroke.motion(**p, start.wrapping_add(*n as u32 * 20), now, None))
            .count()
    }

    #[test]
    fn single_pass_turn_hover_and_jitter_do_not_pet() {
        let now = Instant::now();
        for points in [
            vec![Point::new(0, 0), Point::new(40, 0), Point::new(80, 0)],
            vec![
                Point::new(0, 0),
                Point::new(60, 0),
                Point::new(60, 60),
                Point::new(60, 120),
            ],
            vec![Point::new(50, 50); 50],
            (0..50)
                .map(|n| Point::new(50 + n % 3, 50 - n % 2))
                .collect(),
        ] {
            assert_eq!(samples(&mut PetStroke::new(380), &points, 10, now), 0);
        }
    }

    #[test]
    fn slow_horizontal_and_diagonal_strokes_accumulate_at_both_sizes() {
        let now = Instant::now();
        for (edge, length) in [(380, 34), (1024, 102)] {
            for diagonal in [false, true] {
                let mut stroke = PetStroke::new(edge);
                let mut hits = 0;
                let mut time = u32::MAX - 100;
                for n in (0..=length)
                    .step_by(2)
                    .chain((0..length).rev().step_by(2))
                    .chain((0..=length).step_by(2))
                {
                    hits += usize::from(stroke.motion(
                        Point::new(n, if diagonal { n / 2 } else { 0 }),
                        time,
                        now,
                        None,
                    ));
                    time = time.wrapping_add(8);
                }
                assert_eq!(hits, 1, "edge={edge} diagonal={diagonal}");
            }
        }
    }

    #[test]
    fn crossing_tolerance_expires_and_a_stale_burst_cannot_bridge_x_time() {
        let p = |x| Point::new(x, 0);
        let now = Instant::now();
        for (enter, stale, expected) in
            [(200, false, true), (400, false, false), (200, true, false)]
        {
            let mut stroke = PetStroke::new(380);
            assert_eq!(samples(&mut stroke, &[p(0), p(40)], 100, now), 0);
            stroke.leave(130);
            stroke.enter(p(38), enter);
            if stale {
                assert!(!stroke.motion(p(0), 180, now, None));
            }
            assert!(!stroke.motion(p(0), enter + 20, now, None));
            assert_eq!(stroke.motion(p(40), enter + 40, now, None), expected);
        }
        let mut stroke = PetStroke::new(380);
        for (x, time) in [(0, 10), (40, 40), (0, 500), (40, 1000)] {
            assert!(!stroke.motion(p(x), time, now, None));
        }
        let mut stroke = PetStroke::new(380);
        assert!(!stroke.motion(p(0), 5, now, None));
        assert!(!stroke.motion(p(40), 205, now, None));
        for t in (405..=1605).step_by(200) {
            assert!(!stroke.motion(p(40), t, now, None));
        }
        assert!(!stroke.motion(p(0), 1700, now, None));
        assert!(!stroke.motion(p(40), 1800, now, None));
    }

    #[test]
    fn crossings_never_refresh_the_last_motion_gap() {
        let now = Instant::now();
        let mut stroke = PetStroke::new(380);
        let p = |x| Point::new(x, 0);
        assert_eq!(samples(&mut stroke, &[p(0), p(40)], 100, now), 0);
        stroke.leave(360);
        stroke.enter(p(40), 600);
        assert_eq!(samples(&mut stroke, &[p(0), p(40)], 610, now), 0);
        assert_eq!(samples(&mut stroke, &[p(0), p(40)], 650, now), 1);

        for extra in [0, 1] {
            let mut stroke = PetStroke::new(380);
            let last = u32::MAX - 100;
            assert_eq!(samples(&mut stroke, &[p(0), p(40)], last - 20, now), 0);
            stroke.leave(last.wrapping_add(50));
            stroke.enter(p(40), last.wrapping_add(100));
            stroke.leave(last.wrapping_add(150));
            stroke.enter(p(40), last.wrapping_add(200));
            assert!(!stroke.motion(p(0), last.wrapping_add(250 + extra), now, None));
            assert_eq!(
                stroke.motion(p(40), last.wrapping_add(270 + extra), now, None),
                extra == 0
            );
        }
    }

    #[test]
    fn recognition_is_single_use_with_separate_rejection_and_pet_cooldown() {
        let now = Instant::now();
        let points = [0, 40, 0, 40].map(|x| Point::new(x, 0));
        let mut stroke = PetStroke::new(380);
        assert_eq!(samples(&mut stroke, &points, 0, now), 1);
        assert_eq!(samples(&mut stroke, &points, 80, now), 0);
        stroke.leave(150);
        assert_eq!(stroke.fresh_root(), None);
        stroke.enter(Point::new(41, 0), 190);
        assert_eq!(stroke.fresh_root(), Some(Point::new(41, 0)));
        stroke.leave(200);
        stroke.enter(Point::new(40, 0), 460);
        assert_eq!(stroke.fresh_root(), None);
        stroke.rejected(now);
        assert_eq!(samples(&mut stroke, &points, 480, now), 0);
        assert_eq!(samples(&mut stroke, &points, 600, now + REJECT_COOLDOWN), 1);
        stroke.reset();
        for (n, p) in points.into_iter().enumerate() {
            assert!(!stroke.motion(p, 700 + n as u32 * 20, now + REJECT_COOLDOWN, Some(now)));
        }
        assert_eq!(samples(&mut stroke, &points, 800, now + PET_COOLDOWN), 1);
    }
}

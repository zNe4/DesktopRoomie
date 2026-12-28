//! Deliberate buttonless strokes, measured in root coordinates and X event time.

use std::time::{Duration, Instant};

use crate::geometry::Point;

const MAX_GAP_MS: u32 = 250;
const EPISODE_MS: u32 = 1500;
const PET_COOLDOWN: Duration = Duration::from_millis(1500);
const REJECT_COOLDOWN: Duration = Duration::from_millis(600);
/// A slow stroke may take this long from turn to turn. Provisional, like every
/// value of the slow rule: they await the owner's judgement (`DEC-073`, R4).
const SLOW_LEG_MS: u32 = 3000;
/// The hand may rest on her this long at a turn.
const SLOW_REST_MS: u32 = 800;

/// Movement below this is rest.
pub(super) fn dead_zone(edge: f64) -> f64 {
    (0.01 * edge).round().max(3.0)
}

fn shortest_stroke(edge: f64) -> f64 {
    (0.07 * edge).round().clamp(18.0, 80.0)
}

#[derive(Clone, Copy)]
struct Sample {
    root: Point,
    time: u32,
}

/// Which rule recognized a stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Stroke {
    Fast,
    Slow,
}

/// What a stroke can do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Seek {
    /// Start a Pet. The slow rule runs only where something accepts it.
    Start { slow: bool },
    /// Bring her back while she leaves a sustained Pet.
    Resume,
    /// Nothing: a hand already keeps her going.
    Nothing,
}

/// Slow strokes: each nearly straight back and about as long as the last.
struct SlowEpisode {
    from: Point,
    started: u32,
    reference: Point,
    travelled: u32,
    peak: Point,
    peaked: u32,
    direction: Option<(f64, f64)>,
    previous: Option<f64>,
    turns: u8,
}

enum Slow {
    Going,
    Broken,
    Done,
}

impl SlowEpisode {
    fn new(sample: Sample) -> Self {
        Self {
            from: sample.root,
            started: sample.time,
            reference: sample.root,
            travelled: sample.time,
            peak: sample.root,
            peaked: sample.time,
            direction: None,
            previous: None,
            turns: 0,
        }
    }

    fn advance(
        &mut self,
        Sample { root, time }: Sample,
        deadband: f64,
        leg: f64,
        resume: bool,
    ) -> Slow {
        let since = |then| elapsed(time, then).unwrap_or(u32::MAX);
        let far = |from, to| {
            let (dx, dy) = offset(from, to);
            dx.hypot(dy)
        };
        if since(self.travelled) > SLOW_REST_MS {
            return Slow::Broken;
        }
        if far(self.reference, root) < deadband {
            return Slow::Going;
        }
        (self.reference, self.travelled) = (root, time);
        let Some((ux, uy)) = self.direction else {
            // A first stroke may begin anywhere, so it counts from its far end.
            if far(self.from, root) > far(self.from, self.peak) {
                self.peak = root;
            }
            for start in [self.from, self.peak] {
                let (dx, dy) = offset(start, root);
                let length = dx.hypot(dy);
                if length >= leg {
                    self.direction = Some((dx / length, dy / length));
                    (self.from, self.started) = (start, time);
                    (self.peak, self.peaked) = (root, time);
                    break;
                }
            }
            return Slow::Going;
        };
        let (dx, dy) = offset(self.peak, root);
        let (length, along) = (dx.hypot(dy), ux * dx + uy * dy);
        if along > 0.0 {
            (self.peak, self.peaked) = (root, time);
            // Turn to turn: the way back is not part of the stroke.
            if since(self.started) > SLOW_LEG_MS {
                return Slow::Broken;
            }
        } else if length >= leg {
            // She already knows this hand, so the fast rule's angle is enough.
            if along > if resume { -0.5 } else { -0.8 } * length {
                // Round strokes turn sideways first. Judge them further out.
                return if length < 2.0 * leg {
                    Slow::Going
                } else {
                    Slow::Broken
                };
            }
            let done = far(self.from, self.peak);
            // The first stroke may include the way to where she is petted.
            let alike = self.previous.is_none_or(|p| {
                (0.5..=if self.turns == 1 { 3.0 } else { 2.0 }).contains(&(p / done))
            });
            self.turns = if alike { self.turns + 1 } else { 1 };
            self.previous = Some(done);
            (self.from, self.started) = (self.peak, self.peaked);
            (self.peak, self.peaked) = (root, time);
            self.direction = Some((dx / length, dy / length));
            if self.turns >= if resume { 1 } else { 2 } {
                return Slow::Done;
            }
        }
        Slow::Going
    }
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

pub(super) fn offset(from: Point, to: Point) -> (f64, f64) {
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
    slow: Option<SlowEpisode>,
    observed: Option<Point>,
    last_motion: Option<Sample>,
    last_event: Option<u32>,
    outside: bool,
    recognized: Option<Stroke>,
    /// When the last movement came in, for forgetting it.
    seen: Option<Instant>,
    rejected_at: Option<Instant>,
}

impl PetStroke {
    pub(super) fn new(edge: u32) -> Self {
        Self {
            edge: f64::from(edge),
            episode: None,
            slow: None,
            observed: None,
            last_motion: None,
            last_event: None,
            outside: false,
            recognized: None,
            seen: None,
            rejected_at: None,
        }
    }

    pub(super) fn reset(&mut self) {
        self.episode = None;
        self.slow = None;
        self.seen = None;
        self.observed = None;
        self.last_motion = None;
        self.last_event = None;
        self.outside = false;
        self.recognized = None;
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
            self.slow = None;
            self.recognized = None;
        }
    }

    pub(super) fn enter(&mut self, root: Point, time: u32) {
        if self.ordered(time) {
            let sample = Sample { root, time };
            self.reenter(sample);
            // Only a recognized stroke still needs to know where the hand is.
            self.observed = self.recognized.map(|_| root);
        }
    }

    pub(super) fn motion(
        &mut self,
        root: Point,
        time: u32,
        now: Instant,
        pet_terminal: Option<Instant>,
        seek: Seek,
    ) -> Option<Stroke> {
        if !self.ordered(time) {
            return None;
        }
        self.seen = Some(now);
        let sample = Sample { root, time };
        self.reenter(sample);
        self.observed = Some(root);
        let previous = self.last_motion.replace(sample);
        if previous.is_some_and(|last| elapsed(time, last.time).is_none_or(|ms| ms > MAX_GAP_MS)) {
            self.episode = None;
            // A slow stroke may rest longer; it judges that itself.
            if self.recognized == Some(Stroke::Fast) {
                self.recognized = None;
            }
        }
        if previous.is_some_and(|last| elapsed(time, last.time).is_none_or(|ms| ms > SLOW_REST_MS))
        {
            self.slow = None;
            self.recognized = None;
        }
        if self.recognized.is_some() {
            return None;
        }
        let Seek::Start { slow } = seek else {
            self.episode = None;
            return self.slow(sample, seek == Seek::Resume, true);
        };
        if pet_terminal.is_some_and(|at| now < at + PET_COOLDOWN)
            || self
                .rejected_at
                .is_some_and(|at| now < at + REJECT_COOLDOWN)
        {
            self.episode = None;
            self.slow = None;
            return None;
        }
        if self
            .episode
            .as_ref()
            .is_some_and(|episode| elapsed(time, episode.started).is_none_or(|ms| ms > EPISODE_MS))
        {
            self.episode = None;
        }
        let episode = self.episode.get_or_insert_with(|| Episode::new(sample));
        let (deadband, leg) = (dead_zone(self.edge), shortest_stroke(self.edge));
        if episode.advance(root, deadband, leg) {
            self.episode = None;
            self.slow = None;
            self.recognized = Some(Stroke::Fast);
            return self.recognized;
        }
        self.slow(sample, slow, false)
    }

    fn slow(&mut self, sample: Sample, seeks: bool, resume: bool) -> Option<Stroke> {
        if !seeks {
            self.slow = None;
            return None;
        }
        let (deadband, leg) = (dead_zone(self.edge), shortest_stroke(self.edge));
        let episode = self.slow.get_or_insert_with(|| SlowEpisode::new(sample));
        match episode.advance(sample, deadband, leg, resume) {
            Slow::Going => None,
            Slow::Broken => {
                self.slow = Some(SlowEpisode::new(sample));
                None
            }
            Slow::Done => {
                self.slow = None;
                self.recognized = Some(Stroke::Slow);
                self.recognized
            }
        }
    }

    /// Forget a stroke that led to nothing, even if no further event comes. One
    /// that was recognized and waits for a walk is kept until that settles.
    pub(super) fn expire(&mut self, now: Instant) {
        let limit = if self.outside {
            MAX_GAP_MS
        } else {
            SLOW_REST_MS
        };
        let limit = Duration::from_millis(limit.into());
        let old = |at| now.saturating_duration_since(at) > limit;
        if self.recognized.is_none() && self.seen.is_some_and(old) {
            self.reset();
        }
    }

    #[cfg(test)]
    pub(super) fn remembers(&self) -> bool {
        self.last_motion.is_some()
            || self.observed.is_some()
            || self.episode.is_some()
            || self.slow.is_some()
    }

    pub(super) fn fresh_root(&self) -> Option<Point> {
        self.observed
            .filter(|_| self.recognized.is_some() && !self.outside)
    }

    pub(super) fn edge(&self) -> u32 {
        self.edge as u32
    }

    pub(super) fn recognized(&self) -> Option<Stroke> {
        self.recognized
    }

    pub(super) fn rejected(&mut self, now: Instant) {
        self.reset();
        self.rejected_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    const FAST: Seek = Seek::Start { slow: false };
    use super::*;

    fn samples(stroke: &mut PetStroke, points: &[Point], start: u32, now: Instant) -> usize {
        points
            .iter()
            .enumerate()
            .filter(|(n, p)| {
                stroke
                    .motion(**p, start.wrapping_add(*n as u32 * 20), now, None, FAST)
                    .is_some()
            })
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
                    hits += usize::from(
                        stroke
                            .motion(
                                Point::new(n, if diagonal { n / 2 } else { 0 }),
                                time,
                                now,
                                None,
                                FAST,
                            )
                            .is_some(),
                    );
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
                assert!(!stroke.motion(p(0), 180, now, None, FAST).is_some());
            }
            assert!(!stroke.motion(p(0), enter + 20, now, None, FAST).is_some());
            assert_eq!(
                stroke.motion(p(40), enter + 40, now, None, FAST).is_some(),
                expected
            );
        }
        let mut stroke = PetStroke::new(380);
        for (x, time) in [(0, 10), (40, 40), (0, 500), (40, 1000)] {
            assert!(!stroke.motion(p(x), time, now, None, FAST).is_some());
        }
        let mut stroke = PetStroke::new(380);
        assert!(!stroke.motion(p(0), 5, now, None, FAST).is_some());
        assert!(!stroke.motion(p(40), 205, now, None, FAST).is_some());
        for t in (405..=1605).step_by(200) {
            assert!(!stroke.motion(p(40), t, now, None, FAST).is_some());
        }
        assert!(!stroke.motion(p(0), 1700, now, None, FAST).is_some());
        assert!(!stroke.motion(p(40), 1800, now, None, FAST).is_some());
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
            assert!(!stroke
                .motion(p(0), last.wrapping_add(250 + extra), now, None, FAST)
                .is_some());
            assert_eq!(
                stroke
                    .motion(p(40), last.wrapping_add(270 + extra), now, None, FAST)
                    .is_some(),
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
            assert!(!stroke
                .motion(
                    p,
                    700 + n as u32 * 20,
                    now + REJECT_COOLDOWN,
                    Some(now),
                    FAST
                )
                .is_some());
        }
        assert_eq!(samples(&mut stroke, &points, 800, now + PET_COOLDOWN), 1);
    }
}

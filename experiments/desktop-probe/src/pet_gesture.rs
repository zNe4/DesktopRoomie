//! Deliberate buttonless strokes, measured in root coordinates and X event time.

use std::time::{Duration, Instant};

use crate::geometry::{CanvasPoint, Point};

const MAX_GAP_MS: u32 = 250;
const EPISODE_MS: u32 = 1500;
const PET_COOLDOWN: Duration = Duration::from_millis(1500);
const REJECT_COOLDOWN: Duration = Duration::from_millis(600);
/// A slow stroke may take this long from turn to turn. The owner accepted
/// this and the other values of the slow rule (`DEC-074`).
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

/// The movement in progress on her canvas: its start and its furthest point.
/// It belongs to the slow rule while that runs, else to the fast one, and never
/// decides anything about a stroke. It has no `Debug`, so nothing can print it.
type Leg = Option<[CanvasPoint; 2]>;

/// The hand went further to `on_her`.
fn further(leg: Option<&mut Leg>, on_her: Option<CanvasPoint>) {
    if let (Some(Some([_, furthest])), Some(on_her)) = (leg, on_her) {
        *furthest = on_her;
    }
}

/// It turned at the furthest point and is at `on_her` now.
fn turned(leg: Option<&mut Leg>, on_her: Option<CanvasPoint>) {
    if let (Some(Some([start, furthest])), Some(on_her)) = (leg, on_her) {
        (*start, *furthest) = (*furthest, on_her);
    }
}

/// The middle of the movement that just ended, the place of a stroke. If only
/// one end is known, because the slow rule began anew or the hand came back
/// from outside, it is the middle of the way since.
fn middle([start, furthest]: [CanvasPoint; 2], on_her: CanvasPoint) -> CanvasPoint {
    let end = if start == furthest { on_her } else { furthest };
    start.halfway(end)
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
        on_her: Option<CanvasPoint>,
        mut path: Option<&mut Leg>,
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
                further(path.as_deref_mut(), on_her);
            }
            for (start, turn) in [(self.from, false), (self.peak, true)] {
                let (dx, dy) = offset(start, root);
                let length = dx.hypot(dy);
                if length >= leg {
                    self.direction = Some((dx / length, dy / length));
                    (self.from, self.started) = (start, time);
                    (self.peak, self.peaked) = (root, time);
                    (if turn { turned } else { further })(path, on_her);
                    break;
                }
            }
            return Slow::Going;
        };
        let (dx, dy) = offset(self.peak, root);
        let (length, along) = (dx.hypot(dy), ux * dx + uy * dy);
        if along > 0.0 {
            (self.peak, self.peaked) = (root, time);
            further(path, on_her);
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
            turned(path, on_her);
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

    /// `path` is given only while the slow rule does not run.
    fn advance(
        &mut self,
        root: Point,
        deadband: f64,
        leg: f64,
        on_her: Option<CanvasPoint>,
        path: Option<&mut Leg>,
    ) -> bool {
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
                further(path, on_her);
            }
            return false;
        };
        let projection = unit_x * dx + unit_y * dy;
        if projection > 0.0 {
            self.peak = root;
            further(path, on_her);
        } else if length >= leg && projection <= -0.5 * length {
            self.reversals += 1;
            self.direction = Some((dx / length, dy / length));
            self.peak = root;
            if self.reversals < 2 {
                turned(path, on_her);
            }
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
    leg: Leg,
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
            leg: None,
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
        self.leg = None;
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
            self.leg = None;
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
            self.leg = None;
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

    /// `on_her` is the same place on her canvas, given only if a rule depends on
    /// where she is stroked. Then a stroke comes with the middle of its last
    /// whole movement, and nothing of the way is kept.
    #[allow(clippy::too_many_arguments)] // One event, with its clocks and what it may do.
    pub(super) fn motion(
        &mut self,
        root: Point,
        on_her: Option<CanvasPoint>,
        time: u32,
        now: Instant,
        pet_terminal: Option<Instant>,
        seek: Seek,
    ) -> Option<(Stroke, Option<CanvasPoint>)> {
        let stroke = self.follow(root, on_her, time, now, pet_terminal, seek);
        // Without a movement in progress there is nothing to remember of it.
        let leg = match stroke {
            None if self.episode.is_some() || self.slow.is_some() => return None,
            _ => self.leg.take(),
        };
        stroke.map(|stroke| (stroke, leg.zip(on_her).map(|(leg, at)| middle(leg, at))))
    }

    fn follow(
        &mut self,
        root: Point,
        on_her: Option<CanvasPoint>,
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
            // Coming back is not a new choice, so its place does not matter.
            self.leg = None;
            return self.slow(sample, None, seek == Seek::Resume, true);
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
        let begins = self.episode.is_none();
        let episode = self.episode.get_or_insert_with(|| Episode::new(sample));
        let (deadband, leg) = (dead_zone(self.edge), shortest_stroke(self.edge));
        // The slow rule may begin or stop between two events, with her posture.
        let own = self.slow.is_none();
        if self.leg.is_none() || begins && own {
            self.leg = on_her.map(|at| [at; 2]);
        }
        if episode.advance(root, deadband, leg, on_her, own.then_some(&mut self.leg)) {
            self.episode = None;
            self.slow = None;
            self.recognized = Some(Stroke::Fast);
            return self.recognized;
        }
        self.slow(sample, on_her, slow, false)
    }

    fn slow(
        &mut self,
        sample: Sample,
        on_her: Option<CanvasPoint>,
        seeks: bool,
        resume: bool,
    ) -> Option<Stroke> {
        if !seeks {
            self.slow = None;
            return None;
        }
        let (deadband, leg) = (dead_zone(self.edge), shortest_stroke(self.edge));
        if self.slow.is_none() {
            self.leg = on_her.map(|at| [at; 2]);
        }
        let episode = self.slow.get_or_insert_with(|| SlowEpisode::new(sample));
        match episode.advance(sample, deadband, leg, resume, on_her, Some(&mut self.leg)) {
            Slow::Going => None,
            Slow::Broken => {
                self.slow = Some(SlowEpisode::new(sample));
                self.leg = on_her.map(|at| [at; 2]);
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
            || self.leg.is_some()
    }

    /// How many points on her it holds.
    #[cfg(test)]
    pub(super) fn points(&self) -> usize {
        self.leg.map_or(0, |leg| leg.len())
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
                    .motion(
                        **p,
                        None,
                        start.wrapping_add(*n as u32 * 20),
                        now,
                        None,
                        FAST,
                    )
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
                                None,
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
                assert!(!stroke.motion(p(0), None, 180, now, None, FAST).is_some());
            }
            assert!(!stroke
                .motion(p(0), None, enter + 20, now, None, FAST)
                .is_some());
            assert_eq!(
                stroke
                    .motion(p(40), None, enter + 40, now, None, FAST)
                    .is_some(),
                expected
            );
        }
        let mut stroke = PetStroke::new(380);
        for (x, time) in [(0, 10), (40, 40), (0, 500), (40, 1000)] {
            assert!(!stroke.motion(p(x), None, time, now, None, FAST).is_some());
        }
        let mut stroke = PetStroke::new(380);
        assert!(!stroke.motion(p(0), None, 5, now, None, FAST).is_some());
        assert!(!stroke.motion(p(40), None, 205, now, None, FAST).is_some());
        for t in (405..=1605).step_by(200) {
            assert!(!stroke.motion(p(40), None, t, now, None, FAST).is_some());
        }
        assert!(!stroke.motion(p(0), None, 1700, now, None, FAST).is_some());
        assert!(!stroke.motion(p(40), None, 1800, now, None, FAST).is_some());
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
                .motion(p(0), None, last.wrapping_add(250 + extra), now, None, FAST)
                .is_some());
            assert_eq!(
                stroke
                    .motion(p(40), None, last.wrapping_add(270 + extra), now, None, FAST)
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
                    None,
                    700 + n as u32 * 20,
                    now + REJECT_COOLDOWN,
                    Some(now),
                    FAST
                )
                .is_some());
        }
        assert_eq!(samples(&mut stroke, &points, 800, now + PET_COOLDOWN), 1);
    }

    fn on_her(at: Point) -> CanvasPoint {
        CanvasPoint::new(at.x, at.y)
    }

    /// Moves `s` through `path` at 125 Hz, in points on the desktop and in her
    /// window, until a stroke is recognized: at which event, which, and where.
    fn follow(
        s: &mut PetStroke,
        path: impl Fn(u32) -> (Point, Point),
        events: u32,
        seek: impl Fn(u32) -> Seek,
        now: Instant,
    ) -> Option<(u32, Stroke, Point)> {
        for k in 0..events {
            let ((root, window), at) = (path(k), now + Duration::from_millis(8 * u64::from(k)));
            let found = s.motion(root, Some(on_her(window)), 8 * k, at, None, seek(k));
            // One pair while a movement is in progress, and nothing otherwise.
            let going = s.episode.is_some() || s.slow.is_some();
            assert_eq!(s.points(), if going { 2 } else { 0 }, "event {k}");
            if let Some((stroke, place)) = found {
                assert!(!going);
                return Some((k, stroke, place.expect("a place").point()));
            }
        }
        None
    }

    const SLOW: Seek = Seek::Start { slow: true };

    #[test]
    fn a_stroke_comes_with_the_exact_middle_of_its_last_whole_movement() {
        let now = Instant::now();
        // The last whole movement goes from 41 to 0. The window is elsewhere.
        for (shift, middle) in [
            ((0, 0), (20, 0)),
            ((-31, -3), (-11, -3)),
            ((7, -9), (27, -9)),
            // As far as a coordinate goes.
            ((i32::MAX - 41, 0), (i32::MAX - 21, 0)),
        ] {
            let mut s = PetStroke::new(380);
            for (k, x) in [0, 41, 0, 41].into_iter().enumerate() {
                let window = Point::new(x + shift.0, shift.1);
                let (root, time) = (Point::new(x, 0), 20 * k as u32);
                let found = s.motion(root, Some(on_her(window)), time, now, None, FAST);
                let found = found.map(|(stroke, place)| (stroke, place.map(CanvasPoint::point)));
                let place = Point::new(middle.0, middle.1);
                assert_eq!(found, (k == 3).then_some((Stroke::Fast, Some(place))));
            }
        }
        // Only a rule by place makes it remember any of this.
        let mut s = PetStroke::new(380);
        for (k, x) in [0, 41, 0, 41].into_iter().enumerate() {
            let found = s.motion(Point::new(x, 0), None, 20 * k as u32, now, None, SLOW);
            assert!(found == (k == 3).then_some((Stroke::Fast, None)));
            assert_eq!(s.points(), 0);
        }
    }

    #[test]
    fn a_moving_window_changes_the_place_and_never_the_stroke() {
        let now = Instant::now();
        let turn = std::f64::consts::TAU;
        for seek in [FAST, SLOW] {
            // The hand rests while she passes under it.
            let rest = |k: u32| (Point::new(300, 200), Point::new(300 - k as i32, 200));
            assert_eq!(
                follow(&mut PetStroke::new(380), rest, 600, |_| seek, now),
                None
            );
            // It strokes a part of her that goes with the window.
            for speed in [0.0, 60.0, -60.0] {
                let path = |k: u32| {
                    let t = f64::from(k) * 0.008;
                    let x = (120.0 + 30.0 * (t / 0.5 * turn).sin()).round() as i32;
                    let origin = (speed * t).round() as i32;
                    (Point::new(x + origin, 90), Point::new(x, 90))
                };
                let (_, _, place) =
                    follow(&mut PetStroke::new(380), path, 400, |_| seek, now).unwrap();
                assert!((place.x - 120).abs() <= 3 && place.y == 90, "{speed}");
            }
        }
    }

    #[test]
    fn round_fast_strokes_have_a_place_while_the_slow_rule_runs() {
        let now = Instant::now();
        let (mut fast, mut anew) = (0, 0);
        // Ovals from flat to round, both ways around, from every side.
        for (seconds, high) in [(0.4, 0.2), (0.5, 0.5), (0.6, 0.8), (0.7, 1.0), (0.9, 1.0)] {
            for around in [1.0, -1.0] {
                for start in 0..12 {
                    let path = |k: u32| {
                        let turn = f64::from(k) * 0.008 / seconds + f64::from(start) / 12.0;
                        let a = around * turn * std::f64::consts::TAU;
                        let x = (200.0 + 34.0 * a.cos()).round() as i32;
                        let y = (100.0 + 34.0 * high * a.sin()).round() as i32;
                        (Point::new(x + 500, y + 300), Point::new(x, y))
                    };
                    let mut s = PetStroke::new(380);
                    // Step by step, to see the slow rule begin anew.
                    for k in 0..400 {
                        let before = s.leg;
                        let ((root, window), at) =
                            (path(k), now + Duration::from_millis(8 * u64::from(k)));
                        let found = s.motion(root, Some(on_her(window)), 8 * k, at, None, SLOW);
                        let single = |leg: Leg| leg.is_some_and(|[a, b]| a == b);
                        anew += u32::from(k > 0 && !single(before) && single(s.leg));
                        if let Some((stroke, place)) = found {
                            fast += u32::from(stroke == Stroke::Fast);
                            // Always inside the oval, never at a place not stroked.
                            let (dx, dy) = offset(Point::new(200, 100), place.unwrap().point());
                            assert!((dx / 35.0).hypot(dy / (34.0 * high + 1.0)) <= 1.0);
                            break;
                        }
                    }
                }
            }
        }
        assert!(fast >= 40 && anew >= 20, "{fast} fast, {anew} begun anew");
    }

    #[test]
    fn the_slow_rule_may_begin_or_stop_in_the_middle_of_a_stroke() {
        let now = Instant::now();
        let path = |k: u32| {
            let a = f64::from(k) * 0.008 / 0.5 * std::f64::consts::TAU;
            let x = (120.0 + 30.0 * a.sin()).round() as i32;
            (Point::new(x + 40, 90), Point::new(x, 90))
        };
        for at in 0..130 {
            for first in [true, false] {
                let seek = |k| Seek::Start {
                    slow: (k < at) == first,
                };
                let mut s = PetStroke::new(380);
                let (_, stroke, place) = follow(&mut s, path, 200, seek, now).unwrap();
                assert_eq!(stroke, Stroke::Fast);
                assert!((place.x - 120).abs() <= 30, "{at} {first}: {}", place.x);
            }
            // And with every event.
            let seek = |k: u32| Seek::Start {
                slow: k.is_multiple_of(at + 1),
            };
            follow(&mut PetStroke::new(380), path, 200, seek, now).unwrap();
        }
    }

    #[test]
    fn every_end_of_a_movement_erases_its_points() {
        type End = fn(&mut PetStroke, Instant);
        fn on(s: &mut PetStroke, x: i32, time: u32, now: Instant, seek: Seek) {
            let at = Point::new(x, 50);
            let found = s.motion(at, Some(on_her(at)), time, now, Some(now), seek);
            assert!(found.is_none());
        }
        let later = |ms| Duration::from_millis(ms);
        let ends: [(&str, End); 9] = [
            ("reset", |s, _| s.reset()),
            ("refused", |s, now| s.rejected(now)),
            ("left her", |s, _| s.leave(1050)),
            ("time ran backwards", |s, _| s.leave(900)),
            ("rested too long", |s, now| {
                s.expire(now + Duration::from_millis(801))
            }),
            ("she is petted", |s, now| {
                on(s, 80, 1050, now, Seek::Nothing)
            }),
            ("she leaves a Pet", |s, now| {
                on(s, 80, 1050, now, Seek::Resume)
            }),
            ("a Pet just ended", |s, now| on(s, 80, 1050, now, SLOW)),
            ("recognized", |s, now| {
                let p = |x| Point::new(x, 50);
                let found = s.motion(p(50), Some(on_her(p(50))), 1050, now, None, SLOW);
                assert!(found.is_none());
                let found = s.motion(p(90), Some(on_her(p(90))), 1100, now, None, SLOW);
                assert!(found == Some((Stroke::Fast, Some(on_her(p(70))))));
            }),
        ];
        for (name, end) in ends {
            let (mut s, now) = (PetStroke::new(380), Instant::now());
            for (k, x) in [50, 90].into_iter().enumerate() {
                let at = Point::new(x, 50);
                s.motion(at, Some(on_her(at)), 1000 + 20 * k as u32, now, None, SLOW);
            }
            s.expire(now + later(800));
            assert_eq!(s.points(), 2, "{name}");
            end(&mut s, now);
            assert_eq!(s.points(), 0, "{name}");
        }
        // Outside her for a moment, the stroke goes on. Its place is the middle
        // of the way since she was entered again, so always on her.
        let (mut s, now) = (PetStroke::new(380), Instant::now());
        let p = |x| Point::new(x, 50);
        let go = |s: &mut PetStroke, x, t| {
            s.motion(p(x), Some(on_her(p(x))), t, now, None, SLOW)
                .map(|(stroke, place)| (stroke, place.map(CanvasPoint::point)))
        };
        assert_eq!((go(&mut s, 60, 0), go(&mut s, 100, 40)), (None, None));
        assert_eq!(go(&mut s, 60, 80), None);
        s.leave(100);
        assert_eq!(s.points(), 0);
        s.enter(p(56), 180);
        assert_eq!((s.points(), go(&mut s, 58, 200)), (0, None));
        assert_eq!(go(&mut s, 98, 240), Some((Stroke::Fast, Some(p(78)))));
    }
}

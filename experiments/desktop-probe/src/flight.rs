//! Release estimator, launch speed curve and exact ballistic trajectory.
//!
//! Pure values. The host supplies event stamps, bounds, gravity and elapsed
//! time, and owns every clock, native request, confirmation and save.
use std::collections::VecDeque;
use std::time::Duration;

use crate::geometry::{Point, Size, ValidOriginBounds as Bounds};
use crate::held::{ease, RETURN};

/// Speed the launch curve approaches, in root px/s.
const CURVE: f64 = 3000.0;

/// The curve constant. Only the opt-in tuning build reads the environment.
pub(crate) fn curve() -> f64 {
    #[cfg(feature = "flight-tuning")]
    if let Some(tuned) = std::env::var("DESKTOPROOMIE_FLIGHT_CURVE")
        .ok()
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| (500..=20_000).contains(value))
    {
        return tuned.into();
    }
    CURVE
}

// The frozen DEC-039 estimator. Integer arithmetic only: changing a value or a
// rule here ends its adoption.
const WINDOW: u32 = 80;
const FAR: i64 = 96;
const RECENT: u32 = 30;
const NEAR: i64 = 8;
const MIN_STAMPS: usize = 3;

#[derive(Clone, Copy, Debug)]
struct Sample {
    time: u32,
    x: i64,
    y: i64,
}

impl Sample {
    fn new(time: u32, at: Point) -> Self {
        Self {
            time,
            x: at.x.into(),
            y: at.y.into(),
        }
    }

    /// Wraparound-safe X server milliseconds from this sample to `time`.
    fn age(self, time: u32) -> u32 {
        time.wrapping_sub(self.time)
    }
}

/// One left gesture, from its accepted press to its release. Holds at most one
/// point per millisecond of the window, besides the press and one older point.
#[derive(Clone, Debug)]
pub(crate) struct Gesture {
    samples: VecDeque<Sample>,
    press_kept: bool,
    spoiled: bool,
    root: Size,
}

impl Gesture {
    pub(crate) fn press(time: u32, at: Point, root: Size) -> Self {
        Self {
            samples: VecDeque::from([Sample::new(time, at)]),
            press_kept: true,
            spoiled: false,
            root,
        }
    }

    /// Some motion was not accepted, so the release is an ordinary placement.
    pub(crate) fn spoil(&mut self) {
        self.spoiled = true;
    }

    pub(crate) fn motion(&mut self, time: u32, at: Point) {
        let next = Sample::new(time, at);
        let last = self.samples.len() - 1;
        let age = self.samples[last].age(time);
        if age >> 31 != 0 {
            self.spoiled = true;
            return;
        }
        if age == 0 && !(self.press_kept && last == 0) {
            self.samples[last] = next;
        } else {
            self.samples.push_back(next);
        }
        // Keep one point at or before the window.
        while self.samples.len() > 1 && self.samples[1].age(time) >= WINDOW {
            self.samples.pop_front();
            self.press_kept = false;
        }
    }

    /// Root displacement over the last 80 ms, or `None` for a placement.
    pub(crate) fn release(mut self, time: u32, at: Point) -> Option<[i32; 2]> {
        // Motions only: the press never counts as a stamp.
        let inside: Vec<_> = (self.samples.iter().copied())
            .skip(usize::from(self.press_kept))
            .filter(|sample| sample.age(time) <= WINDOW)
            .collect();
        self.motion(time, at);
        let end = Sample::new(time, at);
        let (right, bottom) = (
            i64::from(self.root.width) - 1,
            i64::from(self.root.height) - 1,
        );
        // The desktop edge clips the pointer and hides its real speed.
        let clipped = |s: &Sample| s.x == 0 || s.x == right || s.y == 0 || s.y == bottom;
        if self.spoiled || inside.len() < MIN_STAMPS || inside.iter().chain([&end]).any(clipped) {
            return None;
        }
        let held = |age: u32| {
            (self.samples.iter().rev())
                .find(|sample| sample.age(time) >= age)
                .unwrap_or(&self.samples[0])
        };
        let (far, near) = (held(WINDOW), held(RECENT));
        let (dx, dy) = (end.x - far.x, end.y - far.y);
        let length = i128::from(dx * dx + dy * dy);
        let progress = i128::from((end.x - near.x) * dx + (end.y - near.y) * dy);
        if length < i128::from(FAR * FAR)
            || progress <= 0
            || progress * progress < i128::from(NEAR * NEAR) * length
        {
            return None;
        }
        Some([dx.try_into().ok()?, dy.try_into().ok()?])
    }
}

/// Scale only the length of the measured velocity by `v·C/(v+C)`: the
/// direction is untouched and a faster throw is always faster.
fn launch_velocity([dx, dy]: [i32; 2], curve: f64) -> [f64; 2] {
    let window = f64::from(WINDOW) / 1000.0;
    let velocity = [f64::from(dx) / window, f64::from(dy) / window];
    let factor = curve / (velocity[0].hypot(velocity[1]) + curve);
    velocity.map(|v| v * factor)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Contact {
    Floor,
    Wall,
    Ceiling,
}

/// The exact parabola of the current segment inside `bounds`. Each contact
/// happens at most once, so a path has at most three and always lands.
#[derive(Clone, Copy, Debug)]
struct Trajectory {
    bounds: Bounds,
    gravity: f64,
    from: [f64; 2],
    velocity: [f64; 2],
    since: f64,
    landed: bool,
    contacts: [Option<(Contact, f64)>; 3],
}

impl Trajectory {
    fn new(from: Point, velocity: [f64; 2], gravity: u32, bounds: Bounds) -> Self {
        let mut path = Self {
            bounds,
            gravity: gravity.into(),
            from: [from.x.into(), from.y.into()],
            velocity,
            since: 0.0,
            landed: false,
            contacts: [None; 3],
        };
        path.resolve(0.0);
        path
    }

    /// Seconds from the segment start to its next contact. A tie resolves the
    /// floor first, then the wall.
    fn next_contact(&self) -> (f64, Contact) {
        let ([x, y], [vx, vy], g) = (self.from, self.velocity, self.gravity);
        let b = self.bounds;
        let drop = (f64::from(b.max_y) - y).max(0.0);
        let mut next = (
            (-vy + (vy * vy + 2.0 * g * drop).sqrt()) / g,
            Contact::Floor,
        );
        if vx != 0.0 {
            let wall = f64::from(if vx > 0.0 { b.max_x } else { b.min_x });
            let after = (wall - x) / vx;
            if after < next.0 {
                next = (after, Contact::Wall);
            }
        }
        if vy < 0.0 {
            let rise = y - f64::from(b.min_y);
            let left = vy * vy - 2.0 * g * rise;
            if left >= 0.0 {
                let after = 2.0 * rise / (-vy + left.sqrt());
                if after < next.0 {
                    next = (after, Contact::Ceiling);
                }
            }
        }
        next
    }

    /// Resolve every contact up to `time`, however long the interval was.
    fn resolve(&mut self, time: f64) {
        while !self.landed {
            let (after, contact) = self.next_contact();
            if self.since + after > time {
                return;
            }
            let [x, y] = self.position(self.since + after);
            let [vx, vy] = [self.velocity[0], self.velocity[1] + self.gravity * after];
            self.since += after;
            let b = self.bounds;
            match contact {
                Contact::Wall => {
                    let wall = if vx > 0.0 { b.max_x } else { b.min_x };
                    self.from = [wall.into(), y.clamp(b.min_y.into(), b.max_y.into())];
                    self.velocity = [0.0, vy];
                }
                Contact::Ceiling => {
                    self.from = [x, b.min_y.into()];
                    self.velocity = [vx, 0.0];
                }
                Contact::Floor => {
                    self.from = [x, b.max_y.into()];
                    self.velocity = [0.0; 2];
                    self.landed = true;
                }
            }
            if let Some(slot) = self.contacts.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some((contact, self.since));
            }
        }
    }

    fn position(&self, time: f64) -> [f64; 2] {
        if self.landed {
            return self.from;
        }
        let t = time - self.since;
        [
            self.from[0] + self.velocity[0] * t,
            self.from[1] + self.velocity[1] * t + 0.5 * self.gravity * t * t,
        ]
    }

    fn at(&mut self, time: f64) -> [f64; 2] {
        self.resolve(time);
        let ([x, y], b) = (self.position(time), self.bounds);
        [
            x.clamp(b.min_x.into(), b.max_x.into()),
            y.clamp(b.min_y.into(), b.max_y.into()),
        ]
    }

    /// Whether the path ever leaves its starting pixel. Horizontal motion never
    /// turns back, so only the apex and the landing place matter.
    fn moves(mut self, start: Point) -> bool {
        let rising = self.velocity[1].min(0.0);
        let apex = self.from[1] - rising * rising / (2.0 * self.gravity);
        let apex = apex.max(self.bounds.min_y.into());
        let landing = pixel(self.at(f64::INFINITY));
        landing != start || pixel([start.x.into(), apex]) != start
    }
}

fn pixel(at: [f64; 2]) -> Point {
    let [x, y] = at.map(|v| (v + 0.5).floor() as i32);
    Point::new(x, y)
}

/// One position of a flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Step {
    pub target: Point,
    /// The release offset has ended, so `target` is a valid placement.
    pub clear: bool,
    pub landed: bool,
}

/// A thrown body: its trajectory from the nearest valid point, plus the
/// shrinking offset of a release out of bounds. Time starts at the confirmed
/// release position and is always the real elapsed time.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Flight {
    path: Trajectory,
    offset: [f64; 2],
    /// Measured displacement and the velocity it launches with. Neither is
    /// changed by position or contacts.
    pub displacement: [i32; 2],
    pub launch: [f64; 2],
}

impl Flight {
    /// The flight of an allowed throw, unless it would never move her.
    pub(crate) fn launch(
        release: Point,
        displacement: [i32; 2],
        curve: f64,
        gravity: u32,
        bounds: Bounds,
    ) -> Option<Self> {
        let start = bounds.clamp(release);
        let launch = launch_velocity(displacement, curve);
        let path = Trajectory::new(start, launch, gravity, bounds);
        path.moves(start).then_some(Self {
            path,
            offset: [
                f64::from(release.x) - f64::from(start.x),
                f64::from(release.y) - f64::from(start.y),
            ],
            displacement,
            launch,
        })
    }

    pub(crate) fn starts_outside(&self) -> bool {
        self.offset != [0.0; 2]
    }

    /// Velocity after any contact at the start itself.
    #[cfg(test)]
    fn first_velocity(&self) -> [f64; 2] {
        self.path.velocity
    }

    pub(crate) fn contacts(&self) -> impl Iterator<Item = (Contact, f64)> + '_ {
        self.path.contacts.iter().flatten().copied()
    }

    /// First instant at which the flight is complete.
    pub(crate) fn duration(&self) -> Duration {
        let mut path = self.path;
        path.resolve(f64::INFINITY);
        // Round up, so that reaching this instant always includes the landing.
        let landing = Duration::from_secs_f64(path.since) + Duration::from_nanos(1);
        if self.starts_outside() {
            landing.max(RETURN)
        } else {
            landing
        }
    }

    /// `elapsed` must not decrease between calls.
    pub(crate) fn at(&mut self, elapsed: Duration) -> Step {
        let clear = !self.starts_outside() || elapsed >= RETURN;
        let mut at = self.path.at(elapsed.as_secs_f64());
        if !clear {
            let left = 1.0 - ease(elapsed);
            at = [at[0] + self.offset[0] * left, at[1] + self.offset[1] * left];
        }
        Step {
            target: pixel(at),
            clear,
            landed: clear && self.path.landed,
        }
    }
}

#[cfg(test)]
#[path = "probe_tests/flight_tests.rs"]
mod tests;

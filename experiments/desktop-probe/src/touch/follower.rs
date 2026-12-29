//! One part's own time: a damped follower of a bounded signal, optionally behind
//! a heavier one. It holds where it is and how fast, and nothing of the past.
use super::TouchDynamics;
use crate::held::decay;

/// A lagging follower is divided into steps this short, and at most this many.
const LAG_STEP_HZ: f64 = 240.0;
const LAG_STEPS: f64 = 64.0;

/// One axis: the trailing follower, which only a lag uses, then the spring. Each
/// is its place and its rate per second.
#[derive(Clone, Copy, Default)]
pub(super) struct Follower([[f64; 2]; 2]);

impl Follower {
    /// At rest at `v`.
    pub(super) fn at(v: f64) -> Self {
        Self([[v, 0.0]; 2])
    }

    /// Not yet limited: a loose spring swings past what it follows.
    pub(super) fn place(self) -> f64 {
        self.0[1][0]
    }

    /// The signal went from `from` to `to` in a straight line within `h`
    /// seconds. Without time nothing moves.
    pub(super) fn follow(&mut self, d: TouchDynamics, from: f64, to: f64, h: f64) {
        if h.is_nan() || h <= 0.0 {
            return;
        }
        let spring = [f64::from(d.millihertz) / 1e3, f64::from(d.damping) / 1e3];
        if d.lag_ms == 0 {
            self.0[1] = toward(self.0[1], [from, to], h, spring);
            return;
        }
        // Critically damped, so it never turns the wrong way, and this far
        // behind a slow movement.
        let trailing = [1e3 / (std::f64::consts::PI * f64::from(d.lag_ms)), 1.0];
        // What it hands on is a curve, taken as straight within each step.
        let steps = (h * LAG_STEP_HZ).ceil().clamp(1.0, LAG_STEPS) as u32;
        let h = h / f64::from(steps);
        let at = |k: u32| from + (to - from) * f64::from(k) / f64::from(steps);
        for k in 0..steps {
            let last = self.0[0][0];
            self.0[0] = toward(self.0[0], [at(k), at(k + 1)], h, trailing);
            self.0[1] = toward(self.0[1], [last, self.0[0][0]], h, spring);
        }
    }
}

/// The exact step of a spring that is damped against her body. A carried part is
/// damped against the hand instead, and would swing past its goal at any damping.
/// `h` is above zero.
fn toward([x, v]: [f64; 2], [from, to]: [f64; 2], h: f64, [hz, damping]: [f64; 2]) -> [f64; 2] {
    let slope = (to - from) / h;
    let behind = damping / (std::f64::consts::PI * hz) * slope;
    let [z, r] = decay([x - from + behind, v - slope], h, [hz, damping]);
    [to - behind + z, slope + r]
}

/// Softly limited to the unit disk, and nearly unchanged inside 0.7 of it.
pub(super) fn contain(v: [f64; 2]) -> [f64; 2] {
    let depth = (1.0 + v[0].hypot(v[1]).powi(4)).powf(0.25);
    v.map(|v| v / depth)
}

#[cfg(test)]
mod tests {
    use super::super::TouchInput;
    use super::*;

    fn spring(millihertz: u16, damping: u16, lag_ms: u16) -> TouchDynamics {
        TouchDynamics {
            input: TouchInput::Motion,
            millihertz,
            damping,
            lag_ms,
        }
    }
    const HERTZ: [u16; 3] = [500, 2000, 6000];
    const DAMPING: [u16; 3] = [250, 600, 1000];
    const LAGS: [u16; 3] = [0, 50, 300];
    fn all() -> impl Iterator<Item = TouchDynamics> {
        HERTZ.into_iter().flat_map(|hz| {
            DAMPING
                .into_iter()
                .flat_map(move |z| LAGS.into_iter().map(move |lag| spring(hz, z, lag)))
        })
    }

    /// `C2-R-F01`: 0/0 once would be NaN for the rest of the contact.
    #[test]
    fn without_time_nothing_moves() {
        for d in all() {
            let mut f = Follower::at(0.3);
            f.follow(d, 0.3, -0.8, 0.02);
            let before = f.0;
            for h in [0.0, -0.0, -1.0, f64::NAN] {
                f.follow(d, -0.8, -0.8, h);
                f.follow(d, -0.8, 0.9, h);
                assert_eq!(f.0, before, "{d:?} {h}");
            }
            f.follow(d, -0.8, 0.9, 0.02);
            assert!(f.0 != before && f.0.iter().flatten().all(|v| v.is_finite()));
        }
    }

    /// The worst bounded hand turns exactly as the spring swings.
    #[test]
    fn no_rhythm_pushes_a_part_past_its_range() {
        let mut loosest = 0.0_f64;
        for d in all() {
            let z = f64::from(d.damping) / 1e3;
            let swing = f64::from(d.millihertz) / 1e3 * (1.0 - z * z).sqrt().max(0.1);
            let (mut f, mut last) = (Follower::default(), 0.0);
            for k in 1..40_000 {
                let half_turns = f64::from(k) / 1200.0 * swing * 2.0;
                let to = if (half_turns as u64).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
                f.follow(d, last, to, 1.0 / 1200.0);
                last = to;
                loosest = loosest.max(f.place().abs());
                assert!(f.place().is_finite());
                // Both axes at once are the furthest a disk is left.
                let shown = contain([f.place(); 2]);
                assert!(shown[0].hypot(shown[1]) < 1.0, "{d:?}");
            }
        }
        assert!((2.4..2.7).contains(&loosest), "{loosest}");
    }

    #[test]
    fn frames_of_any_length_stay_finite_and_settle() {
        for d in all() {
            let mut f = Follower::at(0.9);
            let mut last = 0.9;
            for h in [1e-9, 1e-6, 1e-3, 0.1, 5.0, 3600.0, 1e-9, 1e6] {
                f.follow(d, last, -last, h);
                last = -last;
                assert!(f.0.iter().flatten().all(|v| v.is_finite()), "{d:?} {h}");
                assert!(f.place().abs() < 3.0, "{d:?} {h}: {}", f.place());
            }
            f.follow(d, last, last, 60.0);
            assert!((f.place() - last).abs() < 1e-9 && f.0[1][1].abs() < 1e-9);
        }
    }

    /// The step is exact, so how a straight movement is divided does not matter,
    /// and a lag, whose steps are not, hardly does.
    #[test]
    fn divided_time_gives_the_same() {
        for d in all() {
            let run = |parts: u32| {
                let mut f = Follower::at(-0.2);
                let at = |k: u32| -0.2 + 0.9 * f64::from(k) / f64::from(parts);
                for k in 0..parts {
                    f.follow(d, at(k), at(k + 1), 0.25 / f64::from(parts));
                }
                f.place()
            };
            let most = if d.lag_ms == 0 { 1e-9 } else { 2e-3 };
            let (once, often) = (run(1), run(600));
            assert!((once - often).abs() < most, "{d:?}: {once} {often}");
        }
    }

    /// A lag is inertia: `lag_ms` behind a slow movement, and never the wrong way.
    #[test]
    fn a_lag_trails_and_never_starts_backwards() {
        for lag in [20, 90, 300] {
            let (mut plain, mut lagging) = (Follower::default(), Follower::default());
            let (d, late) = (spring(2500, 1000, 0), spring(2500, 1000, lag));
            // A steady movement of 0.1 per second.
            for k in 0..960 {
                let [from, to] = [k, k + 1].map(|k| f64::from(k) / 2400.0);
                plain.follow(d, from, to, 1.0 / 240.0);
                lagging.follow(late, from, to, 1.0 / 240.0);
                assert!(lagging.place() >= 0.0 && lagging.place() <= plain.place());
            }
            let behind = (plain.place() - lagging.place()) / 0.1 * 1e3;
            assert!((behind - f64::from(lag)).abs() < 1.0, "{lag}: {behind}");
            // Critically damped, a jump is never overshot either.
            let mut f = Follower::default();
            f.follow(late, 0.0, 1.0, 1e-6);
            for _ in 0..2000 {
                f.follow(late, 1.0, 1.0, 1.0 / 240.0);
                assert!((-1e-12..=1.0 + 1e-9).contains(&f.place()));
            }
        }
    }

    #[test]
    fn the_limit_leaves_small_answers_alone() {
        for (r, least) in [(0.1, 0.9999), (0.5, 0.98), (0.7, 0.94), (1.0, 0.84)] {
            let shown = contain([0.0, -r])[1];
            assert!(-shown / r > least && -shown < r, "{r}: {shown}");
        }
        // Softly: no edge at the rim, where a part would stop dead.
        let near = [0.9, 1.0, 1.1, 1.2].map(|r| contain([r, 0.0])[0]);
        let gains = [0, 1, 2].map(|k| (near[k + 1] - near[k]) / 0.1);
        assert!(gains[2] > 0.1 && gains.windows(2).all(|w| w[0] > w[1] && w[0] - w[1] < 0.25));
        assert_eq!(contain([0.0; 2]), [0.0; 2]);
    }
}

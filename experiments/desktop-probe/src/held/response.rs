//! Fixed-size, positive-pose driven follower. No input-event integration.
use super::*;
/// A damped follower of the carried hand along one axis.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    /// 0.5 to 6.
    pub hz: f64,
    /// 0.25 to 1, which is critical.
    pub damping: f64,
    /// Follows y instead of x.
    pub vertical: bool,
}
/// Secondary motion of one Held frame, in integers so that equal frames are
/// equal. The presenter decides what each spring moves, and by how much.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Response {
    /// Strength of all samples, in millionths. Zero means no secondary motion.
    pub envelope: u32,
    /// For each declared spring, its offset from the hand and its own velocity
    /// per second, in millionths of the canvas width, or of its height for a
    /// vertical spring. y points down. x is reversed when facing right, so a
    /// rig authored facing left needs no case of its own. Undeclared: zero.
    pub samples: [[i64; 2]; 8],
}
#[derive(Default, Clone, Copy)]
struct Snapshot {
    // Keep absolute velocity. Subtracting the new slope is the relative
    // rate jump r += previous_slope - slope, without cancellation at regrab.
    state: [[f64; 2]; 8],
    point: Option<Point>,
    time: Option<Duration>,
    active: Duration,
    response: Response,
}
#[derive(Default)]
pub(crate) struct Motion {
    committed: Snapshot,
    pending: Option<Snapshot>,
}
fn step([z, v]: [f64; 2], u: f64, h: f64, s: Spring) -> [f64; 2] {
    let [z, r] = decay([z, v - u], h, [s.hz, s.damping]);
    [z, r + u]
}
/// A damped oscillation left to itself for `h` seconds: distance and rate. It is
/// exact, so it is stable for any `h`. All that carrying and petting share.
pub(crate) fn decay([z, r]: [f64; 2], h: f64, [hz, damping]: [f64; 2]) -> [f64; 2] {
    let w = std::f64::consts::TAU * hz;
    let b = w * damping;
    let d = w * (1. - damping * damping).sqrt();
    let x = d * h;
    let e = (-b * h).exp();
    if e == 0. {
        // Minus zero, which changes no rate that is added to it.
        return [0., -0.];
    }
    let c = x.cos();
    let a = if x.abs() < 1e-5 {
        h * (1. - x * x / 6.)
    } else {
        x.sin() / d
    };
    [
        e * (z * c + (r + b * z) * a),
        e * (r * c - (b * r + w * w * z) * a),
    ]
}
fn fixed(x: f64) -> Option<i64> {
    let v = (x * 1e6).round();
    (v >= i64::MIN as f64 && v < -(i64::MIN as f64)).then_some(v as i64)
}
impl Motion {
    pub(crate) fn restart(&mut self) {
        self.pending = None;
        self.committed.point = None;
        self.committed.time = None;
    }
    pub(crate) fn commit(&mut self, time: Duration) {
        if let Some(next) = self.pending.take().filter(|s| s.time == Some(time)) {
            self.committed = next;
        }
    }
    pub(super) fn stage(&mut self, t: Duration, input: Input) -> Result<Response, HostError> {
        if let Some(s) = self.pending.filter(|s| s.time == Some(t)) {
            return Ok(s.response);
        }
        let mut next = self.committed;
        let mut delta = [0.; 2];
        let mut h = 0.;
        if let Some(prev) = next.time {
            if t < prev {
                return Err("Held pose time regressed".into());
            }
            if t == prev {
                return Ok(next.response);
            }
            h = input
                .active
                .checked_sub(next.active)
                .ok_or("Held sample time regressed")?
                .as_secs_f64();
            if h == 0. {
                return Ok(next.response);
            }
        }
        if let Some(d) = input.drag {
            if let Some(p) = next.point {
                let current = d.continuous(true);
                let previous = Drag { pointer: p, ..d }.continuous(true);
                delta = [
                    (current[0] - previous[0]) / f64::from(input.size.width),
                    (current[1] - previous[1]) / f64::from(input.size.height),
                ];
                if input.right {
                    delta[0] = -delta[0];
                }
            }
            next.point = Some(d.pointer);
        }
        next.time = Some(t);
        next.active = input.active;
        next.response.envelope = if input.enabled { input.strength } else { 0 };
        for (i, s) in input.springs.into_iter().enumerate() {
            let Some(s) = s else { continue };
            let pair = &mut next.state[i];
            if !input.enabled {
                *pair = [0.; 2]
            } else if input.drag.is_some() && h > 0. {
                *pair = step(*pair, delta[usize::from(s.vertical)] / h, h, s);
            }
            next.response.samples[i] = match pair.map(fixed) {
                [Some(z), Some(v)] => [z, v],
                _ => {
                    loud!(Err, "[Held] reset unrepresentable spring {i}");
                    *pair = [0.; 2];
                    [0; 2]
                }
            };
        }
        self.pending = Some(next);
        Ok(next.response)
    }
}
pub(super) struct Input {
    pub active: Duration,
    pub drag: Option<Drag>,
    pub size: Size,
    pub right: bool,
    pub enabled: bool,
    pub strength: u32,
    pub springs: [Option<Spring>; 8],
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The step as it was before petting shared its kernel.
    #[test]
    fn sharing_the_kernel_changes_no_bit_of_a_carried_part() {
        fn before([z, v]: [f64; 2], u: f64, h: f64, s: Spring) -> [f64; 2] {
            let w = std::f64::consts::TAU * s.hz;
            let b = w * s.damping;
            let d = w * (1. - s.damping * s.damping).sqrt();
            let x = d * h;
            let e = (-b * h).exp();
            if e == 0. {
                return [0., u];
            }
            let c = x.cos();
            let a = if x.abs() < 1e-5 {
                h * (1. - x * x / 6.)
            } else {
                x.sin() / d
            };
            let r = v - u;
            [
                e * (z * c + (r + b * z) * a),
                e * (r * c - (b * r + w * w * z) * a) + u,
            ]
        }
        let mut seed = 7_u64;
        let mut next = |low: f64, high: f64| {
            seed = (seed.wrapping_mul(6_364_136_223_846_793_005)).wrapping_add(1_442_695_040_889);
            low + (high - low) * (seed >> 11) as f64 / (1_u64 << 53) as f64
        };
        for k in 0..200_000 {
            let s = Spring {
                hz: next(0.5, 6.),
                damping: if k % 9 == 0 { 1. } else { next(0.25, 1.) },
                vertical: false,
            };
            let state = [next(-3., 3.), next(-40., 40.)];
            let u = match k % 7 {
                0 => 0.,
                1 => -0.,
                _ => next(-40., 40.),
            };
            let h = match k % 5 {
                0 => next(0., 1000.),
                1 => 0.,
                _ => next(0., 0.05),
            };
            let [is, was] = [step(state, u, h, s), before(state, u, h, s)];
            assert_eq!(is.map(f64::to_bits), was.map(f64::to_bits), "{k}");
        }
    }
    #[test]
    fn exact_step_and_settling() {
        for damping in [0.25, 0.999999999999, 1.] {
            let s = Spring {
                hz: 1.4,
                damping,
                vertical: false,
            };
            let whole = step([0.; 2], 22., 0.4, s);
            let mut part = [0.; 2];
            for _ in 0..400 {
                part = step(part, 22., 0.001, s);
            }
            for i in 0..2 {
                assert!((part[i] - whole[i]).abs() < 1e-10)
            }
            assert_eq!(step(whole, 0., 1000., s), [0.; 2]);
        }
        assert!(fixed(f64::NAN).is_none());
    }
}

#[cfg(test)]
mod staging {
    use super::*;
    fn at(ms: u64, x: i32) -> Input {
        let bounds = Bounds::new(0, 1000, 0, 1000);
        Input {
            active: Duration::from_millis(ms),
            drag: Some(Drag {
                base: bounds,
                limit: bounds,
                grab: GrabOffset::new(100, 100),
                k: Point::new(200, 100),
                pointer: Point::new(x, 300),
            }),
            size: Size::new(380, 380),
            right: false,
            enabled: true,
            strength: 1000000,
            springs: [Some(Spring {
                hz: 2.,
                damping: 0.3,
                vertical: false,
            }); 8],
        }
    }
    #[test]
    fn retry_freezes_then_spans_full_active_time() {
        let mut m = Motion::default();
        let t = Duration::from_millis;
        m.stage(t(1), at(1, 300)).unwrap();
        m.commit(t(1));
        let first = m.stage(t(10), at(10, 600)).unwrap();
        assert_eq!(m.stage(t(10), at(30, 450)).unwrap(), first);
        let spanning = m.stage(t(11), at(401, 680)).unwrap();
        let expected = step([0.; 2], 2.5, 0.4, at(1, 0).springs[0].unwrap());
        assert_eq!(spanning.samples[0], expected.map(|x| fixed(x).unwrap()));
        m.commit(t(11));
        assert_eq!(m.stage(t(11), at(411, 700)).unwrap(), spanning);
        assert!(m.stage(t(9), at(421, 700)).is_err());
        m.restart();
        assert_eq!(m.stage(t(20), at(451, 1000)).unwrap(), spanning);
        m.commit(t(20));
        let mut low = at(601, 200);
        low.enabled = false;
        assert_eq!(m.stage(t(30), low).unwrap(), Response::default());
        m.commit(t(30));
        assert_eq!(m.stage(t(40), at(611, 200)).unwrap().samples, [[0; 2]; 8]);
    }
    #[test]
    fn blocked_motion_and_acquisition_are_neutral() {
        let mut m = Motion::default();
        for i in 1..=9 {
            let point = at(i, 10 * i as i32);
            let t = point.active;
            assert_eq!(m.stage(t, point).unwrap().samples, [[0; 2]; 8]);
            m.commit(t);
        }
    }
}

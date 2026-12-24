//! Pure vertical placement policy, instantiated only for direct ground mode.
//! The host owns one instance, supplies monotonic time and observed root-pixel
//! geometry, and owns all native requests, admission and confirmation.

use std::time::{Duration, Instant};

use crate::geometry::{Point, ValidOriginBounds};

/// Physical placement behavior selected at direct launch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovementMode {
    /// Preserve ordinary pointer-driven placement.
    #[default]
    Plane,
    /// Fall vertically to the bottom of the valid full-client origin bounds.
    Ground,
}

/// Validated direct movement settings, independent of presentation cadence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MovementSettings {
    mode: MovementMode,
    gravity: u32,
    period: Duration,
}

/// The rejected numeric movement setting. Gravity is validated before rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementSettingsError {
    /// Gravity must be positive in root pixels per second squared.
    InvalidGravity,
    /// Movement opportunities per second must be in 1–60.
    InvalidRate,
}

impl std::fmt::Display for MovementSettingsError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidGravity => "Gravity must be a positive u32 in root px/s²",
            Self::InvalidRate => "Movement rate must be an integer in 1–60 Hz",
        })
    }
}

impl std::error::Error for MovementSettingsError {}

impl Default for MovementSettings {
    fn default() -> Self {
        Self::new(MovementMode::Plane, None, None).expect("valid movement defaults")
    }
}

impl MovementSettings {
    const DEFAULT_GRAVITY: u32 = 1200;
    const MAX_HZ: u32 = 60;

    /// Construct settings with optional positive gravity in root px/s² (default
    /// 1200) and movement opportunities per second in 1–60 (default 60).
    /// Overrides are validated in both modes. The period rounds up to a whole
    /// nanosecond so that it never exceeds the requested opportunity rate.
    pub fn new(
        mode: MovementMode,
        gravity: Option<u32>,
        rate_hz: Option<u32>,
    ) -> Result<Self, MovementSettingsError> {
        let gravity = gravity.unwrap_or(Self::DEFAULT_GRAVITY);
        let rate_hz = rate_hz.unwrap_or(Self::MAX_HZ);
        if gravity == 0 {
            return Err(MovementSettingsError::InvalidGravity);
        }
        if !(1..=Self::MAX_HZ).contains(&rate_hz) {
            return Err(MovementSettingsError::InvalidRate);
        }
        Ok(Self {
            mode,
            gravity,
            period: Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(rate_hz))),
        })
    }

    pub(crate) fn period(self) -> Duration {
        self.period
    }

    /// Root px/s², configured alike in both modes.
    pub(crate) fn gravity(self) -> u32 {
        self.gravity
    }

    pub(crate) fn ground(self) -> Option<GroundMovement> {
        (self.mode == MovementMode::Ground).then_some(GroundMovement {
            settings: self,
            needs_evaluation: false,
            inhibited: false,
            fall: None,
        })
    }
}

#[derive(Debug)]
struct Fall {
    start: Point,
    bounds: ValidOriginBounds,
    elapsed: Duration,
    // Absent while the host owes a confirmation. That interval never counts.
    armed_at: Option<Instant>,
}

#[derive(Debug)]
pub(crate) struct GroundMovement {
    settings: MovementSettings,
    needs_evaluation: bool,
    inhibited: bool,
    fall: Option<Fall>,
}

impl GroundMovement {
    /// Coalesce a real interruption or new settled-placement cause. Discard
    /// elapsed time so the next fall begins at rest from fresh live geometry.
    pub(crate) fn request_evaluation(&mut self) {
        self.fall = None;
        self.needs_evaluation = !self.inhibited;
    }

    /// A refused ordinary placement inhibits further gravity for this launch
    /// until a deliberate drag completes successfully.
    pub(crate) fn refuse(&mut self) {
        self.inhibited = true;
        self.request_stop();
    }

    pub(crate) fn drag_completed(&mut self) {
        self.inhibited = false;
        self.request_evaluation();
    }

    /// Disarm at the shared cancellation boundary, retaining any evaluation
    /// already requested by a real interruption.
    pub(crate) fn retire_fall(&mut self) {
        self.fall = None;
    }

    /// Retire any trajectory and outstanding evaluation interest at teardown.
    pub(crate) fn request_stop(&mut self) {
        self.retire_fall();
        self.needs_evaluation = false;
    }

    pub(crate) fn needs_evaluation(&self) -> bool {
        self.needs_evaluation
    }

    pub(crate) fn falling(&self) -> bool {
        self.fall.is_some()
    }

    /// Consume one evaluation using the settled live origin and checked
    /// current bounds. The host keeps interest pending until it can reconcile
    /// any required bounds correction itself.
    pub(crate) fn evaluate(&mut self, origin: Point, bounds: ValidOriginBounds, now: Instant) {
        if !self.needs_evaluation {
            return;
        }
        debug_assert!(bounds.contains(origin));
        self.needs_evaluation = false;
        self.fall = (origin.y < bounds.max_y).then_some(Fall {
            start: origin,
            bounds,
            elapsed: Duration::ZERO,
            armed_at: Some(now),
        });
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        Some(self.fall.as_ref()?.armed_at? + self.settings.period)
    }

    /// Service one due opportunity. Add at most two periods of elapsed motion
    /// time and round down to a whole root pixel after clamping. A repeated
    /// integer position rearms immediately. A new target disarms until the
    /// host confirms it or retires the trajectory.
    pub(crate) fn step(&mut self, confirmed: Point, now: Instant) -> Option<Point> {
        if now < self.deadline()? {
            return None;
        }
        let fall = self.fall.as_mut().expect("armed fall");
        let armed_at = fall.armed_at.take().expect("armed opportunity");
        fall.elapsed += (now - armed_at).min(self.settings.period * 2);
        let y = f64::from(fall.start.y)
            + 0.5 * f64::from(self.settings.gravity) * fall.elapsed.as_secs_f64().powi(2);
        let y = y.clamp(f64::from(fall.bounds.min_y), f64::from(fall.bounds.max_y));
        // Finite elapsed time and integer gravity give a finite coordinate.
        // Clamping to i32 bounds makes the intermediate i64 conversion exact.
        let y = i32::try_from(y.floor() as i64).expect("clamped root coordinate");
        let target = Point::new(fall.start.x, y);
        if target == confirmed {
            fall.armed_at = Some(now);
            None
        } else {
            Some(target)
        }
    }

    /// Continue from confirmation time or retire on an exactly confirmed landing.
    /// An interrupted trajectory can no longer be resumed by a late result.
    pub(crate) fn step_confirmed(&mut self, origin: Point, now: Instant) {
        if let Some(fall) = &mut self.fall {
            debug_assert!(fall.armed_at.is_none());
            if origin.y == fall.bounds.max_y {
                self.fall = None;
            } else {
                fall.armed_at = Some(now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_validate_in_both_modes_and_round_period_up() {
        for mode in [MovementMode::Plane, MovementMode::Ground] {
            assert!(MovementSettings::new(mode, Some(0), None).is_err());
            for hz in [0, 61, u32::MAX] {
                assert!(MovementSettings::new(mode, None, Some(hz)).is_err());
            }
        }
        assert!(MovementSettings::default().ground().is_none());
        assert!(
            MovementSettings::new(MovementMode::Plane, Some(u32::MAX), Some(1))
                .unwrap()
                .ground()
                .is_none()
        );
        let default = MovementSettings::new(MovementMode::Ground, None, None).unwrap();
        assert_eq!(default.gravity, 1200);
        assert_eq!(default.period, Duration::from_nanos(16_666_667));
        let alternate = MovementSettings::new(MovementMode::Ground, Some(920), Some(24)).unwrap();
        assert_eq!(alternate.gravity, 920);
        assert_eq!(alternate.period, Duration::from_nanos(41_666_667));
        let slow = MovementSettings::new(MovementMode::Ground, Some(1), Some(1)).unwrap();
        assert_eq!(slow.period, Duration::from_secs(1));
    }

    #[test]
    fn analytic_steps_quantize_cap_lateness_and_exclude_confirmation_delay() {
        let settings = MovementSettings::new(MovementMode::Ground, None, None).unwrap();
        let period = settings.period;
        let mut ground = settings.ground().unwrap();
        let now = Instant::now();
        let start = Point::new(-200, -20);
        ground.request_evaluation();
        ground.evaluate(start, ValidOriginBounds::new(-400, -100, -80, 0), now);
        assert_eq!(ground.deadline(), Some(now + period));
        assert_eq!(ground.step(start, now), None);
        let first = now + period;
        assert_eq!(ground.step(start, first), None); // displacement is ~0.167 px
        assert_eq!(ground.deadline(), Some(first + period));
        let late = first + Duration::from_secs(30);
        let target = Point::new(-200, -19); // total t = 3 periods after cap
        assert_eq!(ground.step(start, late), Some(target));
        assert_eq!(ground.deadline(), None);
        let settled = late + Duration::from_secs(4);
        assert_eq!(ground.step(start, settled), None);
        ground.step_confirmed(target, settled);
        assert_eq!(ground.deadline(), Some(settled + period));
        assert_eq!(
            ground.step(target, settled + period),
            Some(Point::new(-200, -18)) // total t = 4 periods
        );
    }

    #[test]
    fn zero_travel_and_exact_landing_with_extreme_valid_settings() {
        let settings =
            MovementSettings::new(MovementMode::Ground, Some(u32::MAX), Some(1)).unwrap();
        let mut ground = settings.ground().unwrap();
        let now = Instant::now();
        let start = Point::new(i32::MIN, i32::MIN);
        ground.request_evaluation();
        ground.evaluate(
            start,
            ValidOriginBounds::new(start.x, start.x, start.y, start.y),
            now,
        );
        assert!(!ground.falling());
        assert!(!ground.needs_evaluation());
        assert_eq!(ground.deadline(), None);

        let floor = Point::new(start.x, i32::MAX);
        ground.request_evaluation();
        ground.evaluate(
            start,
            ValidOriginBounds::new(start.x, start.x, start.y, floor.y),
            now,
        );
        let due = now + Duration::from_secs(2);
        assert_eq!(ground.step(start, due), Some(floor));
        assert!(ground.falling());
        assert_eq!(ground.deadline(), None);
        ground.step_confirmed(floor, due);
        assert!(!ground.falling());
        assert!(!ground.needs_evaluation());
    }
}

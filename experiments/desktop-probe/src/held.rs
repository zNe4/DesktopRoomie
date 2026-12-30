//! Fixed-canvas grip placement. All mutable native state belongs to ProbeRuntime.
mod response;
use super::*;
use crate::flight::{Flight, Gesture};
use geometry::{GrabOffset, Rect, ValidOriginBounds as Bounds};
pub(crate) use response::{decay, Motion};
pub use response::{Response, Spring};
/// Opaque presenter-issued handle to one Held performance. The host compares
/// and logs handles, and never reads anything from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldHandle(pub u32);
/// One way she can be carried by the hand.
#[derive(Clone, Copy, Debug)]
pub struct HeldPerformance {
    pub handle: HeldHandle,
    /// Share of the draw at each pickup, 1 to 1000.
    pub weight: u32,
    /// Where the hand is: canvas pixels from the top left, first facing left,
    /// then right, inside the canvas.
    pub pins: [[i32; 2]; 2],
    /// Followers of the hand, sampled in [`Response`] at the same index.
    pub springs: [Option<Spring>; 8],
}
/// One performance without springs, for tests that need no choice.
#[cfg(test)]
pub(crate) const ONE: HeldHandle = HeldHandle(20);
#[cfg(test)]
pub(crate) fn one(pins: [[i32; 2]; 2]) -> Vec<HeldPerformance> {
    vec![HeldPerformance {
        handle: ONE,
        weight: 1,
        pins,
        springs: [None; 8],
    }]
}
/// The hand in one frame, and the performance whose pin it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeldPin {
    pub held: HeldHandle,
    /// Millionths. At 1 000 000 the hand is on the declared pin. Below that,
    /// the whole drawing is shifted by that share of the distance from the hand
    /// to the pin.
    pub strength: u32,
}
use runtime_movement::MovementOwner;
pub(crate) const RETURN: Duration = Duration::from_millis(200);
/// Smoothstep progress of the return after `h`.
pub(crate) fn ease(h: Duration) -> f64 {
    let t = (h.as_secs_f64() / RETURN.as_secs_f64()).min(1.);
    t * t * (3. - 2. * t)
}
fn mix(x: i32, y: i32, q: f64) -> f64 {
    f64::from(x) * (1. - q) + f64::from(y) * q
}
fn interpolate(a: Point, b: Point, h: Duration) -> Point {
    let s = ease(h);
    Point::new(
        mix(a.x, b.x, s).round() as i32,
        mix(a.y, b.y, s).round() as i32,
    )
}
fn envelope(b: Bounds, size: Size, k: Point, others: &[Rect]) -> Option<Bounds> {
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
#[derive(Debug, Clone, Copy)]
pub(crate) struct Drag {
    base: Bounds,
    limit: Bounds,
    grab: GrabOffset,
    k: Point,
    pointer: Point,
}
impl Drag {
    fn at(self, attached: bool) -> Point {
        let [x, y] = self.continuous(attached);
        Point::new(x as i32, y as i32)
    }
    fn continuous(self, attached: bool) -> [f64; 2] {
        let (b, x, y) = if attached {
            (self.limit, self.k.x, self.k.y)
        } else {
            (self.base, self.grab.dx, self.grab.dy)
        };
        [
            (f64::from(self.pointer.x) - f64::from(x)).clamp(b.min_x.into(), b.max_x.into()),
            (f64::from(self.pointer.y) - f64::from(y)).clamp(b.min_y.into(), b.max_y.into()),
        ]
    }
}
pub(crate) fn stage(
    intent: &mut intentional::Intentional,
    drag: Option<Drag>,
    size: Size,
    period: Duration,
    time: Duration,
    dt: Duration,
    active: Duration,
) -> Result<direct::Selection, HostError> {
    let mut sel = intent.sample(time, dt)?;
    if !dt.is_zero() && sel.pin.is_some() {
        let (springs, strength) = intent.response_input(time);
        sel.response = intent.motion.stage(
            time,
            response::Input {
                active,
                drag,
                size,
                right: sel.facing == direct::Facing::Right,
                strength,
                springs,
                enabled: period <= Duration::from_millis(100),
            },
        )?;
    }
    Ok(sel)
}
struct Recovery {
    from: Point,
    to: Point,
    start: Option<Instant>,
    due: Option<Instant>,
}
#[derive(Default)]
pub(super) struct Carry {
    pub(crate) drag: Option<Drag>,
    recovery: Option<Recovery>,
    others: Vec<Rect>,
    layout_key: Option<(Rect, u32)>,
    generation: u64,
    pub released: bool,
    pub repair: bool,
    pub reopen: bool,
}
impl Carry {
    pub fn trace_request(&self, p: Point) {
        if std::env::var_os("DESKTOPROOMIE_HELD_TRACE").is_some() {
            loud!(
                Err,
                "[Held] {:?} gen={} requested={p}",
                Instant::now(),
                self.generation
            );
        }
    }
    pub fn draining(&self) -> bool {
        self.recovery.as_ref().is_some_and(|r| r.start.is_none())
    }
    pub fn layout(&mut self, layout: &x11::monitors::DesktopLayout) -> bool {
        let key = Some((layout.usable_area, layout.current_desktop));
        let changed = self.others != layout.others || self.layout_key != key;
        self.layout_key = key;
        self.others.clone_from(&layout.others);
        changed
    }
    /// Where releasing now would leave her, and the placement bounds frozen
    /// for this gesture.
    pub fn release_origin(&self, pointer: Point, attached: bool) -> Option<(Point, Bounds)> {
        let drag = Drag {
            pointer,
            ..self.drag?
        };
        Some((drag.at(attached), drag.base))
    }
    pub fn active(&self) -> bool {
        self.drag.is_some() || self.returning()
    }
    pub fn returning(&self) -> bool {
        self.recovery.is_some()
    }
    pub fn owns(&self, w: &ManagedProbeWindow, p: Point) -> bool {
        self.active() && (w.confirmed_origin() == p || w.in_flight_moves.contains(&p))
    }
    pub fn confirmed(&mut self, owner: MovementOwner, now: Instant) {
        if owner == MovementOwner::Drag {
            self.released = false;
        }
        if owner == MovementOwner::Drag && self.returning() {
            self.recovery = None;
            self.reopen = true;
        } else if owner == MovementOwner::HeldReturn {
            let r = self.recovery.as_mut().expect("return owner");
            if r.start.is_none() {
                r.start = Some(now);
                r.due = Some(now);
            }
        }
    }
    pub fn abort(&mut self) {
        self.released = false;
        self.repair |= self.active();
        self.drag = None;
        self.recovery = None;
    }
}
impl ProbeRuntime {
    pub fn trace_confirmation(&self, p: Point, now: Instant) {
        if std::env::var_os("DESKTOPROOMIE_HELD_TRACE").is_some() {
            loud!(
                Err,
                "[Held] {now:?} gen={} confirmed={p}",
                self.carry.generation
            );
        }
    }
    pub(super) fn grip_motion(
        &mut self,
        p: Point,
        b: Bounds,
        begin: bool,
    ) -> Result<bool, HostError> {
        if begin {
            self.forget_click();
            let InteractionState::Dragging { grab_offset, .. } = self.interaction.state() else {
                return Ok(false);
            };
            let Some(intent) = &mut self.intent else {
                return Ok(false);
            };
            let Some(held) = self.brain.carry(intent.carries()) else {
                return Ok(false);
            };
            let [x, y] = intent.acquire(held)?;
            self.forget_hand();
            self.invalidate_routine();
            let k = Point::new(x, y);
            let limit = envelope(b, self.committed_size()?, k, &self.carry.others);
            self.carry.generation = self
                .carry
                .generation
                .checked_add(1)
                .ok_or("Held generation overflow")?;
            self.carry.drag = Some(Drag {
                base: b,
                limit: limit.unwrap_or(b),
                grab: grab_offset,
                k,
                pointer: p,
            });
            kept!(
                Err,
                Kept::Carried {
                    generation: self.carry.generation,
                    held: held.0
                },
                "[Held] generation={} pin={k} full_fit_only={} held={}",
                self.carry.generation,
                limit.is_none(),
                held.0
            );
        }
        if let Some(d) = &mut self.carry.drag {
            d.pointer = p;
            self.retarget_grip();
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn retarget_grip(&mut self) {
        if let (Some(d), Some(intent)) = (self.carry.drag, &self.intent) {
            let attached = intent.attached();
            let target = d.at(attached);
            self.interaction.set_drag_target(target);
            self.pending_move = Some(target);
            if std::env::var_os("DESKTOPROOMIE_HELD_TRACE").is_some() {
                let saturated = attached
                    && (target.x + d.k.x != d.pointer.x || target.y + d.k.y != d.pointer.y);
                loud!(
                    Err,
                    "[Held] {:?} gen={} pointer={} target={} w={} saturated={saturated}",
                    Instant::now(),
                    self.carry.generation,
                    d.pointer,
                    target,
                    u32::from(attached) * 1_000_000
                );
            }
        }
    }
    pub(super) fn release_target(&mut self, p: Point, legacy: Point) -> Result<Point, HostError> {
        if let Some(mut d) = self.carry.drag.take() {
            self.carry.released = true;
            d.pointer = p;
            let intent = self.intent.as_mut().expect("Held owner");
            let origin = d.at(intent.attached());
            intent.release_grip()?;
            let to = d.base.clamp(origin);
            if std::env::var_os("DESKTOPROOMIE_HELD_TRACE").is_some() {
                loud!(
                    Err,
                    "[Held] {:?} gen={} release={p} frozen={origin} destination={to}",
                    Instant::now(),
                    self.carry.generation
                );
            }
            if origin != to {
                self.carry.recovery = Some(Recovery {
                    from: origin,
                    to,
                    start: None,
                    due: None,
                });
            }
            Ok(origin)
        } else {
            self.reset_intent_standing("drag released")?;
            Ok(legacy)
        }
    }
    pub(super) fn return_ready(&self, w: &ManagedProbeWindow) -> bool {
        (self.carry.returning() || self.flight.is_some())
            && self.startup.is_none()
            && self.menu.is_none()
            && !self.pointer.is_grabbed()
            && self.pending_move.is_none()
            && self.safety.deadline.is_none()
            && self.safety.observation.is_none()
            && matches!(
                self.interaction.state(),
                InteractionState::Idle | InteractionState::SuppressedUntilRelease { .. }
            )
            && match self.movement_owner {
                MovementOwner::None => {
                    self.final_target.is_none()
                        && self.confirmation_deadline.is_none()
                        && w.in_flight_moves.is_empty()
                }
                MovementOwner::HeldReturn | MovementOwner::Drag | MovementOwner::Flight => {
                    self.final_target == Some(w.requested_origin())
                        && self
                            .confirmation_deadline
                            .is_some_and(|dl| Instant::now() < dl)
                        && w.in_flight_moves.back() == self.final_target.as_ref()
                }
                _ => false,
            }
    }
    pub(super) fn return_step(
        &mut self,
        w: &mut ManagedProbeWindow,
        now: Instant,
        send: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        let Some(r) = &mut self.carry.recovery else {
            return Ok(false);
        };
        if self.movement_owner != MovementOwner::None
            || !w.in_flight_moves.is_empty()
            || r.due.is_none_or(|d| now < d)
        {
            return Ok(false);
        }
        let start = r.start.expect("confirmed origin");
        let end = start + RETURN;
        let target = interpolate(r.from, r.to, now.duration_since(start));
        if target != r.to && now < end {
            r.due = Some((now + self.movement_period).min(end));
            if target == w.confirmed_origin() {
                return Ok(false);
            }
            send(w, target)?;
            self.movement_owner = MovementOwner::HeldReturn;
            self.final_target = Some(target);
            self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
        } else {
            if now < end {
                r.due = Some(end);
                return Ok(false);
            }
            r.due = None;
            if r.to != w.confirmed_origin() {
                send(w, r.to)?;
            }
            let to = r.to;
            self.finish_drag_placement(w, to, now);
        }
        self.carry.trace_request(target);
        Ok(true)
    }
    pub(super) fn return_due(&self) -> Option<Instant> {
        self.carry.recovery.as_ref()?.due
    }
}

/// Immediate-confirmation model for the diagnostic Workbench.
pub struct Replay {
    intent: intentional::Intentional,
    brain: crate::brain::Brain,
    /// What the next grab uses instead of a choice.
    next: Option<HeldHandle>,
    bounds: Bounds,
    size: Size,
    origin: Point,
    drag: Option<Drag>,
    ease: Option<(Point, Point, Duration)>,
    /// The far corner of the area stands in for the desktop edge.
    root: Size,
    gesture: Option<Gesture>,
    flight: Option<(Flight, Duration)>,
    period: Duration,
    press: Option<Point>,
    last: Duration,
    isolated: bool,
}
impl Replay {
    pub fn new(
        caps: direct::Capabilities,
        source: direct::Selection,
        edge: u32,
        area: [i32; 4],
        origin: [i32; 2],
        isolated: bool,
    ) -> Result<Self, HostError> {
        caps.validate()?;
        let size = Size::new(edge, edge);
        direct::validate_extent(ClientExtent::new(size).map_err(|_| "invalid extent")?)?;
        let [x, y, w, h] = area;
        let bounds = checked_probe_bounds(Rect::new(x, y, w.try_into()?, h.try_into()?), size)?;
        let origin = Point::new(origin[0], origin[1]);
        if !bounds.contains(origin) || caps.held.is_empty() {
            return Err("Unqualified Held replay geometry".into());
        }
        caps.validate_pins(size)?;
        let speed = caps.walk_edges_per_second.map(|_| 1.);
        let mut intent = intentional::Intentional::new(speed, Duration::from_millis(10), caps, 0);
        intent.replay_source(source)?;
        Ok(Self {
            intent,
            brain: Default::default(),
            next: None,
            bounds,
            size,
            origin,
            drag: None,
            ease: None,
            root: Size::new(
                x.saturating_add(w).try_into()?,
                y.saturating_add(h).try_into()?,
            ),
            gesture: None,
            flight: None,
            period: Duration::from_millis(16),
            press: None,
            last: Duration::ZERO,
            isolated,
        })
    }
    /// Confirmations are immediate here, so flight time starts at release.
    fn fly(&mut self, t: Duration) -> Result<bool, HostError> {
        let Some((flight, start)) = &mut self.flight else {
            return Ok(true);
        };
        let step = flight.at(t.saturating_sub(*start));
        self.origin = step.target;
        if step.landed {
            self.flight = None;
            self.intent.land()?;
        }
        Ok(step.clear)
    }
    /// A press catches her where she is.
    fn catch(&mut self, t: Duration) -> Result<(), HostError> {
        if self.flight.is_some() {
            if !self.fly(t)? {
                return Err("Invalid Held event".into());
            }
            self.flight = None;
        }
        if self.intent.physical() {
            self.intent.interrupt("press")?;
        }
        Ok(())
    }
    fn advance(&mut self, t: Duration) {
        if let Some((a, b, start)) = self.ease {
            self.origin = interpolate(a, b, t.saturating_sub(start));
            if t >= start + RETURN {
                self.ease = None;
            }
        }
        if let Some(d) = self.drag {
            self.origin = d.at(self.intent.attached());
        }
    }
    pub fn input(&mut self, t: Duration, kind: &str, p: [i32; 2]) -> Result<(), HostError> {
        self.advance(t);
        let pointer = Point::new(p[0], p[1]);
        let time = t.as_millis() as u32;
        if let Some(gesture) = &mut self.gesture {
            if matches!(kind, "grab" | "move") {
                gesture.motion(time, pointer);
            }
        } else if matches!(kind, "press" | "grab") && self.intent.can_fly() {
            self.gesture = Some(Gesture::press(time, pointer, self.root));
        }
        match kind {
            "press" if self.drag.is_none() && self.ease.is_none() && self.press.is_none() => {
                self.catch(t)?;
                self.press = Some(pointer);
            }
            "grab" if self.drag.is_none() && self.ease.is_none() => {
                self.catch(t)?;
                let pressed = self.press.take().unwrap_or(pointer);
                let grab = GrabOffset::new(
                    pressed
                        .x
                        .checked_sub(self.origin.x)
                        .ok_or("grab overflow")?,
                    pressed
                        .y
                        .checked_sub(self.origin.y)
                        .ok_or("grab overflow")?,
                );
                if grab.dx < 0
                    || grab.dy < 0
                    || grab.dx as u32 >= self.size.width
                    || grab.dy as u32 >= self.size.height
                {
                    return Err("grab outside client".into());
                }
                let fixed = self.next.take();
                let held = fixed.or_else(|| self.brain.carry(self.intent.carries()));
                let [x, y] = self.intent.acquire(held.ok_or("Held unavailable")?)?;
                let k = Point::new(x, y);
                let limit = if self.isolated {
                    envelope(self.bounds, self.size, k, &[]).unwrap_or(self.bounds)
                } else {
                    self.bounds
                };
                self.drag = Some(Drag {
                    base: self.bounds,
                    limit,
                    grab,
                    k,
                    pointer,
                });
            }
            "move" | "release" if self.drag.is_some() => {
                self.drag.as_mut().unwrap().pointer = pointer;
                self.advance(t);
                if kind == "release" {
                    self.drag = None;
                    let throw = self.intent.throw().filter(|_| self.intent.throwable());
                    let thrown = (self.gesture.take().zip(throw)).and_then(|(gesture, throw)| {
                        let displacement = gesture.release(time, pointer)?;
                        Flight::launch(self.origin, displacement, throw, self.bounds)
                    });
                    if let Some(flight) = thrown {
                        self.intent.launch(flight.displacement[0])?;
                        self.flight = Some((flight, t));
                        return Ok(());
                    }
                    self.intent.release_grip()?;
                    let dest = self.bounds.clamp(self.origin);
                    if dest != self.origin {
                        self.ease = Some((self.origin, dest, t));
                    }
                }
            }
            "cancel" => {
                self.press = None;
                self.gesture = None;
                self.flight = None;
                self.next = None;
                self.intent.reset_standing("cancel")?;
                self.drag = None;
                self.ease = None;
                self.origin = self.bounds.clamp(self.origin);
            }
            _ => return Err("Invalid Held event".into()),
        }
        Ok(())
    }
    /// Fix how the next grab carries her, instead of drawing it.
    pub fn hold_next(&mut self, held: HeldHandle) -> Result<(), HostError> {
        if !self.intent.carries().iter().any(|h| h.handle == held) {
            return Err("Unknown Held performance".into());
        }
        self.next = Some(held);
        Ok(())
    }
    pub fn set_period(&mut self, p: Duration) {
        self.period = p;
    }
    pub fn frame(&mut self, t: Duration) -> Result<(direct::Selection, [i32; 2]), HostError> {
        let dt = t.checked_sub(self.last).ok_or("reversed frame")?;
        self.fly(t)?;
        let selection = stage(
            &mut self.intent,
            self.drag,
            self.size,
            self.period,
            t,
            dt,
            t,
        )?;
        if !dt.is_zero() {
            self.intent.returned(selection, t, Instant::now())?;
        }
        self.last = t;
        self.advance(t);
        Ok((selection, [self.origin.x, self.origin.y]))
    }
}
#[cfg(test)]
#[path = "probe_tests/held_performance_tests.rs"]
mod performance_tests;
#[cfg(test)]
mod tests {
    fn authored_release(
        global: u64,
        idle: (Option<u16>, Option<u16>),
        pet: (Option<u16>, Option<u16>),
        pet_ms: u64,
        period_ms: u64,
    ) -> Replay {
        authored_release_with_walk(global, idle, pet, pet_ms, period_ms, None)
    }

    fn authored_release_with_walk(
        global: u64,
        idle: (Option<u16>, Option<u16>),
        pet: (Option<u16>, Option<u16>),
        pet_ms: u64,
        period_ms: u64,
        walk_entry: Option<u16>,
    ) -> Replay {
        use direct::{PerformanceTransitions, PoseTransitions};
        let settings = |(entry_ms, exit_ms)| PerformanceTransitions { entry_ms, exit_ms };
        release_facing(
            direct::Facing::Left,
            global,
            PoseTransitions {
                idle: settings(idle),
                walk: settings((walk_entry, None)),
                pet: settings(pet),
                ..PoseTransitions::NONE
            },
            pet_ms,
            period_ms,
        )
    }

    fn release_facing(
        facing: direct::Facing,
        global: u64,
        pose_transitions: direct::PoseTransitions,
        pet_ms: u64,
        period_ms: u64,
    ) -> Replay {
        let mut held = one([[206, 137], [173, 137]]);
        held[0].springs[0] = Some(Spring {
            hz: 2.0,
            damping: 0.5,
            vertical: false,
        });
        let caps = direct::Capabilities {
            held,
            walk_edges_per_second: Some(0.5),
            posture: None,
            pet: Some(Duration::from_millis(pet_ms)),
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            transitions: true,
            overlay_channels: 0,
            pose_channels: direct::PoseChannels::NONE,
            pose_transitions,
            physical: crate::direct::Physical::NONE,
            attention: None,
            regions: 0,
            poke_regions: false,
            pet_regions: false,
        };
        let mut replay = Replay::new(
            caps,
            direct::Selection {
                facing,
                ..Default::default()
            },
            380,
            [0, 0, 1800, 900],
            [300, 200],
            true,
        )
        .unwrap();
        replay.intent = replay
            .intent
            .with_transitions(Duration::from_millis(global));
        replay.set_period(Duration::from_millis(period_ms));
        replay
            .input(Duration::from_millis(1), "press", [320, 230])
            .unwrap();
        replay
            .input(Duration::from_millis(2), "grab", [330, 230])
            .unwrap();
        replay.frame(Duration::from_millis(20)).unwrap();
        replay
            .input(Duration::from_millis(21), "move", [450, 230])
            .unwrap();
        replay.frame(Duration::from_millis(40)).unwrap();
        replay
            .input(Duration::from_millis(41), "release", [450, 230])
            .unwrap();
        replay
    }

    fn pet_during_release(replay: &mut Replay) {
        admit_held_test_action(
            replay,
            intentional::Command::Pet,
            intentional::ActionOrigin::Popup,
        );
    }

    fn admit_held_test_action(
        replay: &mut Replay,
        command: intentional::Command,
        origin: intentional::ActionOrigin,
    ) {
        let host = intentional::Admission {
            origin: replay.origin,
            bounds: replay.bounds,
            ground: false,
            paused: false,
            ready: true,
        };
        let result = replay
            .intent
            .admit(command, origin, host, &mut intentional::no_reactions)
            .unwrap();
        assert!(
            matches!(result, intentional::AdmitOutcome::Accepted(_)),
            "{result:?}"
        );
    }

    #[test]
    fn authored_held_release_preserves_pose_pin_and_spring_response() {
        let ms = Duration::from_millis;
        let none = (None, None);
        for global in [0, 1, 150, 250, 500] {
            for declaration in [0, 1, 80, 500] {
                let settings = (Some(declaration), Some(declaration));
                let mut baseline = authored_release(global, none, none, 1000, 20);
                let mut authored = authored_release(global, settings, settings, 1000, 20);
                for t in (60..=340).step_by(20) {
                    let expected = baseline.frame(ms(t)).unwrap();
                    assert_eq!(authored.frame(ms(t)).unwrap(), expected);
                    if t == 60 {
                        assert_ne!(expected.0.response.samples[0], [0, 0]);
                        assert_eq!(expected.0.response.envelope, 1_000_000);
                    }
                }
            }
            for offset in (0..=260).step_by(20) {
                let mut baseline = authored_release(global, none, none, 1000, 20);
                for t in (60..40 + offset + 1).step_by(20) {
                    baseline.frame(ms(t)).unwrap();
                }
                pet_during_release(&mut baseline);
                let run = |idle, pet| {
                    let mut replay = authored_release(global, idle, pet, 1000, 20);
                    for t in (60..40 + offset + 1).step_by(20) {
                        replay.frame(ms(t)).unwrap();
                    }
                    pet_during_release(&mut replay);
                    replay
                };
                for value in [1, 80, 500] {
                    let mut authored = run((None, Some(value)), (Some(value), None));
                    let mut legacy = authored_release(global, none, none, 1000, 20);
                    for t in (60..40 + offset + 1).step_by(20) {
                        legacy.frame(ms(t)).unwrap();
                    }
                    pet_during_release(&mut legacy);
                    for t in (60 + offset..=320 + offset).step_by(20) {
                        assert_eq!(authored.frame(ms(t)).unwrap(), legacy.frame(ms(t)).unwrap());
                    }
                }
                let cut = |idle, pet| {
                    let mut replay = run(idle, pet);
                    let frame = replay.frame(ms(60 + offset)).unwrap().0;
                    assert_eq!(frame.pose, direct::Pose::Pet);
                    assert_eq!(frame.transition, None);
                    assert_eq!(frame.pin_weight(), None);
                    assert_eq!(frame.response, Response::default());
                    assert!(!replay.intent.exiting());
                };
                cut(none, (Some(0), None));
                if offset >= 40 {
                    cut((None, Some(0)), (Some(500), None));
                } else {
                    let mut invisible_idle = run((None, Some(0)), none);
                    assert_eq!(
                        invisible_idle.frame(ms(60 + offset)).unwrap(),
                        baseline.frame(ms(60 + offset)).unwrap()
                    );
                }
            }
        }
    }

    #[test]
    fn superseded_release_cut_cannot_blend_from_detached_held() {
        use intentional::{ActionOrigin, Command};
        let ms = Duration::from_millis;
        let none = (None, None);
        for release_frames in [0, 3] {
            let mut replay = authored_release(250, none, (Some(0), None), 1000, 20);
            let mut now = 40;
            for _ in 0..release_frames {
                now += 20;
                let frame = replay.frame(ms(now)).unwrap().0;
                assert!(frame.transition.is_some() && frame.pin_weight().is_some());
            }
            let shown = replay.frame(ms(now)).unwrap().0;

            pet_during_release(&mut replay);
            // A retained redraw still shows the last committed frame.
            assert_eq!(replay.frame(ms(now)).unwrap().0, shown);
            assert!(!replay.intent.grip_active());
            replay.intent.interrupt("visibility lifecycle").unwrap();

            let restored = replay.frame(ms(now + 20)).unwrap().0;
            assert_eq!(restored.pose, direct::Pose::Idle);
            assert_eq!(restored.transition, None);
            assert_eq!(restored.pin_weight(), None);
            assert_eq!(restored.response, Response::default());

            let target = Point::new(replay.origin.x - 50, replay.origin.y);
            admit_held_test_action(&mut replay, Command::Walk(target), ActionOrigin::Developer);
            let walk = replay.frame(ms(now + 40)).unwrap().0;
            assert_eq!(walk.transition.unwrap().base.pose, direct::Pose::Idle);
            assert_eq!(walk.pin_weight(), None);
        }
    }

    #[test]
    fn stopping_an_unseen_walk_keeps_a_release_cut_pending() {
        use intentional::{ActionOrigin, Command};
        let ms = Duration::from_millis;
        for entry_ms in [None, Some(0)] {
            let mut replay =
                authored_release_with_walk(250, (None, None), (None, None), 1000, 20, entry_ms);
            replay.frame(ms(60)).unwrap();
            replay.frame(ms(80)).unwrap();
            let target = Point::new(replay.origin.x - 50, replay.origin.y);
            admit_held_test_action(&mut replay, Command::Walk(target), ActionOrigin::Developer);
            admit_held_test_action(&mut replay, Command::Stop, ActionOrigin::Developer);
            let idle = replay.frame(ms(100)).unwrap().0;
            assert_eq!(idle.pose, direct::Pose::Idle);
            if entry_ms == Some(0) {
                assert_eq!(idle.transition, None);
                assert_eq!(idle.pin_weight(), None);
                assert_eq!(idle.response, Response::default());
            } else {
                assert_eq!(
                    idle.transition.unwrap().base.pose,
                    direct::Pose::Held(crate::held::ONE)
                );
                assert!(idle.pin_weight().is_some());
                assert!(idle.response.envelope > 0);
            }
        }
    }

    /// A walk target relative to the facing last shown.
    #[derive(Clone, Copy, PartialEq)]
    enum Heading {
        Same,
        Opposite,
        /// Back view with unchanged facing.
        Up,
    }

    fn walk(replay: &mut Replay, heading: Heading) {
        let Point { x, y } = replay.origin;
        let left = replay
            .intent
            .sample(replay.last, Duration::ZERO)
            .unwrap()
            .facing
            == direct::Facing::Left;
        let target = match heading {
            Heading::Up => Point::new(x, y - 50),
            _ if left == (heading == Heading::Same) => Point::new(x - 50, y),
            _ => Point::new(x + 50, y),
        };
        admit_held_test_action(
            replay,
            intentional::Command::Walk(target),
            intentional::ActionOrigin::Developer,
        );
    }

    /// Turn away and back before either selection is shown.
    fn unseen_turn(replay: &mut Replay) {
        walk(replay, Heading::Opposite);
        assert!(!replay.intent.grip_active());
        replay.intent.interrupt("visibility lifecycle").unwrap();
    }

    /// Sample a frame whose submission is refused, so nothing commits.
    fn refused(replay: &mut Replay, t: Duration) -> direct::Selection {
        let (drag, size, period) = (replay.drag, replay.size, replay.period);
        let dt = t - replay.last;
        stage(&mut replay.intent, drag, size, period, t, dt, t).unwrap()
    }

    /// Exactly the pose alone from its start: no blend, pin or response.
    fn assert_clean_cut(frame: direct::Selection, pose: direct::Pose, facing: direct::Facing) {
        let expected = direct::Selection {
            id: frame.id,
            pose,
            facing,
            ..Default::default()
        };
        assert_eq!(frame, expected);
    }

    fn assert_in_release(frame: direct::Selection) {
        assert!(frame.transition.is_some() && frame.pin_weight().is_some());
        assert_ne!(frame.response.samples[0], [0, 0]);
        assert!(frame.response.envelope > 0);
    }

    #[test]
    fn superseded_turn_during_release_stays_a_cut_and_ordinary_turns_blend() {
        use direct::{Facing, Pose, PoseTransitions};
        let ms = Duration::from_millis;
        for facing in [Facing::Left, Facing::Right] {
            for heading in [Heading::Opposite, Heading::Up] {
                for (shown_at, releasing) in [(80, true), (400, false)] {
                    let mut replay = release_facing(facing, 250, PoseTransitions::NONE, 1000, 20);
                    replay.frame(ms(60)).unwrap();
                    let shown = replay.frame(ms(shown_at)).unwrap().0;
                    assert_eq!(replay.intent.exiting(), releasing);
                    if releasing {
                        assert_in_release(shown);
                    }
                    if heading == Heading::Up {
                        // Stopping restores the facing and view last shown.
                        walk(&mut replay, heading);
                        assert_eq!(refused(&mut replay, ms(shown_at + 10)).facing, facing);
                        admit_held_test_action(
                            &mut replay,
                            intentional::Command::Stop,
                            intentional::ActionOrigin::Developer,
                        );
                    } else {
                        unseen_turn(&mut replay);
                    }
                    let restored = replay.frame(ms(shown_at + 20)).unwrap().0;
                    assert_eq!(restored.id, shown.id + 2);
                    if releasing {
                        assert_clean_cut(restored, Pose::Idle, facing);
                    } else {
                        let blend = restored.transition.unwrap();
                        assert_eq!(blend.base.pose, Pose::Idle);
                        assert_eq!(blend.stages[0].unwrap().duration, ms(250));
                    }

                    // The committed cut is spent: the next join is ordinary.
                    replay.frame(ms(shown_at + 40)).unwrap();
                    walk(&mut replay, Heading::Same);
                    let next = replay.frame(ms(shown_at + 60)).unwrap().0;
                    let blend = next.transition.unwrap();
                    assert_eq!(blend.stages[0].unwrap().duration, ms(250));
                    if releasing {
                        assert_eq!((blend.base.pose, blend.stage_count), (Pose::Idle, 1));
                    }
                    assert_eq!(next.pin_weight(), None);
                    assert_eq!(next.response, Response::default());
                }
            }
        }
    }

    #[test]
    fn shown_turns_and_same_facing_replacements_during_release_are_unchanged() {
        use direct::{Facing, Pose, PoseTransitions};
        let ms = Duration::from_millis;
        for (facing, other) in [(Facing::Left, Facing::Right), (Facing::Right, Facing::Left)] {
            let released = || {
                let mut replay = release_facing(facing, 250, PoseTransitions::NONE, 1000, 20);
                replay.frame(ms(60)).unwrap();
                assert_in_release(replay.frame(ms(80)).unwrap().0);
                replay
            };
            let mut turned = released();
            walk(&mut turned, Heading::Opposite);
            assert_clean_cut(turned.frame(ms(100)).unwrap().0, Pose::Walk, other);
            turned.intent.interrupt("visibility lifecycle").unwrap();
            let idle = turned.frame(ms(120)).unwrap().0;
            assert_eq!(idle.facing, other);
            assert_eq!(idle.transition.unwrap().base.pose, Pose::Walk);
            assert_eq!(idle.pin_weight(), None);

            let mut same = released();
            walk(&mut same, Heading::Same);
            let replaced = same.frame(ms(100)).unwrap().0;
            assert_in_release(replaced);
            let blend = replaced.transition.unwrap();
            assert_eq!(blend.base.pose, Pose::Held(crate::held::ONE));
            assert_eq!(blend.stages[1].unwrap().duration, ms(250));
            assert!(same.intent.exiting());
        }
    }

    #[test]
    fn superseded_turn_cut_survives_replacement_refusal_and_redraw_until_committed() {
        use direct::{Facing, PerformanceTransitions, Pose, PoseTransitions};
        let ms = Duration::from_millis;
        for global in [0, 250] {
            // Idle's declarations and the length of the join after the cut.
            for (entry_ms, exit_ms, next_ms) in [
                (None, None, 250),
                (Some(0), None, 250),
                (Some(500), Some(80), 80),
                (None, Some(0), 0),
            ] {
                let settings = PoseTransitions {
                    idle: PerformanceTransitions { entry_ms, exit_ms },
                    ..PoseTransitions::NONE
                };
                let mut replay = release_facing(Facing::Left, global, settings, 1000, 20);
                replay.frame(ms(60)).unwrap();
                let shown = replay.frame(ms(80)).unwrap().0;
                assert_in_release(shown);

                // Walk, Idle, Pet, Idle: none of them is shown in between.
                unseen_turn(&mut replay);
                pet_during_release(&mut replay);
                assert_clean_cut(refused(&mut replay, ms(90)), Pose::Pet, Facing::Left);
                replay.intent.interrupt("visibility lifecycle").unwrap();
                for t in [100, 200, 340, 400] {
                    let frame = refused(&mut replay, ms(t));
                    assert_clean_cut(frame, Pose::Idle, Facing::Left);
                    assert_eq!(frame.id, shown.id + 4);
                    assert_eq!(replay.frame(ms(80)).unwrap().0, shown);
                }
                let first = replay.frame(ms(420)).unwrap().0;
                assert_clean_cut(first, Pose::Idle, Facing::Left);
                assert_eq!(first.id, shown.id + 4);
                let second = replay.frame(ms(440)).unwrap().0;
                assert_eq!(second.phase, ms(20));
                assert_eq!((second.transition, second.pin_weight()), (None, None));

                walk(&mut replay, Heading::Same);
                let next = replay.frame(ms(460)).unwrap().0;
                assert_eq!(
                    next.transition.map(|blend| {
                        assert_eq!((blend.base.pose, blend.base.phase), (Pose::Idle, ms(40)));
                        blend.stages[0].unwrap().duration
                    }),
                    (global != 0 && next_ms != 0).then_some(ms(next_ms))
                );
                assert_eq!(next.pin_weight(), None);
                assert_eq!(next.response, Response::default());
            }
        }
    }

    #[test]
    fn turns_wait_for_the_first_release_return_and_a_second_idle_stays_eligible() {
        use direct::{Facing, Pose, PoseTransitions};
        use intentional::{ActionOrigin, AdmitOutcome, Command, Rejection};
        let ms = Duration::from_millis;
        let mut replay = release_facing(Facing::Left, 250, PoseTransitions::NONE, 80, 20);
        let refuse_turns = |replay: &mut Replay| {
            let host = intentional::Admission {
                origin: replay.origin,
                bounds: replay.bounds,
                ground: false,
                paused: false,
                ready: true,
            };
            let planned = replay.intent.sample(ms(50), ms(10)).unwrap();
            let target = Point::new(replay.origin.x + 50, replay.origin.y);
            for command in [Command::Walk(target), Command::Turn(Facing::Right)] {
                let outcome = replay
                    .intent
                    .admit(
                        command,
                        ActionOrigin::Developer,
                        host,
                        &mut intentional::no_reactions,
                    )
                    .unwrap();
                assert_eq!(outcome, AdmitOutcome::Rejected(Rejection::Busy));
            }
            assert_eq!(replay.intent.sample(ms(50), ms(10)).unwrap(), planned);
            assert!(replay.intent.exiting());
        };
        refuse_turns(&mut replay);
        // A popup may replace the unseen Idle, but grants no turn.
        pet_during_release(&mut replay);
        refuse_turns(&mut replay);

        let pet = replay.frame(ms(60)).unwrap().0;
        assert_eq!((pet.pose, pet.pin_weight()), (Pose::Pet, Some(1_000_000)));
        assert_eq!(
            pet.transition.unwrap().base.pose,
            Pose::Held(crate::held::ONE)
        );
        // The finished Pet hands over to a second Idle, still inside the release
        // but with no Held left in its blend.
        replay.frame(ms(140)).unwrap();
        replay.frame(ms(160)).unwrap();
        let idle = replay.frame(ms(180)).unwrap().0;
        assert_in_release(idle);
        let blend = idle.transition.unwrap();
        assert_eq!((blend.base.pose, blend.stage_count), (Pose::Pet, 1));
        assert!(replay.intent.exiting());
        unseen_turn(&mut replay);
        assert_clean_cut(replay.frame(ms(200)).unwrap().0, Pose::Idle, Facing::Left);
    }

    #[test]
    fn superseded_turn_cuts_a_saturated_release_blend() {
        use direct::{Facing, Pose, PoseTransitions};
        let ms = Duration::from_millis;
        let mut replay = release_facing(Facing::Left, 250, PoseTransitions::NONE, 1000, 20);
        replay.frame(ms(60)).unwrap();
        replay.frame(ms(80)).unwrap();
        for (t, stop) in [(100, false), (140, true), (180, false)] {
            if stop {
                admit_held_test_action(
                    &mut replay,
                    intentional::Command::Stop,
                    intentional::ActionOrigin::Developer,
                );
            } else {
                walk(&mut replay, Heading::Same);
            }
            replay.frame(ms(t)).unwrap();
            assert_in_release(replay.frame(ms(t + 20)).unwrap().0);
        }
        let full = replay.frame(ms(200)).unwrap().0.transition.unwrap();
        assert_eq!(
            usize::from(full.stage_count),
            transition::MAX_TRANSITION_STAGES
        );
        assert_eq!(full.base.pose, Pose::Held(crate::held::ONE));
        unseen_turn(&mut replay);
        assert_clean_cut(replay.frame(ms(220)).unwrap().0, Pose::Idle, Facing::Left);
    }

    #[test]
    fn regrab_reset_and_fall_after_a_superseded_turn_keep_their_own_cuts() {
        use direct::{Facing, Pose, PoseTransitions};
        let ms = Duration::from_millis;
        let turned = || {
            let mut replay = release_facing(Facing::Left, 250, PoseTransitions::NONE, 1000, 20);
            replay.frame(ms(60)).unwrap();
            replay.frame(ms(80)).unwrap();
            unseen_turn(&mut replay);
            replay
        };
        let grab = |replay: &mut Replay| {
            let Point { x, y } = replay.origin;
            replay.input(ms(90), "grab", [x + 40, y + 40]).unwrap();
            [x + 40, y + 40]
        };
        let next_join_is_ordinary = |replay: &mut Replay, t| {
            walk(replay, Heading::Same);
            let next = replay.frame(ms(t)).unwrap().0;
            assert_eq!(next.transition.unwrap().base.pose, Pose::Idle);
            assert_eq!(next.pin_weight(), None);
        };

        // A regrab takes the cut. Its own release is the usual 250 ms blend.
        let mut regrab = turned();
        let at = grab(&mut regrab);
        let held = regrab.frame(ms(100)).unwrap().0;
        assert_eq!(
            (held.pose, held.transition),
            (Pose::Held(crate::held::ONE), None)
        );
        assert_eq!(held.pin_weight(), Some(1_000_000));
        assert_eq!(held.response.samples, [[0; 2]; 8]);
        regrab.input(ms(101), "release", at).unwrap();
        let first = regrab.frame(ms(120)).unwrap().0;
        let blend = first.transition.unwrap();
        assert_eq!(blend.base.pose, Pose::Held(crate::held::ONE));
        assert_eq!(blend.stages[0].unwrap().duration, ms(250));
        assert_eq!(first.pin_weight(), Some(1_000_000));
        assert!(regrab.frame(ms(360)).unwrap().0.transition.is_some());
        let done = regrab.frame(ms(370)).unwrap().0;
        assert_eq!((done.transition, done.pin_weight()), (None, None));

        // Released before Held was ever shown.
        let mut early = turned();
        let at = grab(&mut early);
        early.input(ms(91), "release", at).unwrap();
        assert_clean_cut(early.frame(ms(100)).unwrap().0, Pose::Idle, Facing::Left);
        next_join_is_ordinary(&mut early, 120);

        // The turn ended the release, so a fall resets as it does outside one.
        let mut fallen = turned();
        assert!(!fallen.intent.exiting());
        fallen.intent.reset_standing("ground fall").unwrap();
        assert_clean_cut(fallen.frame(ms(100)).unwrap().0, Pose::Idle, Facing::Left);
        next_join_is_ordinary(&mut fallen, 120);
    }

    #[test]
    fn release_exemptions_follow_the_committed_frame_and_do_not_leak() {
        let ms = Duration::from_millis;
        let none = (None, None);
        for global in [0, 250] {
            // At 3 FPS the grip still owns selection until a completion frame commits.
            let mut slow = authored_release(global, (None, Some(80)), (Some(80), None), 1000, 333);
            slow.frame(ms(373)).unwrap();
            assert!(slow.intent.exiting());
            let next = slow.intent.sample(ms(706), ms(333)).unwrap();
            assert!(next.pin_weight().is_none());
            assert!(slow.intent.exiting());
            pet_during_release(&mut slow);
            let replacement = slow.frame(ms(706)).unwrap().0;
            assert_eq!(
                replacement.transition.unwrap().stages[0].unwrap().duration,
                ms(250)
            );
            assert_eq!(replacement.response, Response::default());
            assert!(!slow.intent.exiting());

            let mut short = authored_release(global, (Some(0), None), none, 80, 20);
            short.frame(ms(60)).unwrap();
            pet_during_release(&mut short);
            short.frame(ms(80)).unwrap();
            short.frame(ms(160)).unwrap();
            let second_idle = short.frame(ms(180)).unwrap().0;
            assert_eq!(second_idle.pose, direct::Pose::Idle);
            assert_eq!(second_idle.transition, None);
            assert_eq!(second_idle.pin_weight(), None);
            assert_eq!(second_idle.response, Response::default());

            let mut interrupted = authored_release(global, (Some(500), Some(500)), none, 1000, 20);
            interrupted.frame(ms(60)).unwrap();
            interrupted
                .intent
                .interrupt("visibility lifecycle")
                .unwrap();
            let frame = interrupted.frame(ms(80)).unwrap().0;
            assert_eq!(frame.transition, None);
            assert_eq!(frame.pin_weight(), None);
            assert_eq!(frame.response, Response::default());

            let mut late = authored_release(global, (Some(80), None), (Some(80), None), 80, 20);
            late.frame(ms(60)).unwrap();
            late.frame(ms(300)).unwrap();
            pet_during_release(&mut late);
            let replacement = late.frame(ms(305)).unwrap().0;
            assert!(replacement.transition.is_some());
            late.frame(ms(325)).unwrap();
            assert!(!late.intent.exiting());
            late.frame(ms(385)).unwrap();
            let idle = late.frame(ms(405)).unwrap().0;
            assert_eq!(idle.pose, direct::Pose::Idle);
            assert_eq!(idle.pin_weight(), None);
            assert_eq!(
                idle.transition
                    .map(|blend| blend.stages[0].unwrap().duration),
                (global != 0).then_some(ms(80))
            );

            let mut ended =
                authored_release(global, (Some(0), Some(80)), (Some(80), None), 400, 20);
            ended.frame(ms(60)).unwrap();
            ended.frame(ms(310)).unwrap();
            pet_during_release(&mut ended);
            let pet = ended.frame(ms(330)).unwrap().0;
            let expected = (global != 0).then_some(ms(80));
            assert_eq!(
                pet.transition.map(|expr| expr.stages[0].unwrap().duration),
                expected
            );
            ended.frame(ms(730)).unwrap();
            assert_eq!(ended.frame(ms(750)).unwrap().0.transition, None);
        }
    }

    #[test]
    fn release_overhang_drains_and_returns_without_frames() {
        for ground in [false, true] {
            let now = Instant::now();
            let mut r = ProbeRuntime::test_input_enabled();
            let mut w = crate::tests::test_window();
            direct::install_test_coverage(&mut r, w.window, now, false);
            r.body = BodyAvailability::Ready;
            if ground {
                r.ground =
                    direct::MovementSettings::new(direct::MovementMode::Ground, None, Some(60))
                        .unwrap()
                        .ground();
            }
            let from = Point::new(-100, -40);
            let to = Point::new(0, 0);
            r.carry.recovery = Some(Recovery {
                from,
                to,
                start: None,
                due: None,
            });
            let send = |w: &mut ManagedProbeWindow, p| {
                w.requested_origin = p;
                w.in_flight_moves.push_back(p);
                Ok(())
            };
            let confirm = |r: &mut ProbeRuntime, w: &mut ManagedProbeWindow, t| {
                let p = w.requested_origin();
                let rec = w.reconcile_origin(p, r.committed_size().unwrap());
                assert_eq!(
                    r.settle_ordinary_notification(w, rec, true, t).unwrap(),
                    None
                );
            };
            send(&mut w, from).unwrap();
            r.finish_drag_placement(&w, from, now);
            assert!(!r.accepts_input() && !r.ground_eligible(&w, true, false));
            assert!(r.direct_interaction_admitted(&w, false, false));
            assert!(!r.return_step(&mut w, now, send).unwrap());
            confirm(&mut r, &mut w, now);
            assert_eq!(r.return_due(), Some(now));
            let mid = now + RETURN / 2;
            assert!(r.return_step(&mut w, mid, send).unwrap());
            assert_eq!(w.requested_origin(), Point::new(-50, -20));
            assert!(!r.accepts_input());
            assert!(r.direct_interaction_admitted(&w, false, true));
            assert_eq!(r.drag_save, None);
            confirm(&mut r, &mut w, mid + Duration::from_millis(1));
            assert_eq!(r.return_due(), Some(mid + r.movement_period));
            assert!(!r
                .return_step(&mut w, mid + Duration::from_millis(2), send)
                .unwrap());
            assert!(r.return_step(&mut w, now + RETURN, send).unwrap());
            assert_eq!(r.movement_owner, MovementOwner::Drag);
            assert_eq!(w.requested_origin(), to);
            assert!(r.carry.returning());
            confirm(&mut r, &mut w, now + RETURN);
            assert!(!r.carry.active() && r.carry.reopen);
            assert_eq!(r.return_due(), None);
            assert!(r.ground.as_ref().is_none_or(|g| g.needs_evaluation()));
        }
    }
    use super::*;
    #[test]
    fn isolation_and_raw_motion() {
        let b = Bounds::new(-100, 200, 0, 300);
        let size = Size::new(380, 380);
        let k = Point::new(206, 137);
        let h = envelope(b, size, k, &[]).unwrap();
        assert_eq!(h, Bounds::new(-306, 373, -137, 542));
        assert!(envelope(b, size, k, &[Rect::new(580, 660, 200, 400)]).is_none());
        assert!(envelope(b, size, k, &[Rect::new(753, 660, 200, 400)]).is_some());
        let d = Drag {
            base: b,
            limit: h,
            grab: GrabOffset::new(50, 30),
            k,
            pointer: Point::new(570, 670),
        };
        assert_eq!(d.at(false), Point::new(200, 300));
        assert_eq!(d.at(true), Point::new(364, 533));
        let d = Drag {
            pointer: Point::new(900, 880),
            ..d
        };
        assert_eq!(d.at(true), Point::new(373, 542));
    }
    // AMD-R-O2: a failed first Held presentation keeps the press offset; the next
    // positive return attaches and retargets once.
    #[test]
    fn failed_first_held_presentation_keeps_press_offset_until_positive_return() {
        use crate::geometry::ValidOriginBounds;
        let dt = Duration::from_millis(7);
        let caps = direct::Capabilities {
            held: crate::held::one([[60, 50], [99, 50]]),
            walk_edges_per_second: Some(0.5),
            posture: None,
            pet: None,
            reactions: false,
            idle_cue_standing: false,
            idle_cue_sitting: false,
            seated_pet: false,
            standing_pet: false,
            stroke_pet: false,
            sustained_pet: false,
            slow_stroke_standing: false,
            slow_stroke_sitting: false,
            transitions: true,
            overlay_channels: 0,
            pose_transitions: crate::direct::PoseTransitions::NONE,
            pose_channels: direct::PoseChannels::NONE,
            physical: crate::direct::Physical::NONE,
            attention: None,
            regions: 0,
            poke_regions: false,
            pet_regions: false,
        };
        let mut r = ProbeRuntime::test_input_enabled();
        r.intent = Some(crate::intentional::Intentional::new(Some(1.), dt, caps, 0));
        let origin = Point::new(200, 100);
        r.pointer.set_grabbed(true);
        r.interaction
            .handle_left_press_on_body(Point::new(220, 120), true, 1, origin);
        r.interaction.on_grab_acquired();
        let bounds = ValidOriginBounds::new(0, 1600, 0, 900);
        let pointer = Point::new(230, 120);
        assert!(matches!(
            r.interaction.handle_motion(pointer, 2, &bounds),
            crate::HostAction::MoveWindow { .. }
        ));
        assert!(r.grip_motion(pointer, bounds, true).unwrap());
        let press = Point::new(210, 100);
        assert_eq!(r.pending_move.take(), Some(press));
        let size = Size::new(380, 380);
        let drag = r.carry.drag;
        let first = stage(r.intent.as_mut().unwrap(), drag, size, dt, dt, dt, dt).unwrap();
        assert_eq!(first.pin_weight(), Some(1_000_000));
        // Present::Retry: no return is committed, but the scheduled opportunity
        // still retargets. Placement keeps the ordinary press offset.
        for _ in 0..3 {
            r.retarget_grip();
            assert_eq!(r.pending_move.take(), Some(press));
            assert!(!r.intent.as_ref().unwrap().attached());
            let retry = stage(r.intent.as_mut().unwrap(), drag, size, dt, dt, dt, dt).unwrap();
            assert_eq!(retry, first, "a retry resubmits the identical sample");
        }
        // Positive return with a nonzero step: attachment and a single retarget.
        r.intent
            .as_mut()
            .unwrap()
            .returned(first, dt, Instant::now())
            .unwrap();
        assert!(r.intent.as_ref().unwrap().attached());
        r.retarget_grip();
        let pinned = Point::new(170, 70);
        assert_eq!(r.pending_move.take(), Some(pinned));
        r.retarget_grip();
        assert_eq!(r.pending_move.take(), Some(pinned));
    }
    // The X11-bound present loop commits a Held return only for a positive,
    // nonzero-step submission, and retargets only after a scheduled attempt.
    #[test]
    fn present_loop_commits_held_only_on_positive_nonzero_return() {
        let src = include_str!("runtime_presentation.rs");
        let service = src
            .split_once("fn service_admitted_direct_turn(")
            .unwrap()
            .1
            .split_once("fn frame_eligible(")
            .unwrap()
            .0;
        let (_, after_present) = service.split_once("presenter.present(").unwrap();
        let gate = after_present
            .find(
                "(!step.delta.is_zero() && matches!(&outcome, direct::Present::Returned(Some(_))))",
            )
            .unwrap();
        let retry = after_present
            .find("direct::Present::Retry => Decision::Retry(scheduled.is_some()),")
            .unwrap();
        let guarded = after_present
            .find("if opportunity.flatten().is_some() {")
            .unwrap();
        let returned = after_present.find("intent.returned(").unwrap();
        let retarget = after_present.find("self.retarget_grip();").unwrap();
        assert!(gate < retry && retry < guarded && guarded < returned && returned < retarget);
        assert_eq!(after_present.matches("intent.returned(").count(), 1);
        assert!(after_present[..retarget].contains(".is_some_and(|r| r.opportunity.is_some())"));
    }
}

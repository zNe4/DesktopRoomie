//! Ownership of one thrown body, from the release decision to its landing.
//!
//! `ProbeRuntime` holds at most one flight. While it exists no other part of
//! the host may move or correct the body: it waits, or ends the flight first
//! through `end_flight`. A flight never creates or edits `ground`.

use super::*;
use crate::flight::{Flight, Gesture, Step};
use crate::runtime_movement::MovementOwner;
use crate::x11::monitors::ThrowLayout;
use x11rb::protocol::randr::Notify;
use x11rb::protocol::xproto::{ButtonReleaseEvent, MotionNotifyEvent};

fn traced() -> bool {
    std::env::var_os("DESKTOPROOMIE_HELD_TRACE").is_some()
}

/// The captured left gesture. Any motion taken from the queue must be accepted
/// before the next event, or the release becomes gentle.
pub(super) struct Throw {
    /// `None` once the gesture is marked: the monitors did not fill the desktop
    /// at the press, or something reported a change since, even one undone.
    estimate: Option<(Gesture, ThrowLayout)>,
    offered: bool,
}

/// A measured displacement and the layout that it was measured on.
pub(super) type Measured = Result<([i32; 2], ThrowLayout), Refusal>;

impl Throw {
    /// The measured displacement of a drag that `event` ends. The layout comes
    /// first: a marked gesture needs no `query`, and only an unchanged layout
    /// lets the estimator answer.
    pub(super) fn measure(
        self,
        event: &ButtonReleaseEvent,
        query: impl FnOnce() -> Result<Option<ThrowLayout>, HostError>,
    ) -> Result<Measured, HostError> {
        let Some((gesture, layout)) = self.estimate else {
            return Ok(Err(Refusal::Layout));
        };
        if query()?.as_ref() != Some(&layout) {
            return Ok(Err(Refusal::Layout));
        }
        let at = Point::new(event.root_x.into(), event.root_y.into());
        Ok((event.same_screen)
            .then(|| gesture.release(event.time, at))
            .flatten()
            .map(|displacement| (displacement, layout))
            .ok_or(Refusal::Gentle))
    }
}

/// Reports of an output property, such as brightness, change no geometry.
fn changes_layout(event: &Event, root: u32) -> bool {
    match event {
        Event::RandrScreenChangeNotify(_) => true,
        Event::RandrNotify(ev) => ev.sub_code != Notify::OUTPUT_PROPERTY,
        Event::ConfigureNotify(ev) => ev.window == root,
        _ => false,
    }
}

/// Why a completed drag did not throw her. Checked in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    /// The monitors do not exactly fill the desktop, or something changed.
    Layout,
    /// The estimator saw no throw, or could not trust the gesture.
    Gentle,
    NotHeld,
    Paused,
    NoMovement,
}

impl Refusal {
    fn name(self) -> &'static str {
        match self {
            Self::Layout => "layout",
            Self::Gentle => "gentle",
            Self::NotHeld => "not-held",
            Self::Paused => "paused",
            Self::NoMovement => "no-movement",
        }
    }
}

pub(super) struct ActiveFlight {
    flight: Flight,
    /// She flies only while this stays the layout.
    layout: ThrowLayout,
    /// Flight time 0: the confirmation of the release position.
    clock: Option<Instant>,
    due: Option<Instant>,
    /// The one outstanding step and its request time.
    sent: Option<(Step, Instant)>,
    /// She may legally be out of bounds until a step without the release
    /// offset is confirmed.
    outside: bool,
    largest_step: f64,
    slowest_confirmation: Duration,
}

impl ActiveFlight {
    pub(super) fn monitors_changed(&self, monitors: &[geometry::Rect]) -> bool {
        self.layout.monitors() != monitors
    }

    fn log_end(&self, reason: &str, at: Point) {
        let clock = self.clock.map(|clock| clock.elapsed());
        loud!(Err,
            "[Flight] {reason} at={at} after={clock:?} contacts={:?} largest_step={:.0} slowest_confirmation={:?}",
            self.flight.contacts().collect::<Vec<_>>(),
            self.largest_step,
            self.slowest_confirmation
        );
    }
}

impl ProbeRuntime {
    /// Start estimating a captured left press on its fresh layout. Without an
    /// eligible one the estimator never starts.
    pub(super) fn begin_throw(&mut self, time: u32, at: Point, layout: Option<ThrowLayout>) {
        if traced() {
            let root = layout
                .as_ref()
                .map_or_else(|| "unsupported".into(), |l| l.root().to_string());
            loud!(Err, "[Flight] press t={time} at={at} root={root}");
        }
        self.throw = Some(Throw {
            estimate: layout.map(|layout| (Gesture::press(time, at, layout.root()), layout)),
            offered: false,
        });
    }

    /// Whether a press just captured can still become a throw.
    pub(super) fn wants_throw(&self) -> bool {
        self.throw.is_none()
            && self.pointer.owner() == Some(CaptureOwner::BodyLeft)
            && matches!(
                self.interaction.state(),
                InteractionState::LeftPressed { .. }
            )
            && self
                .intent
                .as_ref()
                .is_some_and(intentional::Intentional::can_fly)
    }

    /// Called for every event as it leaves the queue, before any filter.
    pub(super) fn offer_event(&mut self, event: &Event, root: u32) {
        if let Some(throw) = &mut self.throw {
            if changes_layout(event, root) && throw.estimate.take().is_some() && traced() {
                loud!(Err, "[Flight] layout reported");
            }
            if std::mem::replace(&mut throw.offered, matches!(event, Event::MotionNotify(_))) {
                if let Some((gesture, _)) = &mut throw.estimate {
                    gesture.spoil();
                }
                if traced() {
                    loud!(Err, "[Flight] skipped motion");
                }
            }
        }
    }

    /// The offered motion reached the gesture.
    pub(super) fn accept_motion(&mut self, event: &MotionNotifyEvent) {
        if event.response_type & 0x80 != 0
            || !event.same_screen
            || !self.interaction.has_left_gesture()
            || !self.interaction.accepts_gesture_time(event.time)
        {
            return;
        }
        if let Some(throw) = &mut self.throw {
            throw.offered = false;
            let at = Point::new(event.root_x.into(), event.root_y.into());
            if let Some((gesture, _)) = &mut throw.estimate {
                gesture.motion(event.time, at);
            }
            if traced() {
                loud!(Err, "[Flight] motion t={} at={at}", event.time);
            }
        }
    }

    /// Any left release ends its gesture. A tap decides and reads nothing more.
    pub(super) fn finish_throw(&mut self, event: &ButtonReleaseEvent) -> Option<Throw> {
        let throw = self.throw.take()?;
        if traced() {
            let at = Point::new(event.root_x.into(), event.root_y.into());
            loud!(Err, "[Flight] release t={} at={at}", event.time);
        }
        Some(throw)
    }

    /// The release decision, before the carry is consumed or anything moves:
    /// a flight, or why it is today's recovery or placement.
    pub(super) fn decide_flight(
        &self,
        pointer: Point,
        measured: &Measured,
    ) -> Result<Flight, Refusal> {
        let &(displacement, _) = measured.as_ref().map_err(|&why| why)?;
        let held = self.intent.as_ref().filter(|intent| intent.throwable());
        let ((release, bounds), throw) = held
            .and_then(|intent| {
                let place = self.carry.release_origin(pointer, intent.attached());
                place.zip(intent.throw())
            })
            .ok_or(Refusal::NotHeld)?;
        if self.paused {
            return Err(Refusal::Paused);
        }
        Flight::launch(release, displacement, throw, bounds).ok_or(Refusal::NoMovement)
    }

    /// The facts behind the decision, so that a throw refused by a rule can be
    /// told from one that went missing.
    fn trace_decision(
        &self,
        pointer: Point,
        measured: &Measured,
        decision: &Result<Flight, Refusal>,
    ) {
        let Some((intent, throw)) = (self.intent.as_ref()).and_then(|i| Some((i, i.throw()?)))
        else {
            return;
        };
        let place = self.carry.release_origin(pointer, intent.attached());
        loud!(
            Err,
            "[Flight] decision={} displacement={:?} held={} paused={} gravity={} release={}",
            decision
                .as_ref()
                .map_or_else(|why| why.name(), |_| "launch"),
            measured.as_ref().ok().map(|(displacement, _)| displacement),
            intent.throwable() && place.is_some(),
            self.paused,
            throw.gravity,
            place.map_or_else(
                || "none".into(),
                |(at, b)| format!("{at} x={}..{} y={}..{}", b.min_x, b.max_x, b.min_y, b.max_y)
            )
        );
    }

    /// The origin to request for a completed drag, and the only handoff from
    /// the carry. A flight exists from here; only its clock waits for the
    /// release position.
    pub(super) fn release_or_launch(
        &mut self,
        pointer: Point,
        legacy: Point,
        measured: Measured,
    ) -> Result<Point, HostError> {
        // The release position replaces a drag move that is still queued.
        self.pending_move = None;
        let decision = self.decide_flight(pointer, &measured);
        if traced() {
            self.trace_decision(pointer, &measured, &decision);
        }
        let (Ok(flight), Ok((_, layout))) = (decision, measured) else {
            return self.release_target(pointer, legacy);
        };
        let intent = self.intent.as_mut().expect("throwable Held");
        let attached = intent.attached();
        let (release, _) = self
            .carry
            .release_origin(pointer, attached)
            .expect("active carry");
        let throw = intent.throw().expect("throwable Held");
        let before = intent.facing();
        let facing = intent.launch(flight.displacement[0])?;
        self.carry.drag = None;
        self.carry.released = true;
        self.unplaced = true;
        loud!(Err,
            "[Flight] launched at={release} displacement={:?} velocity={:?} gravity={} strength={} facing={facing:?} turned={} outside={} held_shown={attached}",
            flight.displacement,
            flight.launch,
            throw.gravity,
            throw.launch_strength,
            facing != before,
            flight.starts_outside()
        );
        self.flight = Some(ActiveFlight {
            outside: flight.starts_outside(),
            flight,
            layout,
            clock: None,
            due: None,
            sent: None,
            largest_step: 0.0,
            slowest_confirmation: Duration::ZERO,
        });
        Ok(release)
    }

    /// Input stays closed while she may be out of bounds, and until presses
    /// from that time have been discarded.
    pub(super) fn placement_closes_input(&self) -> bool {
        self.carry.returning()
            || self.carry.reopen
            || self.carry.repair
            || self.flight.as_ref().is_some_and(|flight| flight.outside)
    }

    /// Whether `actual` is where this flight should be: its last confirmed or
    /// its outstanding position. `confirmed` is the tracker's origin from
    /// before `actual` was queried.
    pub(super) fn flight_expects(
        &self,
        window: &ManagedProbeWindow,
        confirmed: Point,
        actual: Point,
    ) -> bool {
        actual == confirmed || window.in_flight_moves.contains(&actual)
    }

    /// Whether a flight lost the layout it was launched on. The root extent is
    /// read only where the monitors alone do not already say so.
    pub(super) fn flight_layout_changed(
        &self,
        monitors: &[geometry::Rect],
        root: impl FnOnce() -> Result<Option<Size>, HostError>,
    ) -> Result<bool, HostError> {
        let Some(active) = &self.flight else {
            return Ok(false);
        };
        Ok(active.monitors_changed(monitors) || root()? != Some(active.layout.root()))
    }

    /// Another owner has taken over, or the body can no longer be shown moving.
    pub(super) fn flight_superseded(&self, owner_busy: bool) -> bool {
        self.flight.is_some()
            && (owner_busy
                || self.paused
                || self.layers.pending().is_some()
                || self.correction.is_some()
                || !self.body_input_ready()
                || self.display.reconciling()
                || self
                    .direct
                    .as_ref()
                    .is_some_and(direct::DirectBody::retiring))
    }

    /// The only early end of a flight. Nothing is saved, her home is unchanged
    /// and no late confirmation can resume it.
    pub(super) fn end_flight(
        &mut self,
        window: &mut ManagedProbeWindow,
        reason: &'static str,
    ) -> Result<(), HostError> {
        let Some(active) = self.flight.take() else {
            return Ok(());
        };
        active.log_end(reason, window.requested_origin());
        self.ground_evaluation_needed();
        if active.outside {
            self.retire_ordinary_movement(window);
        } else if self.movement_owner == MovementOwner::Flight {
            // Without an owner the outstanding step only settles where she is.
            self.movement_owner = MovementOwner::None;
        }
        let reset = self.reset_intent_standing(reason);
        self.carry.repair |= active.outside;
        reset
    }

    pub(super) fn flight_due(&self) -> Option<Instant> {
        self.flight.as_ref()?.due
    }

    /// Request the position of this instant. Late steps resolve the contacts
    /// of the whole interval; no time is discarded.
    pub(super) fn flight_step(
        &mut self,
        window: &mut ManagedProbeWindow,
        now: Instant,
        send: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        let settled = !self.ordinary_target_pending(window);
        let from = self.position();
        let Some(active) = &mut self.flight else {
            return Ok(false);
        };
        let Some(clock) = active.clock.filter(|_| {
            settled
                && self.movement_owner == MovementOwner::None
                && active.due.is_some_and(|due| now >= due)
        }) else {
            return Ok(false);
        };
        let step = active.flight.at(now.duration_since(clock));
        let (dx, dy) = (step.target.x - from.x, step.target.y - from.y);
        let length = f64::from(dx).hypot(f64::from(dy));
        active.largest_step = active.largest_step.max(length);
        active.due = Some(next_step(now, self.movement_period, clock, &active.flight));
        active.sent = Some((step, now));
        if step.target == from {
            self.flight_confirmed(from, now)?;
            return Ok(step.landed);
        }
        self.move_window(window, step.target, send)?;
        self.movement_owner = MovementOwner::Flight;
        self.final_target = Some(step.target);
        self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
        if traced() {
            loud!(
                Err,
                "[Flight] {now:?} time={:?} requested={} length={length:.0} clear={}",
                now.duration_since(clock),
                step.target,
                step.clear
            );
        }
        Ok(true)
    }

    /// Its outstanding position was confirmed exactly.
    pub(super) fn flight_confirmed(&mut self, at: Point, now: Instant) -> Result<(), HostError> {
        let active = self.flight.as_mut().expect("flight owner");
        let Some((step, sent)) = active.sent.take() else {
            // The release position starts the clock. It is not a placement.
            active.clock = Some(now);
            active.due = Some(next_step(now, self.movement_period, now, &active.flight));
            self.carry.released = false;
            if traced() {
                loud!(Err, "[Flight] {now:?} clock started at={at}");
            }
            return Ok(());
        };
        let waited = now.saturating_duration_since(sent);
        active.slowest_confirmation = active.slowest_confirmation.max(waited);
        if step.clear && active.outside {
            active.outside = false;
            self.carry.reopen = true;
        }
        if !step.landed {
            return Ok(());
        }
        active.log_end("landed", at);
        self.flight = None;
        self.placed(at);
        if let Some(ground) = &mut self.ground {
            ground.drag_completed();
        }
        self.intent.as_mut().expect("flight pose").land()
    }
}

fn next_step(now: Instant, period: Duration, clock: Instant, flight: &Flight) -> Instant {
    // Land on time, as the held return does, at any movement rate.
    let end = clock + flight.duration();
    if end > now {
        (now + period).min(end)
    } else {
        now + period
    }
}

#[cfg(test)]
#[path = "probe_tests/flight_runtime_tests.rs"]
mod tests;

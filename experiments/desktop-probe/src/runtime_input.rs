//! Execution of admitted body presses and gesture safety observations.
//!
//! The owner retains fencing, stale-right/cancel routing and release handling.
//! Native grab ownership and uncertain-reply cleanup stay in the pointer tracker.

use super::*;
use crate::intentional::{ActionOrigin, AdmitOutcome, Command};
use crate::pet_gesture::{Seek, Stroke};
use x11rb::protocol::xproto::{ButtonPressEvent, EnterNotifyEvent, MotionNotifyEvent, NotifyMode};

fn stroke_event(
    response_type: u8,
    same_screen: bool,
    event_root: u32,
    root: u32,
    buttons: u16,
) -> bool {
    response_type & 0x80 == 0 && same_screen && event_root == root && buttons == 0
}

enum NewBodyPress {
    Left,
    Right,
}

/// Longest stationary left press (X server milliseconds) classified as a tap.
pub(super) const MAX_POKE_HOLD_MS: u32 = 300;

/// The acquired left gesture's press facts, retained through its release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LeftClick {
    pub(super) press_time: u32,
    /// The press interrupted a walk, routine action, flight or landing and
    /// consumes the click.
    pub(super) interrupted_action: bool,
    /// Where she was pressed, if a rule depends on it.
    pub(super) region: direct::TouchRegion,
}

/// A stationary release pokes iff its press interrupted nothing and the
/// non-backwards X timestamp delta (wraparound-safe) is at most 300 ms.
pub(super) fn stationary_poke(click: LeftClick, release_time: u32) -> bool {
    let delta = release_time.wrapping_sub(click.press_time);
    !click.interrupted_action && delta < (1 << 31) && delta <= MAX_POKE_HOLD_MS
}

impl ProbeRuntime {
    fn new_body_press(
        &self,
        event: &ButtonPressEvent,
        root: u32,
        right_cancelled: bool,
    ) -> Option<NewBodyPress> {
        if right_cancelled
            || held_buttons(event.state) != 0
            || self.pointer.is_grabbed()
            || !self.interaction.admits_new_body_press()
            || !self.initial_body_hit(event, root)
        {
            return None;
        }
        match event.detail {
            1 => Some(NewBodyPress::Left),
            3 => Some(NewBodyPress::Right),
            _ => None,
        }
    }

    /// After owner fencing and stale-right routing, apply one genuine press to
    /// the current body. Retire autonomous tracking before fresh native origin
    /// observation for left or automatic capture tracking for right.
    #[allow(clippy::too_many_arguments)] // Native effects and the monotonic clock are owner-supplied.
    pub(super) fn body_press_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        event: &ButtonPressEvent,
        root: u32,
        right_cancelled: bool,
        now: impl Fn() -> Instant,
        query_origin: impl FnOnce(&Self, &ManagedProbeWindow) -> Result<Point, HostError>,
        grab: impl FnOnce(&ManagedProbeWindow, u32) -> Result<(GrabStatus, u64), HostError>,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<(), HostError> {
        if event.response_type & 0x80 != 0 {
            return Ok(());
        }
        if matches!(
            self.interaction.state(),
            InteractionState::RightPressed { .. }
        ) {
            let previous = self.interaction.active_button();
            self.interaction.opening_chord(event.time);
            self.sync_safety(previous);
            return Ok(());
        }
        let Some(press) = self.new_body_press(event, root, right_cancelled) else {
            return Ok(());
        };
        self.invalidate_routine();
        self.reset_pet_stroke();
        self.hand_away(now());
        // Captured once, immediately before interruption clears the action.
        let interrupted_action = self
            .intent
            .as_ref()
            .is_some_and(intentional::Intentional::press_interrupts)
            || self.flight.is_some();
        self.forget_click();
        self.throw = None;
        // Caught with a step still outstanding, she is about to be there.
        let caught = (self.flight.is_some() && !window.in_flight_moves.is_empty())
            .then(|| window.requested_origin());
        self.end_flight(window, "caught")?;
        if interrupted_action {
            self.interrupt_intent("body press")?;
        }
        self.interrupt_ground(window);
        match press {
            NewBodyPress::Left => {
                let origin = match caught {
                    Some(origin) => origin,
                    None => query_origin(self, window)?,
                };
                let pointer = Point::new(event.root_x.into(), event.root_y.into());
                if let HostAction::AcquireGrab { time } = self
                    .interaction
                    .handle_left_press_on_body(pointer, true, event.time, origin)
                {
                    if self.direct.is_none() {
                        self.interrupt_frame_eligibility(now())?;
                    }
                    let (status, _) = self
                        .pointer
                        .acquire_with(CaptureOwner::BodyLeft, || grab(window, time))?;
                    if status == GrabStatus::SUCCESS {
                        self.interaction.on_grab_acquired();
                        self.safety.acquired(now());
                        self.final_target = None;
                        // No picture can be returned in here, so this is still
                        // the one that was pressed.
                        let region = match (presenter, self.intent.as_ref()) {
                            (Some(presenter), Some(intent)) if !interrupted_action => {
                                let pixel = [event.event_x.into(), event.event_y.into()];
                                intent.region_of_click(presenter, pixel)?
                            }
                            _ => direct::TouchRegion::Unavailable,
                        };
                        self.left_click = Some(LeftClick {
                            press_time: event.time,
                            interrupted_action,
                            region,
                        });
                        same!(Out, "[INPUT] Left gesture captured");
                    } else {
                        self.interaction.on_grab_denied();
                        kept!(
                            Err,
                            Kept::CaptureDenied(status),
                            "[WARN] Pointer capture denied: {status:?}"
                        );
                    }
                }
            }
            NewBodyPress::Right => {
                if self
                    .interaction
                    .handle_right_press_on_body(event.time, true)
                    == HostAction::TrackOpening
                {
                    if self.direct.is_none() {
                        self.interrupt_frame_eligibility(now())?;
                    }
                    self.pointer.track_automatic_right()?;
                    self.safety.acquired(now());
                    same!(Out, "[INPUT] Right opening gesture pending");
                }
            }
        }
        Ok(())
    }

    pub(super) fn admit_popup_action(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: geometry::ValidOriginBounds,
        owner_busy: bool,
        item: interaction::MenuItem,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<Option<AdmitOutcome>, HostError> {
        let command = match item {
            interaction::MenuItem::Pet => Command::Pet,
            interaction::MenuItem::Sit => Command::Sit,
            interaction::MenuItem::Stand => Command::Stand,
            _ => return Err("Invalid semantic menu item".into()),
        };
        let host = self.settled_semantic_admission(window, bounds, owner_busy);
        let mut resolve = direct::reaction_resolver(presenter);
        self.intent
            .as_mut()
            .map(|intent| intent.admit(command, ActionOrigin::Popup, host, &mut resolve))
            .transpose()
    }

    /// Stationary left release on the direct semantic path: never toggles
    /// color; a classified tap is admitted as `Poke` through settled admission.
    pub(super) fn release_click(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: geometry::ValidOriginBounds,
        owner_busy: bool,
        release_time: u32,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<Option<AdmitOutcome>, HostError> {
        let Some(click) = self.left_click.take() else {
            return Ok(None);
        };
        if self.intent.is_none() {
            return Ok(None);
        }
        if !stationary_poke(click, release_time) {
            let reason = if click.interrupted_action {
                "press interrupted an action"
            } else {
                "not a tap"
            };
            intentional::reject("click", reason);
            return Ok(None);
        }
        let host = self.settled_semantic_admission(window, bounds, owner_busy);
        let mut resolve = direct::reaction_resolver(presenter);
        self.intent
            .as_mut()
            .map(|intent| intent.admit_click(click.region, host, &mut resolve, crate::clock::now()))
            .transpose()
    }

    /// A press exists only until it is released, becomes a drag or is given up.
    pub(super) fn forget_click(&mut self) {
        self.left_click = None;
    }

    /// The safety net under `forget_click`, once in every owner turn.
    pub(super) fn expire_click(&mut self) {
        if !matches!(
            self.interaction.state(),
            InteractionState::LeftPressed { .. }
        ) {
            self.forget_click();
        }
    }

    pub(super) fn reset_pet_stroke(&mut self) {
        self.pending_pet = None;
        if let Some(stroke) = &mut self.pet_stroke {
            stroke.reset();
        }
    }

    /// The hand is gone as far as she is concerned: picked up, hidden,
    /// interrupted or replaced.
    pub(super) fn forget_hand(&mut self) {
        self.reset_pet_stroke();
        self.contact = None;
    }

    fn hand_away(&mut self, now: Instant) {
        if let Some(contact) = &mut self.contact {
            contact.away(now);
        }
    }

    /// The button that took the hand is up again, on her body: a press shorter
    /// than `Sustain::away` ends nothing.
    pub(super) fn hand_released(&mut self, root: Point, now: Instant) {
        if self.hand_input_ready() {
            if let Some(contact) = &mut self.contact {
                contact.touch(root, now);
            }
        }
    }

    fn has_hand(&self) -> bool {
        (self.intent.as_ref()).is_some_and(|intent| contact::has_hand(&self.contact, intent))
    }

    /// Whether the owner loop has a hand to look after. Never for a character
    /// that no hand can keep going and that does not answer by place, whose
    /// strokes work as they always did.
    pub(super) fn follows_hand(&self) -> bool {
        (self.intent.as_ref()).is_some_and(|i| i.sustains() || i.pets_by_place())
    }

    pub(super) fn service_contact(&mut self, now: Instant) -> Result<(), HostError> {
        if let (Some(intent), Some(stroke)) = (&mut self.intent, &mut self.pet_stroke) {
            contact::serve(&mut self.contact, stroke, intent, now)?;
        }
        Ok(())
    }

    /// An event for the hand of a sustained Pet. `root`: on her body.
    fn hand_event(
        &mut self,
        root: Option<Point>,
        time: u32,
        moved: bool,
        now: Instant,
    ) -> Result<(), HostError> {
        let root = root.filter(|_| self.hand_input_ready());
        let stroke = self.pet_stroke.as_mut().expect("stroke enabled");
        let intent = self.intent.as_mut().expect("sustained");
        contact::event(&mut self.contact, stroke, intent, root, time, moved, now)
    }

    fn hand_input_ready(&self) -> bool {
        self.interaction.is_idle()
            && !self.pointer.is_grabbed()
            && self.accepts_input()
            && !self.display.reconciling()
    }

    fn stroke_input_ready(&self) -> bool {
        self.hand_input_ready()
            && self
                .intent
                .as_ref()
                .is_some_and(|intent| !intent.manual_reaction_active())
    }

    pub(super) fn stroke_crossing(
        &mut self,
        ev: &EnterNotifyEvent,
        root: u32,
        entered: bool,
        now: Instant,
    ) {
        if self.pet_stroke.is_none() {
            return;
        }
        // Enter/LeaveNotify packs same-screen in bit 1 and focus in bit 0.
        // The end of another grab may find the hand still on her.
        let back = ev.mode == NotifyMode::UNGRAB && entered && self.has_hand();
        let genuine = (ev.mode == NotifyMode::NORMAL || back)
            && stroke_event(
                ev.response_type,
                ev.same_screen_focus & 0b10 != 0,
                ev.root,
                root,
                held_buttons(ev.state),
            );
        if self.has_hand() {
            let inside = genuine
                && entered
                && self.body_hit(Point::new(ev.event_x.into(), ev.event_y.into()));
            let at = inside.then(|| Point::new(ev.root_x.into(), ev.root_y.into()));
            // A crossing never brings her back, so it cannot fail.
            let _ = self.hand_event(at, ev.time, false, now);
            return;
        }
        if !genuine || !self.stroke_input_ready() {
            self.reset_pet_stroke();
            return;
        }
        let inside = entered && self.body_hit(Point::new(ev.event_x.into(), ev.event_y.into()));
        let stroke = self.pet_stroke.as_mut().expect("stroke enabled");
        if inside {
            stroke.enter(Point::new(ev.root_x.into(), ev.root_y.into()), ev.time);
        } else {
            stroke.leave(ev.time);
        }
    }

    #[allow(clippy::too_many_arguments)] // The presenter resolves an admitted stroke.
    pub(super) fn stroke_motion(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: geometry::ValidOriginBounds,
        owner_busy: bool,
        event: &MotionNotifyEvent,
        root: u32,
        now: Instant,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<(), HostError> {
        if self.pet_stroke.is_none() {
            return Ok(());
        }
        let genuine = stroke_event(
            event.response_type,
            event.same_screen,
            event.root,
            root,
            held_buttons(event.state),
        );
        if self.has_hand() {
            let inside =
                genuine && self.body_hit(Point::new(event.event_x.into(), event.event_y.into()));
            let at = inside.then(|| Point::new(event.root_x.into(), event.root_y.into()));
            return self.hand_event(at, event.time, true, now);
        }
        if !genuine || !self.stroke_input_ready() {
            self.reset_pet_stroke();
            return Ok(());
        }
        let pixel = Point::new(event.event_x.into(), event.event_y.into());
        let inside = self.body_hit(pixel);
        let intent = self.intent.as_ref().expect("stroke input ready");
        let stroke = self.pet_stroke.as_mut().expect("stroke enabled");
        if !inside {
            stroke.leave(event.time);
            return Ok(());
        }
        let Some((_, middle)) = stroke.motion(
            Point::new(event.root_x.into(), event.root_y.into()),
            intent.pets_by_place().then_some(pixel),
            event.time,
            now,
            intent.pet_terminal(),
            Seek::Start {
                slow: intent.seeks_slow(),
            },
        ) else {
            return Ok(());
        };
        // The one question about this stroke, whatever becomes of it.
        let region = match (presenter, middle) {
            (Some(presenter), Some(at)) => intent.region_of_stroke(presenter, [at.x, at.y])?,
            _ => direct::TouchRegion::Unavailable,
        };
        let directed_pending = self.movement_owner == runtime_movement::MovementOwner::Directed;
        let host = self.semantic_admission(window, bounds, owner_busy);
        if directed_pending {
            if let Some(step) = intent.routine_walk_step().filter(|_| {
                self.confirmation_deadline.is_some()
                    && intent
                        .validate(Command::Pet, ActionOrigin::Stroke, host)
                        .is_ok()
            }) {
                self.pending_pet = Some((step, region));
                return Ok(());
            }
        }
        self.admit_stroke(window, bounds, owner_busy, now, presenter, region)?;
        Ok(())
    }

    fn admit_stroke(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: geometry::ValidOriginBounds,
        owner_busy: bool,
        now: Instant,
        presenter: Option<&dyn direct::Presenter>,
        region: direct::TouchRegion,
    ) -> Result<bool, HostError> {
        self.pending_pet = None;
        let host = self.settled_semantic_admission(window, bounds, owner_busy);
        let mut resolve = direct::reaction_resolver(presenter);
        let stroke = self.pet_stroke.as_mut().expect("stroke enabled");
        let slow = stroke.recognized() == Some(Stroke::Slow);
        let intent = self.intent.as_mut().expect("stroke enabled");
        match intent.admit_stroke(slow, region, host, &mut resolve, crate::clock::now())? {
            AdmitOutcome::Accepted(_) => {
                self.contact = contact::begin(intent, stroke, now);
                self.invalidate_routine();
                Ok(true)
            }
            // Overlays leave the current action, including a routine walk, alone.
            AdmitOutcome::Expressed(_) => {
                self.reset_pet_stroke();
                Ok(true)
            }
            AdmitOutcome::NoOp(_) | AdmitOutcome::Rejected(_) => {
                self.pet_stroke
                    .as_mut()
                    .expect("stroke enabled")
                    .rejected(now);
                Ok(false)
            }
        }
    }

    pub(super) fn service_pending_pet(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: geometry::ValidOriginBounds,
        owner_busy: bool,
        now: Instant,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<bool, HostError> {
        let Some((step, region)) = self.pending_pet else {
            return Ok(false);
        };
        let same_walk = self
            .intent
            .as_ref()
            .and_then(intentional::Intentional::routine_walk_step)
            == Some(step);
        if same_walk
            && self.movement_owner == runtime_movement::MovementOwner::Directed
            && self.confirmation_deadline.is_some()
        {
            return Ok(false);
        }
        self.pending_pet = None;
        let inside = self
            .pet_stroke
            .as_ref()
            .and_then(pet_gesture::PetStroke::fresh_root)
            .is_some_and(|root| {
                let origin = window.confirmed_origin();
                self.body_hit(Point::new(
                    root.x.saturating_sub(origin.x),
                    root.y.saturating_sub(origin.y),
                ))
            });
        if same_walk && inside && self.stroke_input_ready() {
            self.admit_stroke(window, bounds, owner_busy, now, presenter, region)
        } else {
            self.pet_stroke
                .as_mut()
                .expect("stroke enabled")
                .rejected(now);
            Ok(false)
        }
    }

    pub(super) fn apply_safety(&mut self, now: Instant, next_sequence: Option<u64>) -> bool {
        match self.safety.apply(
            self.interaction.active_button().is_some(),
            now,
            next_sequence,
        ) {
            SafetyDecision::NoChange => false,
            SafetyDecision::HoldConfirmed => {
                self.interaction.confirm_button_held();
                false
            }
            SafetyDecision::Cancel => true,
            SafetyDecision::Chord => {
                self.interaction.suppress_observed_chord();
                self.safety.acquired(now);
                self.interaction.confirm_button_held();
                false
            }
        }
    }

    pub(super) fn sync_safety(&mut self, previous: Option<u8>) {
        let active = self.interaction.active_button();
        if active != previous {
            if active.is_some() {
                self.safety.acquired(crate::clock::now());
            } else {
                self.safety.clear();
            }
        }
    }

    pub(super) fn initial_body_hit(
        &self,
        event: &x11rb::protocol::xproto::ButtonPressEvent,
        root: u32,
    ) -> bool {
        let point = Point::new(event.event_x.into(), event.event_y.into());
        event.response_type & 0x80 == 0
            && event.same_screen
            && match &self.direct {
                Some(direct) => event.root == root && direct.extent.contains(point),
                None => self.body_hit(point),
            }
    }
}

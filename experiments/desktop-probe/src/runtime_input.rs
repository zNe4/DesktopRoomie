//! Execution of admitted body presses and gesture safety observations.
//!
//! The owner retains fencing, stale-right/cancel routing and release handling.
//! Native grab ownership and uncertain-reply cleanup stay in the pointer tracker.

use super::*;
use x11rb::protocol::xproto::ButtonPressEvent;

enum NewBodyPress {
    Left,
    Right,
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
        if self
            .intent
            .as_ref()
            .is_some_and(intentional::Intentional::walking)
        {
            self.interrupt_intent("body press")?;
        }
        self.interrupt_ground(window);
        match press {
            NewBodyPress::Left => {
                let origin = query_origin(self, window)?;
                let pointer = Point::new(event.root_x.into(), event.root_y.into());
                if let HostAction::AcquireGrab { time } = self
                    .interaction
                    .handle_left_press_on_body(pointer, true, event.time, origin)
                {
                    self.interrupt_frame_eligibility(now())?;
                    let (status, _) = self
                        .pointer
                        .acquire_with(CaptureOwner::BodyLeft, || grab(window, time))?;
                    if status == GrabStatus::SUCCESS {
                        self.interaction.on_grab_acquired();
                        self.safety.acquired(now());
                        self.final_target = None;
                        println!("[INPUT] Left gesture captured");
                    } else {
                        self.interaction.on_grab_denied();
                        eprintln!("[WARN] Pointer capture denied: {status:?}");
                    }
                }
            }
            NewBodyPress::Right => {
                if self
                    .interaction
                    .handle_right_press_on_body(event.time, true)
                    == HostAction::TrackOpening
                {
                    self.interrupt_frame_eligibility(now())?;
                    self.pointer.track_automatic_right()?;
                    self.safety.acquired(now());
                    println!("[INPUT] Right opening gesture pending");
                }
            }
        }
        Ok(())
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
                self.safety.acquired(Instant::now());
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

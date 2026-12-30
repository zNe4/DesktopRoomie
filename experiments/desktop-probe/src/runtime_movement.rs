//! Host admission and ordinary movement settlement for the physical policy.

use super::*;
use crate::geometry::{Rect, ValidOriginBounds};
use crate::intentional::{ActionOrigin, AdmitOutcome};
use crate::movement::GroundMovement;
use crate::x11::monitors::query_root_size;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum MovementOwner {
    #[default]
    None,
    Drag,
    HeldReturn,
    Gravity,
    Directed,
    /// A flight step, or the release position that starts its clock.
    Flight,
}

const PLACED: &str = "her place is known before the window exists";

impl MovementOwner {
    fn periodic(self) -> bool {
        matches!(self, Self::Gravity | Self::Directed)
    }

    /// One request at a time, confirmed within a deadline nothing renews.
    fn fixed_deadline(self) -> bool {
        self.periodic() || self == Self::Flight
    }
}

pub(super) enum MovementInterruption {
    CancelGesture,
    Flush,
    KeepCoalescing,
}

/// The existing loop-local placement facts borrowed for one layout report.
pub(super) struct LayoutPlacement<'a> {
    pub area: &'a mut Rect,
    pub bounds: &'a mut ValidOriginBounds,
    pub current_desktop: &'a mut u32,
    pub ground_motion: bool,
}

/// Classify the ordinary dispatch path after lifecycle and stale-right
/// routing. The owner keeps a separate conservative lookahead policy.
pub(super) fn movement_interruption(
    event: &Event,
    body: u32,
    right_cancelled: bool,
    layout: bool,
    ground_motion: bool,
    interrupts: bool,
) -> MovementInterruption {
    let body_right = matches!(event, Event::ButtonPress(ev) if ev.event == body && ev.detail == 3);
    let retain_ground = ground_motion
        && (layout || matches!(event, Event::ClientMessage(_) | Event::UnmapNotify(_)));
    if interrupts && (!body_right || right_cancelled) && !retain_ground {
        MovementInterruption::CancelGesture
    } else if matches!(event, Event::MotionNotify(_)) {
        MovementInterruption::KeepCoalescing
    } else {
        MovementInterruption::Flush
    }
}

impl ProbeRuntime {
    /// Refresh the selected output and apply one ordinary layout report. A
    /// redundant report preserves an autonomous request while the live extent
    /// and origin remain safe. Native placement owns correction and fencing.
    pub(super) fn refresh_ordinary_layout(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        root: u32,
        atoms: &x11::monitors::LayoutAtoms,
        selected_monitor: u32,
        mut placement: LayoutPlacement<'_>,
    ) -> Result<(), HostError> {
        let layout = query_desktop_layout(conn, root, atoms, Some(selected_monitor))?;
        // A carry goes on where only a flight must end, as it always has.
        let topology_changed = self.carry.layout(&layout)
            | self.flight_layout_changed(&layout.monitors, || query_root_size(conn, root))?;
        if self.carry.active() || self.flight.is_some() {
            if !topology_changed
                && *placement.area == layout.usable_area()
                && *placement.current_desktop == layout.current_desktop
                && window.verified_visible(conn, layout.current_desktop, atoms.wm_desktop)?
            {
                let confirmed = window.confirmed_origin();
                let actual = self.look_at_window(window, conn, root)?;
                if actual.size() == self.committed_size()?
                    && if self.flight.is_some() {
                        self.flight_expects(window, confirmed, actual.origin())
                    } else {
                        self.carry.owns(window, actual.origin())
                    }
                {
                    return Ok(());
                }
            }
            self.cancel(conn, window, "Held layout interruption")?;
        }
        *placement.area = layout.usable_area();
        let next_bounds = layout.policy.resting(self.committed_size()?)?;
        if self.direct.is_some() {
            self.display.observe_workarea(&layout);
        }
        let placement_changed =
            self.apply_layout_bounds(window, &mut placement, next_bounds, layout.current_desktop);
        if placement_changed {
            self.interrupt_intent("layout changed")?;
        }
        if matches!(
            self.body,
            BodyAvailability::AwaitingMap | BodyAvailability::Unavailable
        ) {
            return Ok(());
        }
        self.interrupt_frame_eligibility(Instant::now())?;
        if !window.verified_visible(conn, *placement.current_desktop, atoms.wm_desktop)? {
            self.native_unavailable(conn, window)?;
        } else if placement.ground_motion && !placement_changed {
            let actual = self.look_at_window(window, conn, root)?;
            if !layout_geometry_safe(actual, self.committed_size()?, placement.bounds) {
                self.placement_snapshot(conn, window, actual, placement.bounds)?;
            }
        } else {
            self.body = BodyAvailability::Validating;
            self.placement(conn, root, window, placement.bounds)?;
        }
        Ok(())
    }

    fn apply_layout_bounds(
        &mut self,
        window: &mut ManagedProbeWindow,
        placement: &mut LayoutPlacement<'_>,
        next_bounds: ValidOriginBounds,
        current_desktop: u32,
    ) -> bool {
        self.observe_routine_bounds(*placement.bounds, next_bounds);
        let changed = placement.update(next_bounds, current_desktop);
        if changed {
            self.interrupt_ground(window);
        }
        changed
    }

    /// Where she is. Every rule that moves her or admits an action starts here.
    pub(super) fn position(&self) -> Point {
        self.world.expect(PLACED).position()
    }

    fn world_mut(&mut self) -> &mut world::World {
        self.world.as_mut().expect(PLACED)
    }

    /// She goes there, and the window is asked to follow. A request that could
    /// not be sent changes nothing.
    pub(super) fn move_window(
        &mut self,
        window: &mut ManagedProbeWindow,
        target: Point,
        send: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        send(window, target)?;
        self.world_mut().decide(target);
        self.late_correction = false;
        Ok(())
    }

    /// The window was seen. While a request is outstanding this says nothing
    /// new about her: she is where she was sent.
    pub(super) fn observed(&mut self, window: &ManagedProbeWindow) {
        if window.in_flight_moves.is_empty() {
            self.world_mut().adopt(window.confirmed_origin());
        }
    }

    /// Forget what is outstanding: she is where she was last seen.
    pub(super) fn settle_window(&mut self, window: &mut ManagedProbeWindow) {
        window.cancel_in_flight_moves();
        self.observed(window);
    }

    /// The one live query of the window that also tells where she is.
    pub(super) fn look_at_window(
        &mut self,
        window: &mut ManagedProbeWindow,
        conn: &impl Connection,
        root: u32,
    ) -> Result<Rect, HostError> {
        let actual = window.query_actual_root_geometry(conn, root)?;
        self.observed(window);
        Ok(actual)
    }

    /// The one checked correction of Show, Here, Recover or Send. With `sent`
    /// the server accepted it. Without, it was too late to send anything.
    pub(super) fn corrected(&mut self, target: Point, sent: Option<Instant>) -> Option<Instant> {
        if sent.is_some() {
            self.world_mut().decide(target);
            self.late_correction = false;
        }
        sent
    }

    /// An operation of the owner has its result. A correction it left unproven
    /// is no request any more. Behind the fence every ordinary move is retired
    /// and the runtime's own correction has a deadline, so only a correction of
    /// that operation can be outstanding. No rule reads the place before input
    /// opens again, which looks at the window first.
    pub(super) fn end_owner_correction(&mut self, window: &mut ManagedProbeWindow) {
        if self.input_fence.blocked
            && self.correction.is_none()
            && !window.in_flight_moves.is_empty()
        {
            self.settle_window(window);
            self.late_correction = true;
        }
    }

    /// Whether a notification of an older place needs a live look, because the
    /// window may really have gone there.
    pub(super) fn verifies_notifications(&self) -> bool {
        self.carry.active()
            || self.carry.released
            || self.flight.is_some()
            || self.unplaced
            || self.late_correction
    }

    /// Finds an observation that was forgotten, while developing. It ends with
    /// the moving window.
    pub(super) fn debug_check_follower(&self, window: &ManagedProbeWindow) {
        debug_assert_eq!(
            self.position(),
            if window.in_flight_moves.is_empty() {
                window.confirmed_origin()
            } else {
                window.requested_origin()
            },
            "the window and her place have parted"
        );
    }

    /// Shared native retirement. Queued notifications may still arrive and are
    /// reconciled by the ordinary window tracker.
    pub(super) fn retire_ordinary_movement(&mut self, window: &mut ManagedProbeWindow) {
        self.carry.released = false;
        self.pending_move = None;
        self.final_target = None;
        self.confirmation_deadline = None;
        self.movement_owner = MovementOwner::None;
        self.settle_window(window);
    }

    pub(super) fn ground_evaluation_needed(&mut self) {
        if let Some(ground) = &mut self.ground {
            ground.request_evaluation();
        }
    }

    pub(super) fn ground_owns_motion(&self) -> bool {
        self.movement_owner.periodic()
            || self.ground.as_ref().is_some_and(GroundMovement::falling)
            || (self
                .intent
                .as_ref()
                .is_some_and(intentional::Intentional::walking)
                && self.input_obligations_settled())
    }

    /// Retire gravity before an admitted press or external placement
    /// interruption without cancelling any gesture, capture or safety state.
    pub(super) fn interrupt_ground(&mut self, window: &mut ManagedProbeWindow) {
        debug_assert!(self.flight.is_none(), "end_flight comes first");
        self.ground_evaluation_needed();
        if self.movement_owner.periodic() {
            self.retire_ordinary_movement(window);
        }
    }

    pub(super) fn ordinary_target_pending(&self, window: &ManagedProbeWindow) -> bool {
        self.final_target.is_some()
            || self.confirmation_deadline.is_some()
            || !window.in_flight_moves.is_empty()
    }

    /// An owner placement confirmed at its exact target: saved, and her home.
    /// Only a completed drag and a landing call this.
    pub(super) fn placed(&mut self, origin: Point) {
        self.unplaced = false;
        if self.preferences.is_some() {
            self.drag_save = Some(origin);
        }
        if let Some(routine) = &mut self.brain.routine {
            routine.placed(origin);
        }
    }

    /// Shared success join for immediate, notified and live-confirmed release
    /// placement, as well as autonomous confirmation.
    pub(super) fn confirm_ordinary_movement(
        &mut self,
        origin: Point,
        now: Instant,
    ) -> Result<(), HostError> {
        let target = self.final_target.take();
        self.confirmation_deadline = None;
        let owner = std::mem::take(&mut self.movement_owner);
        if self.carry.active() {
            self.trace_confirmation(origin, now);
        }
        self.carry.confirmed(owner, now);
        match owner {
            MovementOwner::Drag if target.is_some() => {
                if target == Some(origin) {
                    self.placed(origin);
                }
                if let Some(ground) = &mut self.ground {
                    ground.drag_completed();
                }
            }
            MovementOwner::Gravity => {
                self.ground
                    .as_mut()
                    .expect("gravity owner")
                    .step_confirmed(origin, now);
            }
            MovementOwner::Directed => {
                self.intent
                    .as_mut()
                    .expect("directed owner")
                    .confirmed(origin, now);
            }
            MovementOwner::Flight => self.flight_confirmed(origin, now)?,
            _ => {}
        }
        Ok(())
    }

    pub(super) fn finish_drag_placement(
        &mut self,
        window: &ManagedProbeWindow,
        target: Point,
        now: Instant,
    ) {
        self.movement_owner = if self.flight.is_some() {
            MovementOwner::Flight
        } else if self.carry.draining() {
            MovementOwner::HeldReturn
        } else {
            MovementOwner::Drag
        };
        self.final_target = Some(target);
        if window.in_flight_moves.is_empty() && window.confirmed_origin() == target {
            // Only a landing can fail, and the release only starts a flight.
            self.confirm_ordinary_movement(target, now)
                .expect("a release selects no pose");
        } else {
            self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
        }
    }

    /// A reconciliation mismatch is refusal only with a previously outstanding
    /// ordinary target. Native bookkeeping may already have drained the queue.
    fn ordinary_movement_mismatch(
        &mut self,
        target_was_pending: bool,
        reason: &'static str,
    ) -> Result<(), HostError> {
        self.reset_pet_stroke();
        if target_was_pending {
            if let Some(ground) = &mut self.ground {
                ground.refuse();
            }
        } else {
            self.ground_evaluation_needed();
        }
        self.intent
            .as_mut()
            .map_or(Ok(()), |intent| intent.fail_walk(reason))
    }

    pub(super) fn settle_ordinary_notification(
        &mut self,
        window: &ManagedProbeWindow,
        reconciliation: ConfigureReconciliation,
        target_was_pending: bool,
        now: Instant,
    ) -> Result<Option<&'static str>, HostError> {
        self.observed(window);
        if self.correction.is_some() {
            return Ok(None); // fixed deadline verifies the live position
        }
        match reconciliation {
            ConfigureReconciliation::Confirmed { origin, .. }
                if window.in_flight_moves.is_empty() =>
            {
                if self.final_target.is_some_and(|target| target != origin) {
                    let reason = "final-position mismatch";
                    self.ordinary_movement_mismatch(target_was_pending, reason)?;
                    return Ok(Some(reason));
                }
                self.confirm_ordinary_movement(origin, now)?;
            }
            ConfigureReconciliation::GenuineMismatch {
                requested,
                confirmed,
            } => {
                loud!(
                    Err,
                    "[WARN] WM adjusted movement: requested {requested}, confirmed {confirmed}"
                );
                let reason = "WM movement mismatch";
                self.ordinary_movement_mismatch(target_was_pending, reason)?;
                return Ok(Some(reason));
            }
            // Keep manual coalescing. A gravity step has a fixed ordinary
            // confirmation deadline and no further in-flight requests.
            ConfigureReconciliation::InFlightCatchUp { .. }
                if !self.movement_owner.fixed_deadline() && !self.carry.returning() =>
            {
                self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
            }
            _ => {}
        }
        Ok(None)
    }

    pub(super) fn check_confirmation_timeout_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        now: impl Fn() -> Instant,
        query: impl FnOnce() -> Result<(Point, Size), HostError>,
        release: impl FnOnce(&mut PointerCaptureTracker) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        if self
            .confirmation_deadline
            .is_none_or(|deadline| now() < deadline)
        {
            return Ok(());
        }
        let (live, size) = query()?;
        let rec = window.reconcile_live_snapshot(live, size);
        self.observed(window);
        if matches!(rec, ConfigureReconciliation::Confirmed { .. })
            && self.final_target.is_none_or(|target| target == live)
        {
            self.confirm_ordinary_movement(live, now())?;
        } else {
            loud!(
                Err,
                "[WARN] Movement confirmation mismatch: requested {}, confirmed {live}; cancelling",
                window.requested_origin()
            );
            self.ordinary_movement_mismatch(true, "live confirmation mismatch")?;
            self.cancel_with(window, release)?;
        }
        Ok(())
    }

    pub(super) fn ground_eligible(
        &self,
        window: &ManagedProbeWindow,
        owner_ready: bool,
        owner_busy: bool,
    ) -> bool {
        self.ground.is_some() && self.settled_movement_ready(window, owner_ready, owner_busy)
    }

    pub(super) fn settled_movement_ready(
        &self,
        window: &ManagedProbeWindow,
        owner_ready: bool,
        owner_busy: bool,
    ) -> bool {
        owner_ready
            && !self.paused
            && self.flight.is_none()
            && self.startup.is_none()
            && !owner_busy
            && self.layers.pending().is_none()
            && self.accepts_input()
            && self.input_obligations_settled()
            && !self.ordinary_target_pending(window)
    }

    /// Consume a settled-placement evaluation once. A query can yield to
    /// buffered events or a due host deadline by returning no snapshot.
    pub(super) fn evaluate_ground_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        bounds: &ValidOriginBounds,
        query: impl FnOnce() -> Result<Option<Rect>, HostError>,
        synchronize: impl FnOnce(&mut Self, &mut ManagedProbeWindow, Rect) -> Result<(), HostError>,
        now: impl FnOnce() -> Instant,
    ) -> Result<bool, HostError> {
        if self.paused
            || self.startup.is_some()
            || self.flight.is_some()
            || !self
                .ground
                .as_ref()
                .is_some_and(GroundMovement::needs_evaluation)
        {
            return Ok(false);
        }
        if let Some(actual) = query()? {
            // Existing host placement owns extent failure, native tracking
            // synchronization and any necessary bounds correction.
            synchronize(self, window, actual)?;
            if self.body_input_ready() {
                let here = self.position();
                let ground = self.ground.as_mut().expect("ground mode");
                ground.evaluate(here, *bounds, now());
                if ground.falling() {
                    if self
                        .intent
                        .as_ref()
                        .is_some_and(intentional::Intentional::exiting)
                    {
                        self.clear_overlays();
                    } else {
                        self.reset_intent_standing("ground fall")?;
                    }
                }
            }
        }
        Ok(true)
    }

    /// Only the owner calls this at the settled boundary after event lookahead
    /// and deadline admission. A dispatched request rejoins ordinary movement
    /// confirmation before another movement or presentation can be admitted.
    pub(super) fn service_ground_step_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        now: impl Fn() -> Instant,
        request: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        if self.paused
            || self.startup.is_some()
            || self.flight.is_some()
            || self.ordinary_target_pending(window)
        {
            return Ok(false);
        }
        let here = self.position();
        let Some(target) = self
            .ground
            .as_mut()
            .and_then(|ground| ground.step(here, now()))
        else {
            return Ok(false);
        };
        self.interrupt_frame_eligibility(now())?;
        self.move_window(window, target, request)?;
        self.movement_owner = MovementOwner::Gravity;
        self.final_target = Some(target);
        self.confirmation_deadline = Some(now() + CONFIRMATION_TIMEOUT);
        Ok(true)
    }

    pub(super) fn interrupt_intent(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.forget_hand();
        self.invalidate_routine();
        self.intent
            .as_mut()
            .map_or(Ok(()), |intent| intent.interrupt(reason))
    }

    /// The body is leaving view or moving physically: overlays end at once and
    /// never resume. Ordinary interruptions let them continue.
    pub(super) fn clear_overlays(&mut self) {
        if let Some(intent) = &mut self.intent {
            intent.clear_overlays();
        }
    }

    /// The body is hidden or its display is off: nothing expressive survives,
    /// and she forgets the cursor and the hand.
    pub(super) fn leave_view(&mut self) {
        self.clear_overlays();
        self.cached_cursor = None;
        self.forget_hand();
        if let Some(intent) = &mut self.intent {
            intent.reset_attention();
            intent.reset_touch();
        }
    }

    pub(super) fn reset_intent_standing(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.forget_hand();
        self.invalidate_routine();
        self.intent
            .as_mut()
            .map_or(Ok(()), |intent| intent.reset_standing(reason))
    }

    pub(super) fn service_directed_step_with(
        &mut self,
        window: &mut ManagedProbeWindow,
        now: impl Fn() -> Instant,
        request: impl FnOnce(&mut ManagedProbeWindow, Point) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        if self.paused
            || self.startup.is_some()
            || self.flight.is_some()
            || self.ordinary_target_pending(window)
            || self
                .intent
                .as_ref()
                .is_some_and(intentional::Intentional::has_deferred)
        {
            return Ok(false);
        }
        let here = self.position();
        let Some(target) = self
            .intent
            .as_mut()
            .and_then(|intent| intent.step(here, now()))
        else {
            return Ok(false);
        };
        self.interrupt_frame_eligibility(now())?;
        self.move_window(window, target, request)?;
        self.movement_owner = MovementOwner::Directed;
        self.final_target = Some(target);
        self.confirmation_deadline = Some(now() + CONFIRMATION_TIMEOUT);
        Ok(true)
    }

    pub(super) fn developer_interest(&self, ready: bool) -> (Option<std::os::fd::RawFd>, bool) {
        if !ready
            || self
                .intent
                .as_ref()
                .is_some_and(intentional::Intentional::has_deferred)
        {
            return (None, false);
        }
        self.developer_input
            .as_ref()
            .map_or((None, false), |input| (input.fd(), input.buffered()))
    }

    pub(super) fn semantic_admission(
        &self,
        window: &ManagedProbeWindow,
        bounds: ValidOriginBounds,
        owner_busy: bool,
    ) -> intentional::Admission {
        let directed_pending = self.movement_owner == MovementOwner::Directed;
        let origin = self.position();
        intentional::Admission {
            origin,
            bounds,
            ground: self.ground.is_some(),
            paused: self.paused,
            ready: self.startup.is_none()
                && self.flight.is_none()
                && !owner_busy
                && self.layers.pending().is_none()
                && self.accepts_input()
                && !self.pointer.is_grabbed()
                && self.menu.is_none()
                && self.correction.is_none()
                && self.safety.deadline.is_none()
                && self.safety.observation.is_none()
                && self.pending_move.is_none()
                && (directed_pending
                    || self.input_obligations_settled() && !self.ordinary_target_pending(window))
                && (self.paused
                    || self.ground.as_ref().is_none_or(|ground| {
                        !ground.falling()
                            && (!ground.needs_evaluation() || origin.y == bounds.max_y)
                    }))
                && bounds.contains(origin),
        }
    }

    pub(super) fn settled_semantic_admission(
        &self,
        window: &ManagedProbeWindow,
        bounds: ValidOriginBounds,
        owner_busy: bool,
    ) -> intentional::Admission {
        let mut host = self.semantic_admission(
            window,
            bounds,
            owner_busy || self.movement_owner == MovementOwner::Directed,
        );
        host.ready &= !self.display.reconciling();
        host
    }

    pub(super) fn invalidate_routine(&mut self) {
        if let Some(routine) = &mut self.brain.routine {
            routine.invalidate();
        }
    }

    pub(super) fn observe_routine_bounds(
        &mut self,
        before: ValidOriginBounds,
        after: ValidOriginBounds,
    ) {
        if before != after {
            if let Some(routine) = &mut self.brain.routine {
                routine.bounds_changed();
            }
        }
    }

    pub(super) fn routine_turn(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: ValidOriginBounds,
        desktop: u32,
        owner_busy: bool,
        now: Instant,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<(bool, Option<Instant>), HostError> {
        let host = self.settled_semantic_admission(window, bounds, owner_busy);
        let placement_ready = host.ready && self.interaction.is_idle();
        let size = placement_ready.then(|| self.committed_size()).transpose()?;
        let ground_settled = self
            .ground
            .as_ref()
            .is_none_or(|g| !g.needs_evaluation() && !g.falling());
        let (Some(routine), Some(intent)) = (&mut self.brain.routine, &mut self.intent) else {
            return Ok((false, None));
        };
        if let Some(outcome) = intent.take_routine_terminal() {
            routine.terminal(outcome);
        }
        if placement_ready && (host.paused || ground_settled) {
            routine.settled(desktop, host.origin);
        }
        let (standing, can_change_posture) = intent.routine_choices();
        let (idle_cue_standing, idle_cue_sitting) = intent.routine_cues();
        let facts = size
            .filter(|_| !host.paused && ground_settled && intent.routine_ready())
            .map(|size| autonomy::RoutineFacts {
                origin: host.origin,
                bounds,
                edge: size.width,
                ground: host.ground,
                standing,
                can_change_posture,
                speed: intent.walk_speed(),
                idle_cue_standing,
                idle_cue_sitting,
            });
        let deadline = routine.deadline(facts.as_ref(), now);
        if let Some(facts) = facts
            .as_ref()
            .filter(|_| deadline.is_some_and(|at| now >= at))
        {
            if let Some(command) = routine.decide(facts, now) {
                let mut resolve = direct::reaction_resolver(presenter);
                if let AdmitOutcome::Accepted(id) =
                    intent.admit(command, ActionOrigin::Routine, host, &mut resolve)?
                {
                    routine.accepted(id, command);
                    return Ok((true, None));
                }
            }
            return Ok((false, routine.deadline(Some(facts), now)));
        }
        Ok((false, deadline))
    }

    pub(super) fn pause_movement(
        &mut self,
        window: &mut ManagedProbeWindow,
        paused: bool,
    ) -> Result<(), HostError> {
        self.reset_pet_stroke();
        self.invalidate_routine();
        self.end_flight(window, "movement pause")?;
        if self
            .intent
            .as_ref()
            .is_some_and(|i| i.walking() || i.has_deferred())
        {
            self.interrupt_intent("movement pause")?;
        }
        self.interrupt_ground(window);
        self.paused = paused;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn service_developer_input(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: ValidOriginBounds,
        owner_busy: bool,
    ) -> Result<bool, HostError> {
        self.developer_turn(window, bounds, owner_busy, None, None)
    }
    pub(super) fn developer_turn(
        &mut self,
        window: &ManagedProbeWindow,
        bounds: ValidOriginBounds,
        owner_busy: bool,
        owner: Option<&mut ControlWindow>,
        presenter: Option<&dyn direct::Presenter>,
    ) -> Result<bool, HostError> {
        let host = self.semantic_admission(window, bounds, owner_busy);
        let directed_pending = self.movement_owner == MovementOwner::Directed;
        let (Some(intent), Some(input)) = (&mut self.intent, &mut self.developer_input) else {
            return Ok(false);
        };
        // Deferred and immediate stdin commands resolve only at their final admit.
        let mut resolve = direct::reaction_resolver(presenter);
        if !input.valid() {
            intent.reject_deferred("controller invalidated");
            return Ok(false);
        }
        if intent.has_deferred() {
            if !directed_pending {
                if let Some(command) = intent.take_deferred() {
                    intent.admit(command, ActionOrigin::Developer, host, &mut resolve)?;
                }
                return Ok(true);
            }
            return Ok(false);
        }
        let Some(line) = input.next_line() else {
            return Ok(false);
        };
        match line {
            developer_input::Line::Complete(line) if line == b"layer normal" => {
                if !host.ready || directed_pending || self.display.reconciling() {
                    intentional::reject("stdin", "busy")
                } else if self.preferences.as_ref().is_none_or(|p| p.forced.is_some()) {
                    intentional::reject("stdin", "forced layer or daily controls disabled")
                } else if let Some(owner) = owner {
                    self.local_operation(
                        owner,
                        control::Origin::Character,
                        control::Command::LayerNormal,
                    )?;
                }
            }
            developer_input::Line::Complete(line) => match intentional::Command::parse(&line) {
                Some(command) if directed_pending => {
                    match intent.validate(command, ActionOrigin::Developer, host) {
                        Ok(()) => intent.defer(command),
                        Err(reason) => intentional::reject("stdin", reason),
                    }
                }
                Some(command) => {
                    intent.admit(command, ActionOrigin::Developer, host, &mut resolve)?;
                }
                None => intentional::reject("stdin", "invalid command"),
            },
            developer_input::Line::Unavailable => intentional::reject("stdin", "busy"),
            developer_input::Line::Incomplete => {
                intentional::reject("stdin", "incomplete final line")
            }
            developer_input::Line::Overlong => intentional::reject("stdin", "line too long"),
        }
        Ok(true)
    }
}

impl LayoutPlacement<'_> {
    fn update(&mut self, bounds: ValidOriginBounds, current_desktop: u32) -> bool {
        let changed = bounds != *self.bounds || current_desktop != *self.current_desktop;
        *self.bounds = bounds;
        *self.current_desktop = current_desktop;
        changed
    }
}

fn layout_geometry_safe(actual: Rect, expected: Size, bounds: &ValidOriginBounds) -> bool {
    actual.size() == expected && bounds.contains(actual.origin())
}

#[cfg(test)]
#[path = "probe_tests/ground_movement_tests.rs"]
mod tests;

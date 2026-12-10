//! Host admission and ordinary movement settlement for the physical policy.

use super::*;
use crate::geometry::{Rect, ValidOriginBounds};
use crate::movement::GroundMovement;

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
        *placement.area = layout.usable_area;
        let next_bounds = checked_probe_bounds(*placement.area, self.committed_size()?)?;
        let placement_changed =
            self.apply_layout_bounds(window, &mut placement, next_bounds, layout.current_desktop);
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
            let actual = window.query_actual_root_geometry(conn, root)?;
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
        let changed = placement.update(next_bounds, current_desktop);
        if changed {
            self.interrupt_ground(window);
        }
        changed
    }

    /// Shared native retirement. Queued notifications may still arrive and are
    /// reconciled by the ordinary window tracker.
    pub(super) fn retire_ordinary_movement(&mut self, window: &mut ManagedProbeWindow) {
        self.pending_move = None;
        self.final_target = None;
        self.confirmation_deadline = None;
        self.autonomous_step = false;
        window.cancel_in_flight_moves();
    }

    pub(super) fn ground_evaluation_needed(&mut self) {
        if let Some(ground) = &mut self.ground {
            ground.request_evaluation();
        }
    }

    pub(super) fn ground_owns_motion(&self) -> bool {
        self.autonomous_step || self.ground.as_ref().is_some_and(GroundMovement::falling)
    }

    /// Retire gravity before an admitted press or external placement
    /// interruption without cancelling any gesture, capture or safety state.
    pub(super) fn interrupt_ground(&mut self, window: &mut ManagedProbeWindow) {
        self.ground_evaluation_needed();
        if self.autonomous_step {
            self.retire_ordinary_movement(window);
        }
    }

    pub(super) fn ordinary_target_pending(&self, window: &ManagedProbeWindow) -> bool {
        self.final_target.is_some()
            || self.confirmation_deadline.is_some()
            || !window.in_flight_moves.is_empty()
    }

    /// Shared success join for immediate, notified and live-confirmed release
    /// placement, as well as autonomous confirmation.
    pub(super) fn confirm_ordinary_movement(&mut self, origin: Point, now: Instant) {
        let target = self.final_target.take();
        self.confirmation_deadline = None;
        let autonomous = std::mem::take(&mut self.autonomous_step);
        if let Some(ground) = &mut self.ground {
            if autonomous {
                ground.step_confirmed(origin, now);
            } else if target.is_some() {
                ground.drag_completed();
            }
        }
    }

    pub(super) fn finish_drag_placement(
        &mut self,
        window: &ManagedProbeWindow,
        target: Point,
        now: Instant,
    ) {
        self.final_target = Some(target);
        if window.in_flight_moves.is_empty() && window.confirmed_origin() == target {
            self.confirm_ordinary_movement(target, now);
        } else {
            self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
        }
    }

    /// A reconciliation mismatch is refusal only with a previously outstanding
    /// ordinary target. Native bookkeeping may already have drained the queue.
    pub(super) fn ordinary_movement_mismatch(&mut self, target_was_pending: bool) {
        if target_was_pending {
            if let Some(ground) = &mut self.ground {
                ground.refuse();
            }
        } else {
            self.ground_evaluation_needed();
        }
    }

    pub(super) fn settle_ordinary_notification(
        &mut self,
        window: &ManagedProbeWindow,
        reconciliation: ConfigureReconciliation,
        target_was_pending: bool,
        now: Instant,
    ) -> Option<&'static str> {
        if self.correction.is_some() {
            return None; // fixed deadline verifies the live position
        }
        match reconciliation {
            ConfigureReconciliation::Confirmed { origin, .. }
                if window.in_flight_moves.is_empty() =>
            {
                if self.final_target.is_some_and(|target| target != origin) {
                    self.ordinary_movement_mismatch(target_was_pending);
                    return Some("final-position mismatch");
                }
                self.confirm_ordinary_movement(origin, now);
            }
            ConfigureReconciliation::GenuineMismatch {
                requested,
                confirmed,
            } => {
                eprintln!(
                    "[WARN] WM adjusted movement: requested {requested}, confirmed {confirmed}"
                );
                self.ordinary_movement_mismatch(target_was_pending);
                return Some("WM movement mismatch");
            }
            // Keep manual coalescing. A gravity step has a fixed ordinary
            // confirmation deadline and no further in-flight requests.
            ConfigureReconciliation::InFlightCatchUp { .. } if !self.autonomous_step => {
                self.confirmation_deadline = Some(now + CONFIRMATION_TIMEOUT);
            }
            _ => {}
        }
        None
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
        if matches!(rec, ConfigureReconciliation::Confirmed { .. })
            && self.final_target.is_none_or(|target| target == live)
        {
            self.confirm_ordinary_movement(live, now());
        } else {
            eprintln!(
                "[WARN] Movement confirmation mismatch: requested {}, confirmed {live}; cancelling",
                window.requested_origin()
            );
            self.ordinary_movement_mismatch(true);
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
        self.ground.is_some()
            && owner_ready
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
        if !self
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
                self.ground.as_mut().expect("ground mode").evaluate(
                    actual.origin(),
                    *bounds,
                    now(),
                );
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
        if self.ordinary_target_pending(window) {
            return Ok(false);
        }
        let Some(target) = self
            .ground
            .as_mut()
            .and_then(|ground| ground.step(window.confirmed_origin(), now()))
        else {
            return Ok(false);
        };
        self.interrupt_frame_eligibility(now())?;
        request(window, target)?;
        self.autonomous_step = true;
        self.final_target = Some(target);
        self.confirmation_deadline = Some(now() + CONFIRMATION_TIMEOUT);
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

use crate::diagnostics::Fault;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;

#[cfg(feature = "managed-supervisor-fixture")]
use roomie_worker_supervisor::machine::Failure;

use super::availability::{Decision, Return};
use super::runtime_movement::MovementOwner;
#[cfg(feature = "managed-supervisor-fixture")]
use super::{look_ahead, CpuFallback, FinalFrameAdmission, Kind};
use super::{
    AnimatedCoverage, ControlWindow, FrameHostState, HostError, InputFence, InteractionState,
    ProbeRuntime,
};
use crate::attention::{CursorSample, Gate, Scene};
use crate::body_presentation::{BodyPresentation, BodyProducer, FrameKind};
use crate::direct;
use crate::geometry::{Point, Size, ValidOriginBounds};
use crate::presentation::{FrameProducer, FrameRequest, HitRegion, PreparedFrame};
use crate::x11;
#[cfg(feature = "managed-supervisor-fixture")]
use crate::x11::events::drain_events_bounded;
use crate::x11::monitors::query_desktop_layout;
use crate::x11::pointer::{CaptureOwner, PointerCaptureTracker};
use crate::x11::render::{CoverageCutover, FrameGeometry, Renderer};
use crate::x11::window::ManagedProbeWindow;

/// Native inputs borrowed only for the owner's single due direct turn.
pub(super) struct DirectTurn<'a, 'display> {
    pub conn: &'a x11rb::rust_connection::RustConnection,
    pub root: u32,
    pub atoms: &'a x11::monitors::LayoutAtoms,
    pub selected_monitor: u32,
    pub window: &'a mut ManagedProbeWindow,
    pub owner: &'a mut ControlWindow,
    pub bounds: &'a ValidOriginBounds,
    pub target: direct::NativeTarget<'display>,
    pub presenter: &'a mut dyn direct::Presenter,
}

impl ProbeRuntime {
    /// Run one already-admitted direct branch. Checked native reads can buffer
    /// events or cross a deadline. Preserve their re-admission points and return
    /// through the caller's owner turn on success, yield or error.
    pub(super) fn service_admitted_direct_turn(
        &mut self,
        turn: DirectTurn<'_, '_>,
        now: Instant,
        host_deadline: Option<Instant>,
        movement_deadline: Option<Instant>,
        direct_startup_deadline: &mut Option<Instant>,
        buffered_event: &mut Option<(Event, u64)>,
    ) -> Result<(), HostError> {
        let DirectTurn {
            conn,
            root,
            atoms,
            selected_monitor,
            window,
            owner,
            bounds,
            target,
            presenter,
        } = turn;
        let state = self.direct.as_ref().unwrap();
        let gate = !state.prepared
            || (!state.has_completed_sample()
                && (state.expired(now)
                    || state.startup_sample_deadline.is_some() && state.poll_at(now).is_none()
                    || state.surface_retry_pending()));
        if gate {
            if self.display_check(conn, window, true, None)? {
                return Ok(());
            }
            if let Some(event) = conn.poll_for_event_with_sequence()? {
                *buffered_event = Some(event);
                return Ok(());
            }
            if direct_recheck_due(
                Instant::now(),
                host_deadline,
                movement_deadline,
                *direct_startup_deadline,
            ) {
                return Ok(());
            }
        }
        let state = self.direct.as_mut().expect("direct state");
        let mut force = false;
        if !state.prepared {
            let mut capture = state.initial_capture();
            if self.intent_options.semantics {
                capture = capture.with_selection(direct::Selection::default());
            }
            direct::call("setup", || presenter.prepare(target, capture))?;
            if self.intent_options.semantics {
                let capabilities = direct::call("capabilities", || {
                    presenter
                        .capabilities()
                        .ok_or_else(|| "Presenter does not support requested semantics".into())
                })?;
                capabilities.validate()?;
                direct::quiet_if_by_place(Some(&capabilities));
                if !capabilities.strokes() {
                    self.pet_stroke = None;
                }
                let size = target.extent.size();
                capabilities.validate_pins(size)?;
                let speed = capabilities.speed(
                    target.extent.size().width,
                    self.intent_options.speed_multiplier,
                    self.movement_period,
                )?;
                // Owner-supplied reaction seed, mirroring the routine seed.
                let reaction_seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(u64::from(target.window), |t| t.as_nanos() as u64)
                    .rotate_left(17);
                self.brain.seed_held(reaction_seed);
                self.intent = Some(
                    crate::intentional::Intentional::new(
                        speed,
                        self.movement_period,
                        capabilities,
                        reaction_seed,
                    )
                    .with_transitions(self.intent_options.transition_duration),
                );
            }
            state.prepared(capture, Instant::now());
            force = true;
        } else if state.has_completed_sample() {
            let body = window.window;
            self.apply_direct_sample_with(
                Instant::now,
                |region| x11::shape::restore_direct_input_shape(conn, body, region),
                |runtime| runtime.fence_visibility_input(conn, window),
            )?;
        } else if state.poll_at(now).is_some_and(|deadline| now >= deadline) {
            let began = Instant::now();
            if !gate && state.expired(began) {
                return Ok(());
            }
            let overdue = state.expired(began);
            let sample = direct::call("alpha poll", || presenter.poll_alpha())?;
            let returned = Instant::now();
            force = state.expired(returned) || super::availability::exceptional(began, returned);
            let decision = match state.note_poll(sample, returned) {
                Ok(()) => Decision::Complete,
                Err(e) if overdue || state.startup_sample_deadline.is_some() => return Err(e),
                Err(e) => Decision::Expired(e),
            };
            self.display.pending = Some(Return {
                began,
                returned,
                opportunity: None,
                stop: None,
                decision,
            });
        } else if let Some(deadline) = state.startup_sample_deadline {
            owner.verify_startup_ownership(conn)?;
            if let Some(event) = conn.poll_for_event_with_sequence()? {
                *buffered_event = Some(event);
                return Ok(());
            }
            let now = Instant::now();
            if host_deadline.is_some_and(|deadline| now >= deadline) {
                return Ok(());
            }
            if now >= deadline {
                return Err("Direct initial map exceeded the startup sampling deadline".into());
            }
            let sequence = window.map(conn)?;
            *direct_startup_deadline = Some(Instant::now() + Duration::from_secs(5));
            state.startup_sample_deadline = None;
            self.arm_map_input_sync(sequence);
            loud!(Out, "[DIRECT] Initial MapWindow checked at {now:?}");
        } else {
            let redraw = state.redraw_at().is_some_and(|deadline| now >= deadline);
            if redraw || state.surface_retry_pending() {
                let desktop = match query_desktop_layout(conn, root, atoms, Some(selected_monitor))
                {
                    Ok(layout) => {
                        let changed = self.carry.layout(&layout)
                            && (self.carry.active() || self.flight.is_some());
                        if changed
                            || (self.flight.as_ref())
                                .is_some_and(|f| f.monitors_changed(&layout.monitors))
                        {
                            self.cancel(conn, window, "changed layout during redraw")?;
                            return Ok(());
                        }
                        self.display.observe_workarea(&layout);
                        layout.current_desktop
                    }
                    Err(e) => {
                        return if self.defer_layout_loss(conn, window, &e)? {
                            Ok(())
                        } else {
                            Err(e)
                        }
                    }
                };
                if !window.verified_visible(conn, desktop, atoms.wm_desktop)? {
                    self.native_unavailable(conn, window)?;
                    return Ok(());
                }
                let confirmed = window.confirmed_origin();
                let extent = state.extent.size();
                let actual = self.look_at_window(window, conn, root)?;
                if actual.size() != extent {
                    self.invalidate_frame_and_fence(conn, window);
                    return Err(Fault::BodyResized.attach("Direct presentation body resized"));
                }
                if self.flight.is_some() {
                    if !self.flight_expects(window, confirmed, actual.origin()) {
                        self.cancel(conn, window, "unexpected flight position")?;
                        self.placement(conn, root, window, bounds)?;
                        return Ok(());
                    }
                } else if !bounds.contains(actual.origin())
                    && !self.carry.owns(window, actual.origin())
                {
                    if self.carry.active() {
                        self.cancel(conn, window, "unexpected overhang")?;
                    }
                    self.placement(conn, root, window, bounds)?;
                    return Ok(());
                }
            }
            // The reply can take a while and can bring events with it, so this
            // comes before the turn is admitted once more.
            if !redraw {
                self.sense_cursor(|| x11::pointer::root_cursor_position(conn, root))?;
            }
            if let Some(event) = conn.poll_for_event_with_sequence()? {
                *buffered_event = Some(event);
                return Ok(());
            }
            if self.display_check(conn, window, false, None)? {
                return Ok(());
            }
            let scene = self.attention_scene(window.confirmed_origin(), target.extent.size());
            let state = self.direct.as_mut().unwrap();
            let began = Instant::now();
            if direct_recheck_due(
                began,
                host_deadline,
                movement_deadline,
                *direct_startup_deadline,
            ) {
                return Ok(());
            }
            let scheduled = if redraw {
                None
            } else {
                let (elapsed, delta, period) = self.frame_timing.direct_times(began)?;
                let delta = if self.display.first_step {
                    delta.min(period)
                } else {
                    delta
                };
                let admission = match state.step(elapsed, delta, period) {
                    Err(e) if e.is::<direct::RecoveryExpired>() => {
                        self.display.pending = Some(Return {
                            began,
                            returned: began,
                            opportunity: None,
                            stop: None,
                            decision: Decision::Expired(e),
                        });
                        self.display_check(conn, window, true, None)?;
                        return self.return_lookahead(conn, buffered_event);
                    }
                    result => result?,
                };
                let Some(step) = admission else {
                    let skipped = self.frame_timing.finish_direct_opportunity(None, began)?;
                    state.note_lattice_skips(skipped);
                    state.note_coverage_hold();
                    return Ok(());
                };
                let mut step = step;
                if let Some(intent) = &mut self.intent {
                    let pose_time = step.pose.pose_time();
                    let selection = crate::held::stage(
                        intent,
                        self.carry.drag,
                        target.extent.size(),
                        period,
                        pose_time,
                        step.delta,
                        elapsed,
                    )?;
                    let selection = intent.attend(selection, pose_time, step.delta, &scene)?;
                    let hand = crate::contact::hand(&self.contact);
                    let canvas = scene.canvas();
                    let selection =
                        intent.touched(selection, pose_time, step.delta, hand, canvas)?;
                    step.pose = step.pose.with_selection(selection);
                }
                Some((step, elapsed))
            };
            if scheduled.is_some() {
                state.note_scheduled_attempt();
            }
            let outcome = direct::call("present", || {
                presenter.present(scheduled.map(|(step, _)| step))
            })?;
            let returned = Instant::now();
            note_drawn(&mut self.cached_cursor, &outcome);
            let opportunity = scheduled.map(|(step, elapsed)| {
                (!step.delta.is_zero() && matches!(&outcome, direct::Present::Returned(Some(_))))
                    .then_some(elapsed)
            });
            let decision = match outcome {
                direct::Present::Retry => Decision::Retry(scheduled.is_some()),
                returned_pose => {
                    if let Some(intent) = &self.intent {
                        let selection =
                            (scheduled.as_ref()).and_then(|(step, _)| step.pose.selection());
                        if let Some(shown) = selection {
                            state.tell(intent.telling(&shown));
                        }
                    }
                    state.finish_present(returned_pose, scheduled, began, returned)?;
                    if opportunity.flatten().is_some() {
                        self.display.first_step = false;
                        if let (Some(intent), Some((step, _))) = (&mut self.intent, scheduled) {
                            intent.returned(
                                step.pose.selection().expect("semantic step"),
                                step.pose.pose_time(),
                                returned,
                            )?;
                        }
                    }
                    Decision::Complete
                }
            };
            force = matches!(decision, Decision::Retry(_))
                || state.expired(returned)
                || super::availability::exceptional(began, returned)
                || state.recovery_due(self.frame_timing.elapsed_at(returned)?);
            self.display.pending = Some(Return {
                began,
                returned,
                opportunity,
                stop: None,
                decision,
            });
        }
        if self
            .display
            .pending
            .as_ref()
            .is_some_and(|r| r.opportunity.is_some())
        {
            self.retarget_grip();
        }
        self.display_check(conn, window, force, None)?;
        // Return through the owner event/deadline path before any
        // completed alpha is applied or another GPU call is admitted.
        self.return_lookahead(conn, buffered_event)
    }

    /// Ask where the cursor is, if her next frame can use it and no earlier
    /// attempt at that frame has asked. A character without attention never
    /// gets here with anything to ask.
    pub(super) fn sense_cursor(
        &mut self,
        query: impl FnOnce() -> Result<CursorSample, HostError>,
    ) -> Result<(), HostError> {
        let usable = self.attention_gate() == Gate::Open
            && self
                .intent
                .as_ref()
                .is_some_and(crate::intentional::Intentional::senses_cursor);
        if usable && self.cached_cursor.is_none() {
            self.cached_cursor = Some(query()?);
        }
        Ok(())
    }

    pub(super) fn attention_scene(&self, origin: Point, size: Size) -> Scene {
        Scene {
            origin,
            size,
            gate: self.attention_gate(),
            cursor: self.cached_cursor,
        }
    }

    fn attention_gate(&self) -> Gate {
        match self.interaction.state() {
            InteractionState::Dragging { .. } => Gate::Cut,
            InteractionState::RightPressed { .. } | InteractionState::MenuOpen { .. } => {
                Gate::Closed
            }
            _ => Gate::Open,
        }
    }

    pub(super) fn frame_eligible(&self, window: &ManagedProbeWindow, owner_busy: bool) -> bool {
        if let Some(direct) = &self.direct {
            return direct.presented
                && !direct.retiring()
                && self.direct_interaction_admitted(window, owner_busy, true);
        }
        frame_host_state!(self).permits_frame(owner_busy, window.in_flight_moves.is_empty())
            && self.body_input_ready()
            && !self.pointer.is_grabbed()
    }

    pub(super) fn apply_direct_sample_with(
        &mut self,
        now: impl Fn() -> Instant,
        install: impl FnOnce(&HitRegion) -> Result<u64, HostError>,
        fence: impl FnOnce(&mut Self) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        let direct = self.direct.as_mut().unwrap();
        let startup = direct.startup_sample_deadline.is_some();
        let result = direct.apply_sample(now, |region| {
            if !startup {
                install(region)?;
            }
            // Ordinary coverage changes preserve the input fence sequence.
            Ok(())
        });
        if result.is_err() {
            self.invalidate_frame_and_fence_with(fence);
        }
        result
    }

    pub(super) fn direct_interaction_admitted(
        &self,
        window: &ManagedProbeWindow,
        owner_busy: bool,
        keep_clock_running: bool,
    ) -> bool {
        if owner_busy
            || self.layers.pending().is_some()
            || !self.body_input_ready()
            || self.display.reconciling()
            || self.pointer.has_transition_release_debt()
            || self.correction.is_some()
            || self.carry.repair
        {
            return false;
        }
        if self.carry.returning() || self.flight.is_some() {
            return self.return_ready(window);
        }
        if self.final_target.is_some() || self.movement_owner != MovementOwner::None {
            return false;
        }
        let interaction = self.interaction.state();
        if matches!(
            interaction,
            InteractionState::Idle | InteractionState::SuppressedUntilRelease { .. }
        ) {
            return self.input_obligations_settled() && window.in_flight_moves.is_empty();
        }
        let dragging = matches!(interaction, InteractionState::Dragging { .. });
        if (!keep_clock_running && self.safety.observation.is_some())
            || (self.pending_move.is_some() && !(keep_clock_running && dragging))
            || (!dragging && self.ordinary_target_pending(window))
        {
            return false;
        }
        match (interaction, self.pointer.owner()) {
            (
                InteractionState::LeftPressed { .. } | InteractionState::Dragging { .. },
                Some(CaptureOwner::BodyLeft),
            )
            | (InteractionState::RightPressed { .. }, Some(CaptureOwner::OpeningRight)) => {
                self.menu.is_none()
            }
            (
                InteractionState::MenuOpen { .. },
                Some(CaptureOwner::Menu { window, generation }),
            ) => self.menu.as_ref().is_some_and(|popup| {
                window == popup.window
                    && window == popup.input.window
                    && generation == popup.input.generation
                    && generation == self.menu_generation
            }),
            _ => false,
        }
    }

    pub(super) fn refresh_frame_eligibility(
        &mut self,
        now: Instant,
        window: &ManagedProbeWindow,
        owner_busy: bool,
    ) -> Result<(), HostError> {
        self.refresh_frame_host_eligibility(now, window, owner_busy)?;
        #[cfg(feature = "managed-supervisor-fixture")]
        self.update_managed_opportunity(now, false)?;
        Ok(())
    }

    fn refresh_frame_host_eligibility(
        &mut self,
        now: Instant,
        window: &ManagedProbeWindow,
        owner_busy: bool,
    ) -> Result<(), HostError> {
        let eligible = self.frame_eligible(window, owner_busy);
        if let Some(ret) = &mut self.display.pending {
            if !eligible {
                ret.stop.get_or_insert(now);
            }
            return Ok(());
        }
        self.frame_timing.update_eligibility(now, eligible)?;
        #[cfg(feature = "managed-supervisor-fixture")]
        if let Some(managed) = &mut self.managed {
            managed.set_eligible_at(eligible, Some(now))?;
        }
        Ok(())
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    fn update_managed_opportunity(
        &mut self,
        now: Instant,
        observed_live: bool,
    ) -> Result<(), HostError> {
        let Some(managed) = &self.managed else {
            return Ok(());
        };
        if self.cpu_fallback.selected() {
            return Ok(());
        }
        let outcome = managed.outcome();
        if observed_live && self.cpu_fallback_enabled && self.frames.committed().is_some() {
            if let Some(reason) = outcome.failure.filter(|reason| *reason != Failure::Clock) {
                self.frame_timing.update_opportunity(now, true)?;
                let session = outcome.session;
                self.cpu_fallback = CpuFallback::Selected { session, reason };
                loud!(
                    Err,
                    "[MANAGED] CPU fallback selected: session={session}, reason={reason:?}"
                );
                return Ok(());
            }
        }
        self.frame_timing
            .update_opportunity(now, managed.can_request())
    }

    pub(super) fn interrupt_frame_eligibility(&mut self, now: Instant) -> Result<(), HostError> {
        #[cfg(feature = "managed-supervisor-fixture")]
        if let Some(managed) = &mut self.managed {
            managed.set_eligible_at(false, Some(now))?;
        }
        if let Some(ret) = &mut self.display.pending {
            ret.stop.get_or_insert(now);
            return Ok(());
        }
        self.frame_timing.update_eligibility(now, false)
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    fn observe_managed(
        &mut self,
        mut now: impl FnMut() -> Instant,
    ) -> Result<Option<Instant>, HostError> {
        let Some(managed) = &mut self.managed else {
            return Ok(None);
        };
        if self.cpu_fallback.selected() && managed.outcome().reaped {
            return Ok(None);
        }
        managed.observe(&mut now)?;
        Ok(Some(now()))
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    pub(super) fn progress_managed(
        &mut self,
        now: impl FnMut() -> Instant,
        duration_deadline: Option<Instant>,
    ) -> Result<(), HostError> {
        if let Some(observed) = self.observe_managed(now)? {
            self.update_managed_opportunity(
                observed,
                duration_deadline.is_none_or(|deadline| observed < deadline),
            )?;
        }
        Ok(())
    }

    #[cfg(feature = "managed-supervisor-fixture")]
    pub(super) fn progress_before_event_batch<T>(
        &mut self,
        now: impl FnMut() -> Instant,
        duration_deadline: Option<Instant>,
        buffered: &mut Option<T>,
        peek: impl FnMut() -> Result<Option<T>, HostError>,
    ) -> Result<Vec<T>, HostError> {
        let observed = self.observe_managed(now)?;
        let batch = drain_events_bounded(buffered, 64, peek)?;
        if let Some(observed) = observed {
            self.update_managed_opportunity(
                observed,
                duration_deadline.is_none_or(|deadline| observed < deadline),
            )?;
        }
        Ok(batch)
    }

    /// The owner calls this only at the existing safe presentation boundary.
    /// Both observations also run through this method with checked test transport.
    #[cfg(feature = "managed-supervisor-fixture")]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn managed_presentation_turn<P, T>(
        &mut self,
        window: &mut ManagedProbeWindow,
        presentation: &mut BodyPresentation<P>,
        duration_deadline: Option<Instant>,
        owner_busy: impl Fn() -> bool,
        control_deadline: impl Fn() -> Option<Instant>,
        now: impl FnMut() -> Instant,
        buffered: &mut Option<T>,
        mut peek: impl FnMut() -> Result<Option<T>, HostError>,
        publish: impl FnOnce(
            &mut FrameGeometry,
            &FrameRequest,
            PreparedFrame<Vec<u8>>,
            &mut InputFence,
            &mut PointerCaptureTracker,
            &mut FinalFrameAdmission<'_>,
        ) -> Result<x11::render::PreparedPublication, HostError>,
        fence: impl FnOnce(&mut Self, &mut ManagedProbeWindow) -> Result<(), HostError>,
    ) -> Result<bool, HostError>
    where
        P: FrameProducer<Payload = Vec<u8>>,
        P::Error: Into<HostError>,
    {
        let clock = std::cell::RefCell::new(now);
        let now = || (clock.borrow_mut())();
        let managed = self.managed.as_mut().expect("selected managed fixture");
        if managed.immediate() {
            return Ok(false);
        }
        managed.observe(now)?;
        let empty = look_ahead(buffered, &mut peek)?;
        let observed = now();
        self.refresh_frame_host_eligibility(observed, window, owner_busy())?;
        self.update_managed_opportunity(
            observed,
            duration_deadline.is_none_or(|deadline| observed < deadline),
        )?;
        if self.cpu_fallback.selected() {
            return Ok(false);
        }
        let eligible = self.frame_eligible(window, owner_busy());
        let managed = self.managed.as_mut().expect("selected managed fixture");
        if !empty
            || !eligible
            || !managed.drained()
            || !managed.healthy()
            || frame_host_state!(self)
                .deadline(duration_deadline)
                .into_iter()
                .chain(control_deadline())
                .any(|deadline| observed >= deadline)
        {
            return Ok(false);
        }
        if let Some(ready) = managed.ready() {
            if observed >= ready.deadline || !self.frames.matches_request(&ready.request) {
                let identity = ready.identity;
                let kind = if observed >= ready.deadline {
                    Kind::Expired
                } else {
                    Kind::Stale
                };
                managed.record(kind, Some(identity), Some(observed));
                managed.take_ready();
                self.frame_timing
                    .update_opportunity(observed, managed.can_request())?;
                return Ok(false);
            }
        } else {
            if managed.can_request() && self.frame_timing.due(observed) {
                let request = presentation.frame_request(
                    FrameKind::Scheduled,
                    &self.frames,
                    &mut self.frame_timing,
                    || observed,
                )?;
                self.frame_timing.consume_opportunity(observed);
                managed.admit(request, observed)?;
                self.frame_timing
                    .update_opportunity(observed, managed.can_request())?;
            }
            return Ok(false);
        }

        let mut managed = self.managed.take().expect("selected managed fixture");
        managed.select_evidence();
        let ready = managed.take_ready().expect("ready candidate checked");
        let identity = ready.identity;
        let mut native_committed = false;
        let mut fence_needed = false;
        let result = self.publish_prepared_with(
            ready.request,
            ready.frame,
            eligible,
            now,
            |frames, request, frame, input, pointer, host| {
                let publication = publish(
                    frames,
                    request,
                    frame,
                    input,
                    pointer,
                    &mut |geometry, cutover| {
                        managed.observe(now)?;
                        let empty = look_ahead(buffered, &mut peek)?;
                        let observed = now();
                        let accepted = empty
                            && managed.drained()
                            && managed.healthy()
                            && host.permits_frame(owner_busy(), window.in_flight_moves.is_empty())
                            && cutover.is_some_and(CoverageCutover::input_ready_for_admission)
                            && geometry.matches_request(request)
                            && host
                                .deadline(duration_deadline)
                                .into_iter()
                                .chain(control_deadline())
                                .all(|deadline| observed < deadline)
                            && observed < ready.deadline;
                        managed.record(
                            if accepted {
                                Kind::Admitted
                            } else if observed >= ready.deadline {
                                Kind::RefusedExpired
                            } else {
                                Kind::Refused
                            },
                            Some(identity),
                            Some(observed),
                        );
                        Ok(accepted)
                    },
                );
                native_committed = matches!(
                    publication,
                    Ok(x11::render::PreparedPublication::Committed(_))
                );
                publication
            },
            |_| {
                fence_needed = true;
                Ok(())
            },
        );
        if native_committed {
            if managed.evidence.is_some() {
                managed.record(Kind::Committed, Some(identity), Some(now()));
            }
            if !matches!(result, Ok(true)) || !self.body_input_ready() {
                managed.record(Kind::Unusable, Some(identity), None);
                if let Some(capture) = &mut managed.evidence {
                    capture.fail("native commitment did not restore usable input and timing");
                }
            }
        } else {
            managed.record(
                if result.is_ok() {
                    Kind::Skipped
                } else {
                    Kind::PublicationFailed
                },
                Some(identity),
                None,
            );
            if let Some(capture) = &mut managed.evidence {
                capture.discard();
            }
        }
        self.managed = Some(managed);
        if fence_needed {
            if let Err(cleanup) = fence(self, window) {
                failed!(Err, "[INPUT] Frame authority safety cleanup", &cleanup);
            }
        }
        let committed = result?;
        if !committed {
            let observed = now();
            self.update_managed_opportunity(
                observed,
                duration_deadline.is_none_or(|deadline| observed < deadline),
            )?;
        }
        Ok(committed)
    }

    pub(super) fn frame_tick_ready(
        &mut self,
        now: Instant,
        window: &ManagedProbeWindow,
        owner_busy: bool,
        host_deadline: Option<Instant>,
    ) -> Result<bool, HostError> {
        self.refresh_frame_eligibility(now, window, owner_busy)?;
        Ok(self.frame_timing.due(now) && host_deadline.is_none_or(|deadline| now < deadline))
    }

    pub(super) fn present_frame(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        renderer: &Renderer,
        presentation: &mut BodyPresentation<BodyProducer>,
        kind: FrameKind,
        owner_busy: bool,
    ) -> Result<(), HostError> {
        let eligible = self.frame_eligible(window, owner_busy);

        let body = window.window;
        let limit = self.animated_shape_limit;
        self.present_frame_with(
            presentation,
            kind,
            eligible,
            Instant::now,
            |frames, request, frame, input, pointer| {
                let mut coverage = limit.map(|maximum_request_bytes| AnimatedCoverage {
                    input,
                    pointer,
                    maximum_request_bytes,
                    set_input: |rectangles| {
                        x11::shape::set_body_input_rectangles(conn, body, rectangles)
                    },
                    release: || x11::pointer::ungrab_pointer(conn, x11rb::CURRENT_TIME),
                });
                renderer.present(
                    conn,
                    body,
                    frames,
                    request,
                    frame,
                    coverage
                        .as_mut()
                        .map(|policy| policy as &mut dyn CoverageCutover),
                )
            },
            |runtime| runtime.fence_visibility_input(conn, window),
        )
    }

    pub(super) fn present_frame_with<P>(
        &mut self,
        presentation: &mut BodyPresentation<P>,
        kind: FrameKind,
        eligible: bool,
        mut now: impl FnMut() -> Instant,
        publish: impl FnOnce(
            &mut FrameGeometry,
            &FrameRequest,
            PreparedFrame<Vec<u8>>,
            &mut InputFence,
            &mut PointerCaptureTracker,
        ) -> Result<Option<u64>, HostError>,
        fence: impl FnOnce(&mut Self) -> Result<(), HostError>,
    ) -> Result<(), HostError>
    where
        P: FrameProducer<Payload = Vec<u8>>,
        P::Error: Into<HostError>,
    {
        let (request, frame) =
            match presentation.prepare_with(kind, &self.frames, &mut self.frame_timing, &mut now) {
                Ok(candidate) => candidate,
                Err(error) => return self.finish_frame_publication_with(Err(error), fence),
            };
        self.publish_prepared_with(
            request,
            frame,
            eligible,
            now,
            |frames, request, frame, input, pointer, _| {
                publish(frames, request, frame, input, pointer)
                    .map(x11::render::PreparedPublication::Committed)
            },
            fence,
        )?;
        #[cfg(feature = "managed-supervisor-fixture")]
        if kind == FrameKind::Scheduled {
            if let CpuFallback::Selected { session, reason } = self.cpu_fallback {
                self.cpu_fallback = CpuFallback::Committed { session, reason };
                loud!(Err,
                    "[MANAGED] First scheduled CPU fallback commit: session={session}, reason={reason:?}"
                );
            }
        }
        Ok(())
    }

    /// Accept an already prepared candidate with its original owner request.
    /// Async callers must consume D1 ready and finish this call in the same
    /// owner turn, supplying current eligibility at the renderer admission seam.
    pub(super) fn publish_prepared_with(
        &mut self,
        request: FrameRequest,
        frame: PreparedFrame<Vec<u8>>,
        eligible: bool,
        now: impl FnMut() -> Instant,
        publish: impl FnOnce(
            &mut FrameGeometry,
            &FrameRequest,
            PreparedFrame<Vec<u8>>,
            &mut InputFence,
            &mut PointerCaptureTracker,
            &FrameHostState<'_>,
        ) -> Result<x11::render::PreparedPublication, HostError>,
        fence: impl FnOnce(&mut Self) -> Result<(), HostError>,
    ) -> Result<bool, HostError> {
        let mut committed = false;
        let mut enabling_sequence = None;
        let host = frame_host_state!(self);
        let result = self.frame_timing.publish_with(&request, eligible, now, || {
            match publish(
                &mut self.frames,
                &request,
                frame,
                &mut self.input_fence,
                &mut self.pointer,
                &host,
            )? {
                x11::render::PreparedPublication::Skipped => Ok(false),
                x11::render::PreparedPublication::Committed(sequence) => {
                    enabling_sequence = sequence;
                    committed = true;
                    Ok(true)
                }
            }
        });
        // A timing error after Commit has no Publication uncertainty. Revoke
        // explicitly and keep changed input blocked until timing also succeeds.
        if result.is_err() && committed {
            self.invalidate_frame_and_fence_with(fence);
            return result.map(|_| false);
        }
        self.finish_frame_publication_with(result, fence)?;
        if let Some(sequence) = enabling_sequence {
            self.input_fence.enabled_after = Some(sequence);
            self.input_fence.blocked = false;
        }
        Ok(committed)
    }

    pub(super) fn finish_frame_publication_with(
        &mut self,
        result: Result<(), HostError>,
        fence: impl FnOnce(&mut Self) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        if result.is_err() && self.frames.publication_uncertain() {
            self.invalidate_frame_and_fence_with(fence);
        }
        result
    }
}

/// Any returned step is a drawn frame and ends its sample, used or not. A
/// refusal, a yield, a skipped turn and a redraw keep it.
pub(super) fn note_drawn(cached: &mut Option<CursorSample>, outcome: &direct::Present) {
    if matches!(outcome, direct::Present::Returned(Some(_))) {
        *cached = None;
    }
}

/// Only used after the native reads and event poll of a recurring direct turn.
fn direct_recheck_due(
    began: Instant,
    host: Option<Instant>,
    movement: Option<Instant>,
    startup: Option<Instant>,
) -> bool {
    host.into_iter()
        .chain(movement)
        .chain(startup)
        .any(|deadline| began >= deadline)
}

#[cfg(test)]
mod direct_turn_tests {
    use super::*;

    #[test]
    fn a_fresh_direct_readmission_rejects_each_due_deadline() {
        let began = Instant::now();
        let future = Some(began + Duration::from_millis(1));
        assert!(!direct_recheck_due(began, None, future, future));
        assert!(direct_recheck_due(began, Some(began), future, future));
        assert!(direct_recheck_due(began, future, Some(began), future));
        assert!(direct_recheck_due(began, future, future, Some(began)));
    }

    #[test]
    fn admitted_direct_turn_preserves_startup_fencing_yield_and_owner_return() {
        let src = include_str!("runtime_presentation.rs");
        let helper = src
            .split("fn service_admitted_direct_turn(")
            .nth(1)
            .unwrap()
            .split("fn frame_eligible(")
            .next()
            .unwrap();
        let initial_map = helper
            .split("else if let Some(deadline) = state.startup_sample_deadline")
            .nth(1)
            .unwrap();
        let map = initial_map.find("window.map(conn)?").unwrap();
        let ownership = initial_map
            .find("owner.verify_startup_ownership(conn)?")
            .unwrap();
        let poll = initial_map
            .find("conn.poll_for_event_with_sequence()?")
            .unwrap();
        let sampling = initial_map
            .find("Direct initial map exceeded the startup sampling deadline")
            .unwrap();
        let new_deadline = initial_map
            .find("Some(Instant::now() + Duration::from_secs(5))")
            .unwrap();
        let sync = initial_map
            .find("self.arm_map_input_sync(sequence)")
            .unwrap();
        assert!(
            ownership < poll
                && poll < sampling
                && sampling < map
                && map < new_deadline
                && new_deadline < sync
        );
        assert!(!initial_map[..map].contains("invalidate_frame_and_fence"));

        let redraw = &initial_map[sync..];
        let fence = redraw
            .find("self.invalidate_frame_and_fence(conn, window)")
            .unwrap();
        let resize = redraw.find("Direct presentation body resized").unwrap();
        let poll = redraw.find("conn.poll_for_event_with_sequence()?").unwrap();
        let fresh = redraw.find("let began = Instant::now()").unwrap();
        let recheck = redraw.find("direct_recheck_due(").unwrap();
        assert!(fence < resize && resize < poll && poll < fresh && fresh < recheck);
        let hold = &redraw[redraw.find("state.note_coverage_hold()").unwrap()..];
        assert!(
            hold.find("return Ok(());").unwrap()
                < hold
                    .find("self.return_lookahead(conn, buffered_event)")
                    .unwrap()
        );
        assert!(
            hold.find("state.finish_present(").unwrap()
                < hold
                    .find("self.return_lookahead(conn, buffered_event)")
                    .unwrap()
        );
        let root = include_str!("lib.rs");
        let dispatch = &root[root.find("runtime.service_admitted_direct_turn(").unwrap()..];
        let continuation = dispatch.find("continue;").unwrap();
        assert!(dispatch[..continuation].trim_end().ends_with(")?;"));
    }
}

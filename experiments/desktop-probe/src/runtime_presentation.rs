use std::time::Instant;

use x11rb::connection::Connection;

#[cfg(feature = "managed-supervisor-fixture")]
use roomie_worker_supervisor::machine::Failure;

#[cfg(feature = "managed-supervisor-fixture")]
use super::{look_ahead, CpuFallback, FinalFrameAdmission, Kind};
use super::{AnimatedCoverage, FrameHostState, HostError, InputFence, ProbeRuntime};
use crate::body_presentation::{BodyPresentation, BodyProducer, FrameKind};
use crate::presentation::{FrameProducer, FrameRequest, PreparedFrame};
use crate::x11;
#[cfg(feature = "managed-supervisor-fixture")]
use crate::x11::events::drain_events_bounded;
use crate::x11::pointer::PointerCaptureTracker;
use crate::x11::render::{CoverageCutover, FrameGeometry, Renderer};
use crate::x11::window::ManagedProbeWindow;

impl ProbeRuntime {
    pub(super) fn frame_eligible(&self, window: &ManagedProbeWindow, owner_busy: bool) -> bool {
        frame_host_state!(self).permits_frame(owner_busy, window.in_flight_moves.is_empty())
            && self.body_input_ready()
            && self.direct.as_ref().is_none_or(|direct| direct.presented)
            && !self.pointer.is_grabbed()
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
                eprintln!("[MANAGED] CPU fallback selected: session={session}, reason={reason:?}");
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
                eprintln!("[INPUT] Frame authority safety cleanup: {cleanup}");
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
                eprintln!(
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

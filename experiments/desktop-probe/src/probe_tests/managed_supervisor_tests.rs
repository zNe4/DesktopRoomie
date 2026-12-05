use super::*;
use crate::managed_supervisor::{Fixture, ManagedSupervisor};
use crate::{managed_wait_choice, CpuFallback};
use roomie_worker_supervisor::machine::{Failure, JobState, Phase, Policy, Shutdown, Transmission};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

fn fixture_path() -> PathBuf {
    std::env::var_os("DESKTOPROOMIE_MANAGED_FIXTURE")
        .expect("DESKTOPROOMIE_MANAGED_FIXTURE must name the independently built fake-worker")
        .into()
}

struct Gate {
    path: PathBuf,
    listener: UnixListener,
}

impl Gate {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "roomie-i1-{}-{}.sock",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self { path, listener }
    }

    fn accept(&self) -> UnixStream {
        let limit = Instant::now() + Duration::from_secs(5);
        loop {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    stream
                        .set_write_timeout(Some(Duration::from_secs(5)))
                        .unwrap();
                    return stream;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(Instant::now() < limit, "fixture failed to join rendezvous");
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("fixture rendezvous failed: {error}"),
            }
        }
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).unwrap();
    }
}

struct Host {
    runtime: ProbeRuntime,
    window: ManagedProbeWindow,
    presentation: BodyPresentation<SyntheticProducer>,
    clock: Cell<Instant>,
    origin: Instant,
    buffered: Option<u32>,
    transport: CheckedTransport,
}

impl Host {
    fn with_worker(args: &[&str]) -> Self {
        Self::with_policy(args, Duration::from_millis(200))
    }

    fn with_policy(args: &[&str], freshness: Duration) -> Self {
        let mut host = Self::spawn(args, freshness);
        host.until(|managed| managed.outcome().phase == Phase::Ready);
        host.step();
        host
    }

    fn spawn(args: &[&str], freshness: Duration) -> Self {
        let origin = Instant::now();
        let (mut runtime, window, presentation, _) = session(origin);
        runtime.managed = Some(
            ManagedSupervisor::spawn(
                Fixture {
                    executable: &fixture_path(),
                    args,
                    session: 71,
                    policy: Policy {
                        freshness,
                        initialization: Duration::from_secs(3),
                        ..Policy::default()
                    },
                },
                origin,
            )
            .unwrap(),
        );
        Self {
            runtime,
            window,
            presentation,
            clock: Cell::new(origin),
            origin,
            buffered: None,
            transport: CheckedTransport::default(),
        }
    }

    fn scripted() -> (Self, UnixStream) {
        let gate = Gate::new();
        let host = Self::with_worker(&["managed-script", gate.path.to_str().unwrap()]);
        let stream = gate.accept();
        (host, stream)
    }

    fn managed(&self) -> &ManagedSupervisor {
        self.runtime.managed.as_ref().unwrap()
    }

    fn at(&self, millis: u64) -> Instant {
        self.origin + Duration::from_millis(millis)
    }

    fn set(&self, millis: u64) {
        self.clock.set(self.at(millis));
    }

    fn step(&mut self) {
        self.runtime
            .progress_before_event_batch(|| self.clock.get(), None, &mut None::<()>, || Ok(None))
            .unwrap();
    }

    fn until(&mut self, done: impl Fn(&ManagedSupervisor) -> bool) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !done(self.managed()) {
            assert!(
                Instant::now() < limit,
                "fixture timed out: {:?}",
                self.managed().outcome()
            );
            let (interest, _) = self.managed().interests().unwrap();
            let wake = (Instant::now() + Duration::from_millis(20)).min(limit);
            crate::x11::events::poll_managed(None, &interest, Some(wake)).unwrap();
            self.step();
        }
    }

    fn admit(&mut self, millis: u64) {
        self.set(millis);
        assert!(!self.turn(None, || Ok(None), || {}).unwrap());
        assert!(self.managed().outstanding().is_some());
        assert_eq!(self.runtime.frame_timing.deadline(), None);
        self.step();
    }

    fn turn(
        &mut self,
        deadline: Option<Instant>,
        peek: impl FnMut() -> Result<Option<u32>, HostError>,
        validate: impl FnOnce(),
    ) -> Result<bool, HostError> {
        let transport = &self.transport;
        let body = self.window.window;
        let clock = &self.clock;
        self.runtime.managed_presentation_turn(
            &mut self.window,
            &mut self.presentation,
            deadline,
            || false,
            || None,
            || clock.get(),
            &mut self.buffered,
            peek,
            |frames, request, frame, input, pointer, admit| {
                let mut coverage = AnimatedCoverage {
                    input,
                    pointer,
                    maximum_request_bytes: REQUEST_LIMIT,
                    set_input: |rectangles: Vec<Rectangle>| {
                        let step = if transport.trace.borrow().contains(&Step::EmptyShape) {
                            Step::FinalShape
                        } else {
                            Step::EmptyShape
                        };
                        transport.set_shape(body, step, rectangles)
                    },
                    release: || transport.check(Step::Release),
                };
                let mut cutover = DuringValidation {
                    inner: RecordBlock(&mut coverage, &transport.trace),
                    validate: RefCell::new(Some(validate)),
                };
                frames.publish_with_admission(
                    request,
                    frame,
                    |dimensions, pixels| {
                        assert_eq!(dimensions, (160, 160));
                        transport.check(Step::Upload)?;
                        *transport.image.borrow_mut() = pixels.to_vec();
                        Ok(())
                    },
                    |_| {
                        checked_blit_with(
                            || transport.check(Step::Blit),
                            || transport.check(Step::Flush),
                        )
                    },
                    Some(&mut cutover),
                    admit,
                )
            },
            |runtime, window| {
                runtime.fence_visibility_input_with(
                    window,
                    || transport.set_shape(body, Step::SafetyEmpty, vec![]),
                    |_, _| transport.check(Step::SafetyRelease),
                    |_| unreachable!("no popup in checked fixture"),
                )
            },
        )
    }

    fn confirm_no_mutation(&self) {
        assert!(self.transport.trace.borrow().is_empty());
        assert_eq!(self.runtime.frames.last_committed(), Some(INITIAL));
        assert!(self.runtime.body_input_ready());
    }

    fn wait_for_worker_exit(&self) {
        let (mut interest, _) = self.managed().interests().unwrap();
        assert!(interest.process.is_some());
        interest.socket = None;
        interest.writable = false;
        let ready = crate::x11::events::poll_managed(
            None,
            &interest,
            Some(Instant::now() + Duration::from_secs(5)),
        )
        .unwrap();
        assert!(ready.exited);
        assert!(!self.managed().outcome().reaped);
    }

    fn present_cpu(&mut self, clock: [Instant; 2]) -> Result<(), HostError> {
        assert!(self.runtime.cpu_fallback.selected());
        assert!(self
            .runtime
            .frame_tick_ready(clock[0], &self.window, false, None)?);
        self.transport.present(
            &mut self.runtime,
            &mut self.window,
            &mut self.presentation,
            FrameKind::Scheduled,
            clock,
        )
    }

    fn shutdown(&mut self) -> Shutdown {
        let managed = self.runtime.managed.as_mut().unwrap();
        managed.begin_shutdown(self.clock.get()).unwrap();
        let real = Instant::now();
        let observed = self.clock.get();
        managed
            .reap_after_host_cleanup_with(|| observed + real.elapsed())
            .unwrap();
        managed.outcome().shutdown
    }
}

struct DuringValidation<C, V> {
    inner: C,
    validate: RefCell<Option<V>>,
}

impl<C: CoverageCutover, V: FnOnce()> CoverageCutover for DuringValidation<C, V> {
    fn maximum_request_bytes(&self) -> usize {
        (self.validate.borrow_mut().take().unwrap())();
        self.inner.maximum_request_bytes()
    }
    fn block_input(&mut self) {
        self.inner.block_input();
    }
    fn empty_and_release(&mut self) -> Result<(), HostError> {
        self.inner.empty_and_release()
    }
    fn enable(&mut self, rectangles: Vec<Rectangle>) -> Result<u64, HostError> {
        self.inner.enable(rectangles)
    }
    fn input_ready_for_admission(&self) -> bool {
        self.inner.input_ready_for_admission()
    }
}

fn gate_read(gate: &mut UnixStream, expected: u8) {
    let mut byte = [0];
    gate.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [expected]);
}

fn command(gate: &mut UnixStream, value: u8) {
    gate.write_all(&[value]).unwrap();
    gate_read(gate, b'W');
}

#[test]
fn frames_and_faults_follow_real_supervisor_drainage_and_receive_budget() {
    for script in *b"APG" {
        let (mut host, mut gate) = Host::scripted();
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, script);
        host.step();
        let outcome = host.managed().outcome();
        eprintln!(
            "wire script {}: {:?}, drained={}, immediate={}",
            char::from(script),
            outcome,
            host.managed().drained(),
            host.managed().immediate(),
        );
        assert_eq!(outcome.job.unwrap().state, JobState::PhysicallySettled);
        assert!(host.managed().ready().is_none());
        match script {
            b'P' => {
                assert_eq!(outcome.failure, None);
                assert!(!host.managed().drained());
                assert!(!host.managed().immediate());
                let (interest, deadline) = host.managed().interests().unwrap();
                assert!(interest.socket.is_some());
                assert!(!interest.writable);
                assert_eq!(deadline, Some(host.at(500)));
                command(&mut gate, b'C');
                host.step();
            }
            b'G' => {
                assert!(host.managed().immediate());
                assert!(!host.managed().drained());
                let host_turns = Cell::new(0);
                let mut buffered = None;
                assert!(!host
                    .turn(None, || Ok(None), || panic!("not drained"))
                    .unwrap());
                assert!(host.managed().immediate());
                let events = host
                    .runtime
                    .progress_before_event_batch(
                        || host.clock.get(),
                        None,
                        &mut buffered,
                        || {
                            host_turns.set(host_turns.get() + 1);
                            Ok(Some(host_turns.get()))
                        },
                    )
                    .unwrap();
                assert_eq!(events.len(), 64);
                assert!(
                    host.managed().immediate(),
                    "host batch ran while IPC still needed another turn"
                );
                host.until(|managed| !managed.immediate());
            }
            _ => {}
        }
        assert_eq!(
            host.managed().outcome().failure,
            Some(Failure::BackendFault)
        );
        assert!(host.managed().outstanding().is_none());
        assert!(host.managed().unresolved().is_none());
        assert!(!host
            .turn(None, || Ok(None), || panic!("fault cannot validate"))
            .unwrap());
        host.confirm_no_mutation();
        host.shutdown();
    }
}

#[test]
fn final_observation_blocks_fault_but_a_fault_after_commit_keeps_history() {
    for (before, fallback) in [(true, false), (false, false), (false, true)] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = fallback;
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, b'L');
        host.step();
        let ready = host.managed().ready().unwrap();
        let expected = SyntheticProducer::new()
            .prepare_frame(&ready.request)
            .unwrap();
        assert_eq!(ready.frame.payload, expected.payload);
        assert_eq!(ready.frame.metadata, expected.metadata);
        assert_eq!(ready.deadline, host.at(500));
        let commit = host
            .turn(
                None,
                || Ok(None),
                || {
                    if before {
                        command(&mut gate, b'C');
                    }
                },
            )
            .unwrap();
        assert_eq!(commit, !before);
        eprintln!("fault released during validation={before}, committed={commit}");
        if before {
            host.confirm_no_mutation();
        } else {
            assert_eq!(*host.transport.trace.borrow(), IMAGE_ONLY);
            assert_eq!(*host.transport.image.borrow(), expected.payload);
            let historical = host.runtime.frames.last_committed();
            assert_ne!(historical, Some(INITIAL));
            host.set(610);
            command(&mut gate, b'C');
            host.step();
            assert_eq!(host.runtime.frames.last_committed(), historical);
            assert!(host.runtime.body_input_ready());
        }
        assert_eq!(
            host.managed().outcome().failure,
            Some(Failure::BackendFault)
        );
        assert!(host.managed().outstanding().is_none());
        assert!(host.managed().ready().is_none());
        assert_eq!(
            host.runtime.frame_timing.deadline(),
            fallback.then(|| host.at(600))
        );
        if fallback {
            assert_eq!(
                host.runtime.cpu_fallback,
                CpuFallback::Selected {
                    session: 71,
                    reason: Failure::BackendFault,
                }
            );
            assert_eq!(host.runtime.frames.last_committed().unwrap().sequence, 1);
            host.transport.trace.borrow_mut().clear();
            host.present_cpu([host.at(610), host.at(627)]).unwrap();
            assert_eq!(host.runtime.frames.last_committed().unwrap().sequence, 2);
            assert!(host.runtime.body_input_ready());
            assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(900)));
            host.set(627);
        }
        host.shutdown();
    }
}

#[test]
fn fallback_from_both_admission_observations_reaches_the_live_wait_with_only_a_cpu_deadline() {
    for during_validation in [false, true] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = true;
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, b'L');
        host.step();
        assert!(host.managed().ready().is_some());
        assert_eq!(host.runtime.frame_timing.deadline(), None);
        let body = host.window.window;
        host.set(450);

        let mut gate = Some(gate);
        if !during_validation {
            drop(gate.take());
            host.wait_for_worker_exit();
        }
        let (mut interest, _) = host.managed().interests().unwrap();
        interest.socket = None;
        interest.writable = false;
        let committed = host
            .turn(
                None,
                || Ok(None),
                || {
                    assert!(
                        during_validation,
                        "early observation already lost the worker"
                    );
                    drop(gate.take());
                    // Wait for the fixture child to exit without progressing the
                    // supervisor. Final admission must observe and reap it itself.
                    assert!(
                        crate::x11::events::poll_managed(
                            None,
                            &interest,
                            Some(Instant::now() + Duration::from_secs(5)),
                        )
                        .unwrap()
                        .exited
                    );
                },
            )
            .unwrap();
        assert!(!committed);
        host.confirm_no_mutation();
        let outcome = host.managed().outcome();
        let reason = outcome.failure.unwrap();
        assert!(outcome.reaped);
        assert_eq!(
            host.runtime.cpu_fallback,
            CpuFallback::Selected {
                session: 71,
                reason
            }
        );
        let (interest, wait) = managed_wait_choice(&host.runtime, None, host.buffered.is_some())
            .unwrap()
            .unwrap();
        assert_eq!(
            (interest.socket, interest.process, interest.deadline),
            (None, None, None)
        );
        assert!(!interest.writable);
        assert_eq!(host.managed().interests().unwrap().1, None);
        assert_eq!(wait, Some(host.at(600)));

        host.set(600);
        host.step();
        let due = host.clock.get();
        assert_eq!(host.runtime.frame_timing.deadline(), Some(due));
        assert!(!host
            .runtime
            .frame_tick_ready(due, &host.window, false, Some(due))
            .unwrap());
        host.present_cpu([due, host.at(619)]).unwrap();
        host.set(619);
        assert_eq!(host.window.window, body);
        let committed = host.runtime.frames.require_committed().unwrap();
        assert_eq!(
            committed.identity,
            FrameIdentity {
                sequence: 1,
                ..INITIAL
            }
        );
        let expected = SyntheticProducer::new()
            .prepare_frame(
                &FrameRequest::new(
                    committed.identity,
                    ActionIntent {
                        action: Action::Idle,
                        facing: Facing::Neutral,
                    },
                    host.runtime.frames.initial_extent(),
                    Duration::from_millis(600),
                    Duration::from_millis(300),
                )
                .unwrap(),
            )
            .unwrap();
        assert_eq!(*host.transport.image.borrow(), expected.payload);
        assert_eq!(committed.metadata, expected.metadata);
        assert_eq!(*host.transport.trace.borrow(), CUTOVER);
        assert!(host.runtime.body_input_ready());
        assert_eq!(
            host.runtime.cpu_fallback,
            CpuFallback::Committed {
                session: 71,
                reason
            }
        );
        assert_eq!(host.managed().outcome(), outcome);
        assert_eq!(
            managed_wait_choice(&host.runtime, None, false)
                .unwrap()
                .unwrap()
                .1,
            Some(host.at(900))
        );
    }
}

#[test]
fn startup_failure_on_an_acquired_supervisor_waits_for_body_readiness() {
    for mode in ["pre-init-fault", "stall-init"] {
        let mut host = Host::spawn(&[mode, "71"], Duration::from_millis(200));
        host.runtime.cpu_fallback_enabled = true;
        host.runtime.body = BodyAvailability::AwaitingMap;
        host.runtime
            .interrupt_frame_eligibility(host.origin)
            .unwrap();
        if mode == "stall-init" {
            host.step();
            assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
            host.set(3000);
            host.step();
        } else {
            // A failure can already be present on the acquired supervisor
            // before the owner evaluates any live transition.
            let limit = Instant::now() + Duration::from_secs(5);
            let managed = host.runtime.managed.as_mut().unwrap();
            while managed.outcome().failure.is_none() {
                assert!(Instant::now() < limit);
                managed
                    .progress(managed.wait_until(limit).unwrap(), host.origin)
                    .unwrap();
            }
            assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
            host.step();
        }
        let expected = if mode == "stall-init" {
            Failure::InitializationTimeout
        } else {
            Failure::BackendFault
        };
        assert_eq!(host.managed().outcome().failure, Some(expected));
        assert_eq!(
            host.runtime.cpu_fallback,
            CpuFallback::Selected {
                session: 71,
                reason: expected
            }
        );
        assert_eq!(host.runtime.frame_timing.deadline(), None);
        assert!(host.managed().outstanding().is_none());
        assert!(host.transport.trace.borrow().is_empty());
        assert!(!host
            .runtime
            .frame_tick_ready(host.clock.get(), &host.window, false, None)
            .unwrap());
        host.runtime.body = BodyAvailability::Ready;
        let now = host.clock.get();
        assert!(!host
            .runtime
            .frame_tick_ready(now, &host.window, false, None)
            .unwrap());
        let due = now + Duration::from_millis(300);
        assert_eq!(host.runtime.frame_timing.deadline(), Some(due));
        host.present_cpu([due; 2]).unwrap();
        assert!(host.runtime.body_input_ready());
        assert_eq!(
            host.runtime.cpu_fallback,
            CpuFallback::Committed {
                session: 71,
                reason: expected
            }
        );
        host.clock.set(due);
        host.shutdown();
    }
}

#[test]
fn readiness_arms_the_next_slot_and_host_loss_prevents_dispatch_at_that_deadline() {
    let gate = Gate::new();
    let mut host = Host::spawn(
        &["managed-script", gate.path.to_str().unwrap()],
        Duration::from_millis(200),
    );
    let mut stream = gate.accept();
    host.set(540);
    host.runtime
        .refresh_frame_eligibility(host.clock.get(), &host.window, false)
        .unwrap();
    assert_eq!(host.managed().outcome().phase, Phase::Starting);
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.until(|managed| managed.can_request());
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(600)));
    assert!(!host.turn(None, || Ok(None), || {}).unwrap());
    host.admit(600);
    gate_read(&mut stream, b'R');
    command(&mut stream, b'F');
    host.set(617);
    host.step();
    assert_eq!(
        host.managed().ready().unwrap().request.active_elapsed(),
        Duration::from_millis(600)
    );
    assert!(host.turn(None, || Ok(None), || {}).unwrap());

    // Lose host readiness before the next eligibility refresh. Wait may see
    // the previously armed deadline, but it confers no dispatch authority.
    host.runtime.unavailable(false);
    let due = host.at(900);
    assert_eq!(
        managed_wait_choice(&host.runtime, None, false)
            .unwrap()
            .unwrap()
            .1,
        Some(due)
    );
    host.set(900);
    for _ in 0..2 {
        assert!(!host
            .turn(None, || Ok(None), || panic!("host unavailable"))
            .unwrap());
        assert!(host.managed().outstanding().is_none());
        assert_eq!(host.runtime.frame_timing.deadline(), None);
        assert_eq!(
            managed_wait_choice(&host.runtime, None, false)
                .unwrap()
                .unwrap()
                .1,
            None
        );
    }
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn ready_owner_turn_defers_for_lookahead_and_due_host_deadline() {
    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'F');
    host.step();
    assert!(host.managed().ready().is_some());
    assert!(!host
        .turn(Some(host.at(300)), || Ok(None), || panic!("host wins tie"))
        .unwrap());
    assert!(host.managed().ready().is_some());
    assert!(!host
        .turn(None, || Ok(Some(33)), || panic!("buffered event wins"))
        .unwrap());
    assert_eq!(host.buffered.take(), Some(33));
    assert!(host.managed().ready().is_some());
    let observations = Cell::new(0);
    assert!(!host
        .turn(
            None,
            || {
                let count = observations.get() + 1;
                observations.set(count);
                Ok((count == 2).then_some(34))
            },
            || {}
        )
        .unwrap());
    assert_eq!(host.buffered.take(), Some(34));
    assert!(host.managed().ready().is_none());
    host.confirm_no_mutation();
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(600)));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn deadline_equality_before_consumption_and_during_validation_retires_opportunities() {
    for during_validation in [false, true] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = true;
        host.admit(300);
        gate_read(&mut gate, b'R');
        host.set(499);
        command(&mut gate, b'F');
        host.step();
        assert_eq!(host.managed().ready().unwrap().deadline, host.at(500));
        let crossing = if during_validation { 500 } else { 499 };
        let reads = Cell::new(0);
        let end = host.at(500);
        let clock = Cell::new(host.at(crossing));
        if !during_validation {
            host.set(500);
        }
        // The final X lookahead occurs after transport validation. Move the
        // injected clock immediately before the final freshness observation.
        let owner_clock = &host.clock;
        if during_validation {
            owner_clock.set(host.at(499));
        }
        let mut turn = |clock: &Cell<Instant>| {
            let transport = &host.transport;
            let body = host.window.window;
            host.runtime.managed_presentation_turn(
                &mut host.window,
                &mut host.presentation,
                None,
                || false,
                || None,
                || clock.get(),
                &mut host.buffered,
                || Ok(None),
                |frames, req, frame, input, pointer, admit| {
                    reads.set(reads.get() + 1);
                    let mut cutover = DuringValidation {
                        inner: AnimatedCoverage {
                            input,
                            pointer,
                            maximum_request_bytes: REQUEST_LIMIT,
                            set_input: |rects| transport.set_shape(body, Step::FinalShape, rects),
                            release: || transport.check(Step::Release),
                        },
                        validate: RefCell::new(Some(|| clock.set(end))),
                    };
                    frames.publish_with_admission(
                        req,
                        frame,
                        |_, _| panic!("expired upload"),
                        |_| panic!("expired blit"),
                        Some(&mut cutover),
                        admit,
                    )
                },
                |_, _| panic!("expiry has no native fencing"),
            )
        };
        if !during_validation {
            clock.set(end);
        } else {
            clock.set(end - Duration::from_millis(1));
        }
        assert!(!turn(&clock).unwrap());
        assert_eq!(reads.get(), usize::from(during_validation));
        assert!(host.managed().ready().is_none());
        let deadline = host.at(600);
        assert_eq!(host.runtime.frame_timing.deadline(), Some(deadline));
        assert_eq!(
            managed_wait_choice(&host.runtime, None, false)
                .unwrap()
                .unwrap()
                .1,
            Some(deadline)
        );
        assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
        host.confirm_no_mutation();
        host.set(500);
        assert_eq!(host.shutdown(), Shutdown::Confirmed);
    }
}

#[test]
fn interruption_between_events_obsoletes_old_job_even_after_resume() {
    let (mut host, mut gate) = Host::scripted();
    host.admit(300);
    gate_read(&mut gate, b'R');
    let old = host.managed().outstanding().unwrap();
    // Control admission and its terminal service can fall in one handler while
    // the next eligibility observation sees an already-idle control endpoint.
    host.runtime
        .interrupt_frame_eligibility(host.clock.get())
        .unwrap();
    host.runtime
        .refresh_frame_eligibility(host.clock.get(), &host.window, false)
        .unwrap();
    assert!(host.runtime.frame_eligible(&host.window, false));
    assert_eq!(host.managed().outstanding(), Some(old));
    command(&mut gate, b'F');
    host.step();
    assert_eq!(
        host.managed().outcome().job.unwrap().state,
        JobState::PhysicallySettled
    );
    assert!(host.managed().ready().is_none());
    assert!(host.managed().outstanding().is_none());
    host.confirm_no_mutation();
    host.admit(600);
    gate_read(&mut gate, b'R');
    let next = host.managed().outstanding().unwrap();
    assert_ne!(next.epoch, old.epoch);
    assert_ne!(next.serial, old.serial);
    assert_eq!(next.frame, old.frame);
    command(&mut gate, b'F');
    host.step();
    assert_eq!(host.managed().ready().unwrap().deadline, host.at(800));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn ineligible_host_batches_keep_supervision_live_and_pending_opportunity_retired() {
    let (mut host, mut gate) = Host::scripted();
    host.admit(300);
    gate_read(&mut gate, b'R');
    for now in [400, 501, 700] {
        host.set(now);
        let mut lookahead = None;
        let batch = host
            .runtime
            .progress_before_event_batch(|| host.clock.get(), None, &mut lookahead, || Ok(Some(())))
            .unwrap();
        assert_eq!(batch.len(), 64);
        assert!(host.managed().outstanding().is_some());
        assert_eq!(host.runtime.frame_timing.deadline(), None);
    }
    host.runtime
        .refresh_frame_eligibility(host.clock.get(), &host.window, true)
        .unwrap();
    command(&mut gate, b'F');
    let mut lookahead = Some(1);
    let batch = host
        .runtime
        .progress_before_event_batch(|| host.clock.get(), None, &mut lookahead, || Ok(Some(2)))
        .unwrap();
    assert_eq!((batch.len(), batch[0], batch[1]), (64, 1, 2));
    assert!(host.managed().outstanding().is_none());
    assert!(host.managed().ready().is_none());
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.set(740);
    host.runtime
        .refresh_frame_eligibility(host.clock.get(), &host.window, false)
        .unwrap();
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(940)));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn invalid_payload_is_settled_and_changed_generation_cannot_submit() {
    for script in *b"MF" {
        let (mut host, mut gate) = Host::scripted();
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, script);
        host.step();
        assert_eq!(
            host.managed().outcome().job.unwrap().state,
            JobState::PhysicallySettled
        );
        assert!(host.managed().unresolved().is_none());
        if script == b'F' {
            assert!(host.managed().ready().is_some());
            host.runtime.frames.invalidate();
        }
        assert!(!host
            .turn(
                None,
                || Ok(None),
                || panic!("invalid candidate cannot validate")
            )
            .unwrap());
        assert!(host.transport.trace.borrow().is_empty());
        assert!(host.managed().outstanding().is_none());
        assert!(host.managed().ready().is_none());
        assert_eq!(host.shutdown(), Shutdown::Confirmed);
    }
}

#[test]
fn report_faults_and_process_exit_do_not_fabricate_settlement() {
    for (mode, settled) in [
        ("wrong-job", false),
        ("wrong-session", false),
        ("duplicate-frame", true),
        ("truncated", false),
        ("exit-job", false),
    ] {
        let mut host = Host::with_worker(&[mode]);
        host.admit(300);
        let admitted = host.managed().outstanding().unwrap();
        host.until(|managed| managed.outcome().failure.is_some());
        assert_eq!(host.managed().outstanding(), (!settled).then_some(admitted));
        assert_eq!(host.managed().unresolved(), (!settled).then_some(admitted));
        assert!(host.managed().ready().is_none());
        host.confirm_no_mutation();
        host.shutdown();
        assert!(host.managed().outcome().reaped);
        assert_eq!(host.managed().outstanding(), (!settled).then_some(admitted));
    }
}

#[test]
fn zero_byte_shutdown_withdrawal_and_host_publication_error_preserve_original_truth() {
    let mut withdrawn = Host::with_worker(&["no-render-expected"]);
    withdrawn.runtime.cpu_fallback_enabled = true;
    withdrawn.set(300);
    assert!(!withdrawn.turn(None, || Ok(None), || {}).unwrap());
    let key = withdrawn.managed().outcome().job.unwrap().job;
    assert_eq!(
        withdrawn.managed().outcome().job.unwrap().transmission,
        Transmission::Unsent
    );
    assert_eq!(withdrawn.shutdown(), Shutdown::Confirmed);
    let outcome = withdrawn.managed().outcome();
    assert_eq!(outcome.job.unwrap().job, key);
    assert_eq!(outcome.job.unwrap().state, JobState::RejectedBeforeDispatch);
    assert!(withdrawn.managed().outstanding().is_none());
    assert_eq!(withdrawn.runtime.cpu_fallback, CpuFallback::NotSelected);

    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.transport.failure = Some(Step::Upload);
    host.transport.fail_safety = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'L');
    host.step();
    let error = host.turn(None, || Ok(None), || {}).unwrap_err();
    command(&mut gate, b'C');
    host.step();
    assert_eq!(error.to_string(), "Upload");
    assert_eq!(
        *host.transport.trace.borrow(),
        [Step::Upload, Step::SafetyEmpty, Step::SafetyRelease]
    );
    assert!(host.runtime.frames.committed().is_none());
    assert_eq!(
        host.managed().outcome().failure,
        Some(Failure::BackendFault)
    );
    assert!(host.managed().outstanding().is_none());
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    host.shutdown();
}

#[test]
fn worker_and_host_descriptor_failures_stay_separate() {
    use std::os::fd::AsRawFd;
    let (host, host_peer) = UnixStream::pair().unwrap();
    let (worker, worker_peer) = UnixStream::pair().unwrap();
    let interest = roomie_worker_supervisor::WaitInterest {
        socket: Some(worker.as_raw_fd()),
        process: None,
        writable: false,
        deadline: None,
    };
    worker_peer.shutdown(std::net::Shutdown::Both).unwrap();
    let ready =
        crate::x11::events::poll_managed(Some(host.as_raw_fd()), &interest, Some(Instant::now()))
            .unwrap();
    assert!(ready.hangup);
    assert!(!ready.writable);
    drop(host_peer);
    let error =
        crate::x11::events::poll_managed(Some(host.as_raw_fd()), &interest, Some(Instant::now()))
            .unwrap_err();
    assert!(error.to_string().contains("X11 socket unavailable"));
}

#[test]
fn termination_can_be_unconfirmed_before_later_real_exit_and_reaping() {
    let mut host = Host::with_worker(&["stop-hang"]);
    let now = host.clock.get();
    host.runtime
        .managed
        .as_mut()
        .unwrap()
        .begin_shutdown(now)
        .unwrap();
    host.until(|managed| managed.outcome().stopped);
    assert_eq!(host.managed().outcome().shutdown, Shutdown::Pending);
    assert!(!host.managed().outcome().reaped);
    let close = host.managed().interests().unwrap().1.unwrap();
    host.clock.set(close);
    host.step();
    let before_exit = host.managed().outcome();
    eprintln!("observed after termination request: {before_exit:?}");
    assert!(before_exit.termination_requested);
    assert_eq!(before_exit.shutdown, Shutdown::Unconfirmed);
    assert!(!before_exit.reaped, "the kill request itself is not a reap");
    assert_eq!(host.shutdown(), Shutdown::Unconfirmed);
    assert!(host.managed().outcome().reaped);
    eprintln!("observed after later exit: {:?}", host.managed().outcome());
    assert!(host.managed().outcome().unresolved.is_none());
}

#[test]
fn pre_dispatch_refusal_reconciles_d1_and_rearms_without_a_phantom_job() {
    let mut host = Host::with_worker(&["no-render-expected"]);
    host.runtime.cpu_fallback_enabled = true;
    let request = host
        .presentation
        .frame_request(
            FrameKind::Scheduled,
            &host.runtime.frames,
            &mut host.runtime.frame_timing,
            || host.origin + Duration::from_millis(300),
        )
        .unwrap();
    let now = host.at(300);
    let managed = host.runtime.managed.as_mut().unwrap();
    managed.set_eligible(true).unwrap();
    managed.observe(|| now + Duration::from_millis(1)).unwrap();
    assert_eq!(managed.admit(request, now).unwrap(), None);
    assert_eq!(managed.outstanding(), None);
    assert_eq!(managed.outcome().unresolved, None);
    assert_eq!(managed.outcome().failure, Some(Failure::Clock));
    host.set(301);
    host.step();
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.shutdown();
}

#[test]
fn clock_with_concurrent_worker_loss_retains_containment_but_later_clock_keeps_selection() {
    for fallback_already_selected in [false, true] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = true;
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(
            &mut gate,
            if fallback_already_selected {
                b'Q'
            } else {
                b'L'
            },
        );
        host.set(400);
        host.step();
        let prior = if fallback_already_selected {
            assert_eq!(
                host.managed().outcome().failure,
                Some(Failure::BackendFault)
            );
            CpuFallback::Selected {
                session: 71,
                reason: Failure::BackendFault,
            }
        } else {
            assert_eq!(host.managed().outcome().failure, None);
            CpuFallback::NotSelected
        };
        assert_eq!(host.runtime.cpu_fallback, prior);
        let prior_deadline = host.runtime.frame_timing.deadline();
        drop(gate);
        host.wait_for_worker_exit();
        // One successful owner progression sees EOF/unexpected exit and
        // a supervisor time regression. The machine's Clock must win.
        host.set(399);
        host.step();
        assert!(host.managed().outcome().reaped);
        assert_eq!(host.managed().outcome().failure, Some(Failure::Clock));
        assert_eq!(host.runtime.cpu_fallback, prior);
        assert_eq!(host.runtime.frame_timing.deadline(), prior_deadline);
        host.confirm_no_mutation();
    }
}

#[test]
fn host_errors_and_expiry_take_precedence_over_live_fallback_selection() {
    for (during_validation, host_error) in [
        (false, "early X11 lookahead"),
        (true, "final X11 lookahead"),
    ] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = true;
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, b'L');
        host.step();
        if !during_validation {
            command(&mut gate, b'C');
        }
        let observations = Cell::new(0);
        let error = host
            .turn(
                None,
                || {
                    let count = observations.get() + 1;
                    observations.set(count);
                    if count == if during_validation { 2 } else { 1 } {
                        return Err(host_error.into());
                    }
                    Ok(None)
                },
                || command(&mut gate, b'C'),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), host_error);
        assert_eq!(
            host.managed().outcome().failure,
            Some(Failure::BackendFault)
        );
        assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
        host.confirm_no_mutation();
        host.shutdown();
    }

    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'Q');
    let error = host
        .runtime
        .progress_before_event_batch(
            || host.clock.get(),
            None,
            &mut None::<()>,
            || Err("X11 batch read".into()),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "X11 batch read");
    assert_eq!(
        host.managed().outcome().failure,
        Some(Failure::BackendFault)
    );
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    host.confirm_no_mutation();
    drop(gate);
    host.shutdown();

    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'Q');
    let duration = host.clock.get();
    assert!(!host
        .turn(Some(duration), || Ok(None), || panic!("expired owner"))
        .unwrap());
    assert_eq!(
        host.managed().outcome().failure,
        Some(Failure::BackendFault)
    );
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    drop(gate);
    host.shutdown();

    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'Q');
    let future = host.at(301);
    host.runtime
        .frame_timing
        .update_eligibility(future, true)
        .unwrap();
    let error = host
        .turn(None, || Ok(None), || panic!("owner clock fault"))
        .unwrap_err();
    assert_eq!(error.to_string(), "Frame clock moved backwards");
    assert_eq!(
        host.managed().outcome().failure,
        Some(Failure::BackendFault)
    );
    assert_eq!(host.runtime.cpu_fallback, CpuFallback::NotSelected);
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.confirm_no_mutation();
    drop(gate);
    host.shutdown();
}

#[test]
fn fallback_publication_errors_keep_the_first_error_and_do_not_record_recovery() {
    for failure in [
        Some(Step::Upload),
        Some(Step::Blit),
        Some(Step::FinalShape),
        None,
    ] {
        let (mut host, mut gate) = Host::scripted();
        host.runtime.cpu_fallback_enabled = true;
        host.admit(300);
        gate_read(&mut gate, b'R');
        command(&mut gate, b'Q');
        host.step();
        host.transport.failure = failure;
        host.transport.fail_safety = true;
        let due = host.at(600);
        let completion = if failure.is_none() { host.at(599) } else { due };
        let error = host.present_cpu([due, completion]).unwrap_err();
        assert_eq!(
            error.to_string(),
            failure.map_or_else(
                || "Frame clock moved backwards".into(),
                |step| format!("{step:?}")
            )
        );
        assert_eq!(
            host.runtime.cpu_fallback,
            CpuFallback::Selected {
                session: 71,
                reason: Failure::BackendFault,
            }
        );
        assert!(!host.runtime.body_input_ready());
        assert!(host.runtime.frames.committed().is_none());
        assert!(host.runtime.frame_timing.deadline().is_none());
        assert!(host
            .transport
            .trace
            .borrow()
            .ends_with(&[Step::SafetyEmpty, Step::SafetyRelease]));
        drop(gate);
        host.shutdown();
    }
}

#[test]
fn expiration_does_not_pause_elapsed_time_or_retry_the_same_opportunity() {
    let (mut host, mut gate) = Host::scripted();
    host.admit(300);
    gate_read(&mut gate, b'R');
    host.set(1010);
    host.step();
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    command(&mut gate, b'F');
    host.step();
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(1200)));
    assert!(!host.turn(None, || Ok(None), || {}).unwrap());
    assert!(host.managed().outstanding().is_none());
    // Wake after another boundary. Admit only once using actual elapsed time.
    host.admit(1510);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'F');
    host.step();
    let ready = host.managed().ready().unwrap();
    assert_eq!(ready.request.active_elapsed(), Duration::from_millis(1510));
    assert_eq!(ready.request.active_delta(), Duration::from_millis(300));
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.set(1533);
    assert!(host.turn(None, || Ok(None), || {}).unwrap());
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(1800)));
    assert!(!host
        .turn(None, || Ok(None), || panic!("no catch-up"))
        .unwrap());
    assert!(host.managed().outstanding().is_none());
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn transient_refusal_consumes_one_opportunity_and_rearms_one_period() {
    let mut host = Host::with_policy(&["no-render-expected"], Duration::ZERO);
    host.set(347);
    assert!(!host.turn(None, || Ok(None), || {}).unwrap());
    assert_eq!(host.managed().outstanding(), None);
    assert_eq!(host.managed().outcome().job, None);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(600)));
    assert!(!host.turn(None, || Ok(None), || {}).unwrap());
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(600)));
    host.set(600);
    assert!(!host.turn(None, || Ok(None), || {}).unwrap());
    assert_eq!(host.managed().outcome().job, None);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(900)));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn expired_exit_observation_preserves_uncertainty_after_later_exit() {
    use roomie_worker_supervisor::machine::Machine;
    let policy = Policy {
        graceful_shutdown: Duration::from_millis(50),
        exit_observation: Duration::from_millis(50),
        ..Policy::default()
    };
    let mut machine = Machine::new(73, policy, Duration::ZERO);
    machine.close(Duration::ZERO);
    machine.tick(policy.graceful_shutdown);
    assert_eq!(machine.outcome().phase, Phase::TerminationRequested);
    machine.tick(Duration::from_millis(100));
    assert_eq!(machine.outcome().phase, Phase::ShutdownUnconfirmed);
    assert!(!machine.outcome().reaped);
    assert_eq!(machine.deadline(), None);
    machine.receive(
        roomie_worker_protocol::Message {
            session: 73,
            body: roomie_worker_protocol::Body::Stopped,
        },
        Duration::from_millis(150),
    );
    assert!(machine.outcome().stopped);
    machine.exited(true, Duration::from_millis(200));
    assert!(machine.outcome().reaped);
    assert_eq!(machine.outcome().shutdown, Shutdown::Unconfirmed);
}

#[test]
fn late_correlated_terminal_reconciles_previously_observed_unresolved_work() {
    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    let identity = host.managed().outstanding().unwrap();
    command(&mut gate, b'Q');
    host.step();
    assert_eq!(host.managed().outstanding(), Some(identity));
    assert_eq!(host.managed().unresolved(), Some(identity));
    assert_eq!(
        host.managed().outcome().failure,
        Some(Failure::BackendFault)
    );
    host.step();
    assert_eq!(host.managed().unresolved(), Some(identity));
    host.confirm_no_mutation();
    let selected = CpuFallback::Selected {
        session: 71,
        reason: Failure::BackendFault,
    };
    assert_eq!(host.runtime.cpu_fallback, selected);
    let due = host.at(600);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(due));
    let (interest, deadline) = managed_wait_choice(&host.runtime, None, false)
        .unwrap()
        .unwrap();
    assert!(interest.socket.is_some());
    assert!(interest.process.is_some());
    assert_eq!(
        deadline,
        Some(due.min(host.managed().interests().unwrap().1.unwrap()))
    );
    assert!(managed_wait_choice(&host.runtime, None, true)
        .unwrap()
        .is_none());
    host.set(350);
    assert!(!host
        .runtime
        .frame_tick_ready(host.clock.get(), &host.window, true, None)
        .unwrap());
    assert_eq!(host.runtime.frame_timing.deadline(), None);
    host.set(375);
    assert!(!host
        .runtime
        .frame_tick_ready(host.clock.get(), &host.window, false, None)
        .unwrap());
    let resumed = host.at(625);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(resumed));
    host.set(625);
    host.present_cpu([resumed; 2]).unwrap();
    assert_eq!(host.managed().outstanding(), Some(identity));
    assert_eq!(host.managed().unresolved(), Some(identity));
    assert_eq!(
        host.managed().outcome().job.unwrap().job.serial,
        identity.serial
    );
    let committed = host.runtime.frames.last_committed();
    assert_ne!(committed, Some(INITIAL));
    command(&mut gate, b'C');
    host.step();
    assert_eq!(
        host.managed().outcome().job.unwrap().state,
        JobState::PhysicallySettled
    );
    assert_eq!(host.managed().outstanding(), None);
    assert_eq!(host.managed().unresolved(), None);
    assert!(host.managed().ready().is_none());
    assert_eq!(host.runtime.frames.last_committed(), committed);
    assert!(host.runtime.body_input_ready());
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(925)));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn opted_in_fallback_and_retirement_keep_the_host_turn_bounded_with_worker_work_pending() {
    let (mut host, mut gate) = Host::scripted();
    host.runtime.cpu_fallback_enabled = true;
    host.admit(300);
    gate_read(&mut gate, b'R');
    command(&mut gate, b'G');
    host.step();
    assert!(host.managed().immediate());
    let mut buffered = Some(0);
    let mut next = 0;
    let batch = host
        .runtime
        .progress_before_event_batch(
            || host.clock.get(),
            None,
            &mut buffered,
            || {
                next += 1;
                Ok(Some(next))
            },
        )
        .unwrap();
    assert_eq!(batch, (0..64).collect::<Vec<_>>());
    assert!(host.managed().immediate());
    assert!(host.runtime.cpu_fallback.selected());
    let due = host.at(600);
    assert_eq!(host.runtime.frame_timing.deadline(), Some(due));
    assert!(managed_wait_choice(&host.runtime, None, false)
        .unwrap()
        .is_none());
    host.set(600);
    // At a drained X11 boundary the due CPU publication doesn't depend on
    // the retiree's immediate-work or drainage flags.
    host.present_cpu([due; 2]).unwrap();
    assert!(host.managed().immediate());
    assert!(host.runtime.body_input_ready());
    host.until(|managed| !managed.immediate());
    assert_eq!(host.runtime.frame_timing.deadline(), Some(host.at(900)));
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

#[test]
fn all_returned_fixture_phases_match_independent_cpu_reference_and_checked_coverage() {
    let (mut host, mut gate) = Host::scripted();
    let mut prior = SyntheticProducer::new()
        .prepare_frame(
            &FrameRequest::new(
                INITIAL,
                ActionIntent {
                    action: Action::Idle,
                    facing: Facing::Neutral,
                },
                host.runtime.frames.initial_extent(),
                Duration::ZERO,
                Duration::ZERO,
            )
            .unwrap(),
        )
        .unwrap();
    let mut cpu = SyntheticProducer::new();
    assert_eq!(
        cpu.capabilities().frame_period(),
        Some(Duration::from_millis(300))
    );
    let mut previous_elapsed = Duration::ZERO;
    let mut relative_deadline = 300;
    let mut previous_relative_slot = 0;
    let mut relative_skipped = false;
    for turn in 1..=20 {
        let boundary = turn * 300;
        let slip = if turn <= 5 { 0 } else { turn % 3 };
        let work = [13, 18, 29][(turn % 3) as usize];
        assert_eq!(
            host.runtime.frame_timing.deadline(),
            Some(host.at(boundary))
        );
        host.admit(boundary + slip);
        gate_read(&mut gate, b'R');
        command(&mut gate, b'F');
        host.set(boundary + slip + work);
        host.step();
        let ready = host.managed().ready().unwrap();
        let elapsed = ready.request.active_elapsed();
        assert_eq!(elapsed.as_millis() / 300, u128::from(turn));
        assert_eq!(
            elapsed - Duration::from_millis(boundary),
            host.at(boundary + slip) - host.at(boundary)
        );
        assert_eq!(
            ready.request.active_delta(),
            (elapsed - previous_elapsed).min(Duration::from_millis(300))
        );
        let reference = cpu.prepare_frame(&ready.request).unwrap();
        assert_eq!(ready.frame.payload, reference.payload);
        assert_eq!(ready.frame.metadata, reference.metadata);
        if turn <= 5 {
            for (active_elapsed, expected) in [
                (elapsed - Duration::from_nanos(1), &prior),
                (elapsed + Duration::from_nanos(1), &reference),
            ] {
                let adjacent = FrameRequest::new(
                    ready.request.identity(),
                    ready.request.intent(),
                    ready.request.extent(),
                    active_elapsed,
                    Duration::ZERO,
                )
                .unwrap();
                let frame = cpu.prepare_frame(&adjacent).unwrap();
                assert_eq!(frame.payload, expected.payload);
                assert_eq!(frame.metadata, expected.metadata);
            }
        }
        let changed = prior.metadata.hit_region() != reference.metadata.hit_region();
        assert!(host.turn(None, || Ok(None), || {}).unwrap());
        let trace: &[Step] = if changed { &CUTOVER } else { &IMAGE_ONLY };
        assert_eq!(*host.transport.trace.borrow(), trace);
        assert_eq!(*host.transport.image.borrow(), reference.payload);
        assert_eq!(
            host.runtime.frames.require_committed().unwrap().metadata,
            reference.metadata,
        );
        let next = Some(host.at(boundary + 300));
        assert_eq!(host.runtime.frame_timing.deadline(), next);
        assert!(host.managed().can_request());
        assert_eq!(
            managed_wait_choice(&host.runtime, None, false)
                .unwrap()
                .unwrap()
                .1,
            next
        );
        assert!(!host
            .turn(None, || Ok(None), || panic!("consumed slot"))
            .unwrap());
        assert!(host.managed().outstanding().is_none());
        assert_eq!(host.runtime.frame_timing.deadline(), next);
        host.transport.trace.borrow_mut().clear();
        prior = reference;
        previous_elapsed = elapsed;

        // Replay the same work and wake slips using completion-relative rearm.
        let relative_request = relative_deadline + slip;
        let relative_slot = relative_request / 300;
        relative_skipped |= relative_slot > previous_relative_slot + 1;
        previous_relative_slot = relative_slot;
        relative_deadline = relative_request + work + 300;
    }
    assert!(relative_skipped);
    assert!(previous_relative_slot > 20);
    assert_eq!(host.shutdown(), Shutdown::Confirmed);
}

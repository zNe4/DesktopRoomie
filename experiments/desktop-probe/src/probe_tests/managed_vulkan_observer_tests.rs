use super::*;
use crate::managed_supervisor::{Fixture, ManagedSupervisor};
use crate::presentation::PreparedFrame;
use crate::x11::render::{CoverageCutover, FrameGeometry, PreparedPublication};
use crate::{
    body_presentation::{BodyPresentation, FrameTiming},
    AnimatedCoverage, BodyAvailability, ManagedProbeWindow, ProbeRuntime,
};
use roomie_worker_supervisor::machine::{Phase, Policy};
use std::cell::Cell;
use std::io::Cursor;
use std::path::PathBuf;
use std::time::Instant;

const SESSION: u64 = 9;
const FILE: FileIdentity = FileIdentity {
    device: 1,
    inode: 888,
    bytes: 300,
    changed_seconds: 40,
    changed_nanos: 4,
};
const OWNER: Cohort = Cohort {
    negative: false,
    hardware: false,
    session: SESSION,
    completions: 6,
    owner_proof: 127,
    worker: Some(FILE),
    driver: Some(FILE),
    last_job: None,
};

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

fn frame(serial: u64, elapsed: Duration) -> (FrameRequest, PreparedFrame<Vec<u8>>) {
    let request = FrameRequest::new(
        FrameIdentity {
            generation: 0,
            sequence: serial,
        },
        ActionIntent {
            action: Action::Idle,
            facing: Facing::Neutral,
        },
        ClientExtent::new(Size::new(160, 160)).unwrap(),
        elapsed,
        elapsed.min(ms(42)),
    )
    .unwrap();
    let frame = SyntheticProducer::new().prepare_frame(&request).unwrap();
    (request, frame)
}

struct Replies {
    target: Target,
    live: LiveBody,
    native: NativeReplies,
}

fn replies(frame: &PreparedFrame<Vec<u8>>, at: Duration) -> Replies {
    replies_at(frame, at, 65_536 + 4 * frame.identity.sequence)
}

/// `base` is the enabling sequence; GetImage and ShapeGetRectangles follow it.
fn replies_at(frame: &PreparedFrame<Vec<u8>>, at: Duration, base: u64) -> Replies {
    let target = Target {
        identity: frame.identity,
        body: 6,
        pixmap: 7,
        origin: Point::new(24, 55),
        enabled_after: base,
        input_blocked: false,
        temporary_empty_confirmed: false,
        interaction_suppressed: false,
    };
    let rectangles: Vec<_> = frame
        .metadata
        .hit_region()
        .spans()
        .iter()
        .rev()
        .map(|span| Rectangle {
            x: span.start_x as i16,
            y: span.y as i16,
            width: (span.end_x - span.start_x) as u16,
            height: 1,
        })
        .collect();
    Replies {
        target,
        live: LiveBody {
            map_state: 2,
            visual: 3,
            depth: 32,
            override_redirect: false,
            root: 1,
            width: 160,
            height: 160,
            border: 0,
            same_screen: true,
            origin: target.origin,
        },
        native: NativeReplies {
            layout: Layout {
                visual: 3,
                pict_format: 4,
                masks: [255; 4],
                shifts: [0, 8, 16, 24],
                format_depth: 32,
                bpp: 32,
                image_order: 0,
                pad: 32,
                reply_depth: 0,
                reply_visual: 0,
                reply_bytes: 0,
            },
            image_sequence: base + 1,
            shape_sequence: base + 2,
            image_at: at,
            shape_at: at + ms(1),
            image: GetImageReply {
                depth: 32,
                sequence: (base + 1) as u16,
                visual: 0,
                data: frame.payload.clone(),
            },
            shape: GetRectanglesReply {
                ordering: ClipOrdering::UNSORTED,
                sequence: (base + 2) as u16,
                length: rectangles.len() as u32 * 2,
                rectangles,
            },
        },
    }
}

fn queue(
    capture: &mut Capture,
    serial: u64,
    elapsed: Duration,
) -> (JobIdentity, ReadyFrame<Vec<u8>>, Duration) {
    let (request, frame) = frame(serial, elapsed);
    let job = JobIdentity {
        session: SESSION,
        serial,
        epoch: 2,
        frame: frame.identity,
    };
    let at = ms(serial * 300);
    capture.admitted(job, Some(at), request, Some(at + ms(100)));
    capture.event(Kind::Frame, Some(job), Some(at + ms(2)));
    capture.event(Kind::Ready, Some(job), Some(at + ms(2)));
    let ready = ReadyFrame {
        identity: job,
        request,
        deadline: Instant::now(),
        frame,
    };
    (job, ready, at)
}

fn committed(capture: &mut Capture, serial: u64, elapsed: Duration) -> Replies {
    committed_with(capture, serial, elapsed, replies)
}

fn committed_with(
    capture: &mut Capture,
    serial: u64,
    elapsed: Duration,
    make: impl FnOnce(&PreparedFrame<Vec<u8>>, Duration) -> Replies,
) -> Replies {
    let (job, ready, at) = queue(capture, serial, elapsed);
    capture.select(&ready, Some(at + ms(100)));
    capture.event(Kind::Admitted, Some(job), Some(at + ms(3)));
    capture.event(Kind::Committed, Some(job), Some(at + ms(4)));
    make(&ready.frame, at + ms(5))
}

fn observe(capture: &mut Capture, replies: Replies) {
    capture.observe_pending(
        &mut None::<u64>,
        || Ok(None),
        || Some(replies.target),
        |_| Ok(replies.live),
        |_| Ok(replies.native),
    );
}

fn phase_capture(phases: &[u64]) -> Capture {
    phase_capture_with(phases, |index| 65_536 + 4 * (index as u64 + 1))
}

/// `base(index)` is the enabling sequence of the index-th commitment.
fn phase_capture_with(phases: &[u64], base: impl Fn(usize) -> u64) -> Capture {
    let mut capture = Capture::new();
    capture.event(Kind::Startup, None, None);
    for (index, phase) in phases.iter().enumerate() {
        let native = committed_with(&mut capture, index as u64 + 1, ms(300 * phase), |f, at| {
            replies_at(f, at, base(index))
        });
        observe(&mut capture, native);
        capture.event(Kind::Expose, None, None);
    }
    capture.event(Kind::Shutdown, None, Some(ms(9999)));
    capture
}

fn serialize(capture: &Capture, cohort: Cohort) -> Vec<u8> {
    let mut bytes = Vec::new();
    let last_job = capture
        .events
        .iter()
        .rev()
        .find(|event| event.kind == Kind::Admit)
        .and_then(|event| event.job);
    capture
        .write(&mut bytes, Cohort { last_job, ..cohort }, true)
        .unwrap();
    bytes
}

fn verification(bytes: &[u8]) -> std::result::Result<String, String> {
    verify(Cursor::new(bytes), |_| Ok(()))
}

#[test]
fn original_request_and_deadline_round_trip_without_time_quantization() {
    let (request, _) = frame(78, Duration::new(u64::MAX - 9, 299_999_999));
    let job = JobIdentity {
        session: u64::MAX,
        epoch: 444,
        serial: 112,
        frame: request.identity(),
    };
    let at = Duration::new(u64::MAX - 4, 999_999_997);
    let deadline = at + ms(100);
    let event = Event {
        kind: Kind::Admit,
        at: Some(at),
        job: Some(job),
        admission: Some((request, deadline)),
    };
    let mut bytes = Vec::new();
    event.write(&mut bytes).unwrap();
    let parsed = Event::read(&mut Cursor::new(&bytes)).unwrap();
    assert_eq!(parsed.at, Some(at));
    assert_eq!(parsed.job, Some(job));
    assert_eq!(parsed.admission, Some((request, deadline)));
    bytes[42 + 1 + 8..42 + 1 + 12].fill(255);
    assert!(Event::read(&mut Cursor::new(bytes)).is_err());
}

#[test]
fn capacity_accounts_for_container_allocations_and_checked_overflow() {
    let mut budget = usize::MAX;
    assert!(allocated::<u64>(usize::MAX, &mut budget).is_err());
    assert!(allocated::<u8>(usize::MAX, &mut budget).is_err());
    assert!(Capture::allocate(1024).is_err());
    let capture = Capture::allocate(MAX_BYTES).unwrap();
    assert!(
        size_of::<Capture>()
            + capture.events.capacity() * size_of::<Event>()
            + capture.samples.capacity() * size_of::<Sample>()
            + capture.data.capacity()
            <= MAX_BYTES
    );
}

#[test]
fn exhaustion_and_second_pending_sample_mark_capture_incomplete() {
    let mut capture = Capture::new();
    for _ in 0..EVENTS + 1 {
        capture.event(Kind::Expose, None, None);
    }
    assert_eq!(capture.events.len(), EVENTS);
    assert!(capture.failure().is_some());
    assert!(!serialize(&capture, OWNER).ends_with(FOOTER));

    let mut capture = Capture::new();
    let (_, ready, at) = queue(&mut capture, 1, ms(0));
    capture.select(&ready, Some(at + ms(100)));
    capture.select(&ready, Some(at + ms(100)));
    assert_eq!(capture.samples.len(), 1);
    assert!(capture.failure().is_some());

    let mut capture = Capture::new();
    for serial in 1..=SAMPLES as u64 {
        let native = committed(&mut capture, serial, ms(0));
        observe(&mut capture, native);
    }
    let native = committed(&mut capture, SAMPLES as u64 + 1, ms(0));
    observe(&mut capture, native);
    assert_eq!(capture.samples.len(), SAMPLES);
    assert!(capture.failure().is_some());
}

#[test]
fn injected_native_replies_must_match_the_same_target_and_sequences() {
    for mismatch in 0..6 {
        let mut capture = Capture::new();
        let mut native = committed(&mut capture, 1, ms(0));
        let before = native.target;
        let mut after = before;
        let mut live = native.live;
        match mismatch {
            0 => after.body += 1,
            1 => after.pixmap += 1,
            2 => after.identity.sequence += 1,
            3 => live.map_state = 0,
            4 => native.native.shape.sequence += 1,
            5 => after.enabled_after = 0,
            _ => unreachable!(),
        }
        let snapshots = Cell::new(0);
        let live_reads = Cell::new(0);
        capture.observe_pending(
            &mut None::<u64>,
            || Ok(None),
            || {
                snapshots.set(snapshots.get() + 1);
                Some(if snapshots.get() == 1 { before } else { after })
            },
            |_| {
                live_reads.set(live_reads.get() + 1);
                Ok(if live_reads.get() == 1 {
                    native.live
                } else {
                    live
                })
            },
            |_| Ok(native.native),
        );
        assert!(capture.failure().is_some(), "case {mismatch}");
    }
}

#[test]
fn invalid_layout_and_truncated_or_oversized_native_images_fail() {
    for mismatch in 0..9 {
        let mut capture = Capture::new();
        let mut native = committed(&mut capture, 1, ms(300));
        match mismatch {
            0 => native.native.image.depth = 24,
            1 => native.native.layout.bpp = 24,
            2 => native.native.layout.pad = 8,
            3 => native.native.layout.image_order = 1,
            4 => native.native.layout.shifts[0] = 1,
            5 => native.native.layout.masks[0] = 127,
            6 => {
                native.native.image.data.pop();
            }
            7 => native.native.image.data.push(0),
            8 => native.native.image.visual = 3,
            _ => unreachable!(),
        }
        observe(&mut capture, native);
        assert!(capture.failure().is_some(), "case {mismatch}");
    }
}

#[test]
fn rectangle_union_accepts_equivalent_decomposition_and_disjoint_coverage() {
    let whole = [
        Rectangle {
            x: 2,
            y: 7,
            width: 3,
            height: 2,
        },
        Rectangle {
            x: 125,
            y: 5,
            width: 2,
            height: 1,
        },
    ];
    let split = [
        whole[1],
        Rectangle {
            x: 2,
            y: 7,
            width: 3,
            height: 1,
        },
        Rectangle {
            x: 2,
            y: 8,
            width: 3,
            height: 1,
        },
    ];
    let mask = rectangle_mask(whole.into_iter(), whole.len()).unwrap();
    assert_eq!(
        mask,
        rectangle_mask(split.into_iter(), split.len()).unwrap()
    );
    assert_eq!(mask.iter().map(|value| value.count_ones()).sum::<u32>(), 8);
    assert_eq!(rectangle_mask(std::iter::empty(), 0).unwrap(), [0; MASK]);
}

#[test]
fn malformed_and_oversized_rectangle_replies_fail() {
    for (x, y, width, height) in [
        (-1, 0, 1, 1),
        (0, -1, 1, 1),
        (160, 0, 1, 1),
        (0, 159, 1, 2),
        (0, 0, 0, 1),
        (0, 0, 1, 0),
        (1, 1, u16::MAX, 1),
    ] {
        assert!(rectangle_mask(
            [Rectangle {
                x,
                y,
                width,
                height
            }]
            .into_iter(),
            1
        )
        .is_err());
    }
    assert!(rectangle_mask(std::iter::empty(), RECTANGLES + 1).is_err());
    let mut capture = Capture::new();
    let mut native = committed(&mut capture, 1, ms(300));
    native.native.shape.length += 1;
    observe(&mut capture, native);
    assert!(capture.failure().is_some());
}

#[test]
fn all_cpu_fixture_phases_verify_against_injected_pixmap_and_shape() {
    let capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
    assert!(verification(&serialize(&capture, OWNER))
        .unwrap()
        .contains("6 commitments"));
    let empty = &capture.samples[4];
    assert_eq!(
        (empty.bounds, empty.anchor, empty.rectangles),
        (None, None, 0)
    );
}

#[test]
fn pixel_pma_bounds_anchor_and_shape_mismatches_fail_offline() {
    for mismatch in 0..6 {
        let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
        match mismatch {
            0 => capture.data[0] = 255,
            1 => capture.data[4 * (40 * 160 + 17)] ^= 1,
            2 => capture.data[IMAGE + MASK] ^= 1,
            3 => capture.samples[0].bounds = None,
            4 => capture.samples[0].anchor = Some(Point::new(0, 0)),
            5 => {
                capture.samples[0].rectangles = 0;
                capture.samples[0].readback.as_mut().unwrap().shape_words = 0;
            }
            _ => unreachable!(),
        }
        assert!(
            verification(&serialize(&capture, OWNER)).is_err(),
            "case {mismatch}"
        );
    }
}

#[test]
fn startup_expose_and_unobserved_phases_cannot_fill_cycle_gaps() {
    for phases in [
        &[0, 1, 2, 3, 4][..],
        &[0, 1, 2, 8, 9, 10],
        &[0, 2, 3, 4, 5],
        &[],
    ] {
        let capture = phase_capture(phases);
        assert!(verification(&serialize(
            &capture,
            Cohort {
                completions: phases.len() as u64,
                ..OWNER
            }
        ))
        .is_err());
    }
    let capture = phase_capture(&[0, 0, 1, 2, 3, 4, 5]);
    assert!(verification(&serialize(
        &capture,
        Cohort {
            completions: 7,
            ..OWNER
        }
    ))
    .is_ok());
}

#[test]
fn reconciliation_distinguishes_physical_returns_from_skips_and_commitments() {
    let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
    let shutdown = capture.events.pop().unwrap();
    let (request, _) = frame(7, ms(1800));
    let job = JobIdentity {
        session: SESSION,
        epoch: 2,
        serial: 7,
        frame: request.identity(),
    };
    capture.admitted(job, Some(ms(2100)), request, Some(ms(2200)));
    capture.event(Kind::CanceledPending, Some(job), Some(ms(2120)));
    capture.event(Kind::Expired, Some(job), Some(ms(2200)));
    capture.event(Kind::Obsolete, Some(job), Some(ms(2220)));
    let (job, ready, at) = queue(&mut capture, 8, ms(2100));
    capture.select(&ready, Some(at + ms(100)));
    capture.event(Kind::RefusedExpired, Some(job), Some(at + ms(100)));
    capture.event(Kind::Skipped, Some(job), None);
    capture.discard();
    capture.record(shutdown);
    let accepted = serialize(
        &capture,
        Cohort {
            completions: 8,
            ..OWNER
        },
    );
    assert!(verification(&accepted).unwrap().contains("commitments: 6"));
    assert!(verification(&serialize(&capture, OWNER)).is_err());
    capture.events.insert(
        capture.events.len() - 1,
        capture.events[capture.events.len() - 2],
    );
    assert!(verification(&serialize(
        &capture,
        Cohort {
            completions: 8,
            ..OWNER
        }
    ))
    .is_err());
}

#[test]
fn bounded_format_rejects_truncation_invalid_fields_duplicate_ids_and_extra_bytes() {
    let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
    let mut bytes = serialize(&capture, OWNER);
    for cut in [0, HEADER.len(), bytes.len() / 2, bytes.len() - 1] {
        assert!(verification(&bytes[..cut]).is_err());
    }
    bytes.push(0);
    assert!(verification(&bytes).is_err());
    bytes[HEADER.len() + 19..HEADER.len() + 27].fill(255);
    assert!(verification(&bytes).is_err());
    capture.samples[1].job = capture.samples[0].job;
    assert!(verification(&serialize(&capture, OWNER)).is_err());
    assert!(verify(
        Cursor::new(serialize(&phase_capture(&[0, 1, 2, 3, 4, 5]), OWNER)),
        |_| Err("worker contradiction".into())
    )
    .is_err());
}

#[test]
fn zero_work_expected_rejection_requires_distinct_owner_evidence() {
    let capture = phase_capture(&[]);
    let negative = Cohort {
        negative: true,
        completions: 0,
        owner_proof: 255,
        ..OWNER
    };
    assert!(verification(&serialize(&capture, negative))
        .unwrap()
        .contains("initialization rejection"));
    assert!(verification(&serialize(
        &capture,
        Cohort {
            owner_proof: 127,
            ..negative
        }
    ))
    .is_err());
    assert!(verification(&serialize(
        &capture,
        Cohort {
            completions: 1,
            ..negative
        }
    ))
    .is_err());
    assert!(verification(&serialize(
        &capture,
        Cohort {
            negative: false,
            owner_proof: 127,
            ..negative
        }
    ))
    .is_err());
}

fn checked_owner() -> (
    ProbeRuntime,
    ManagedProbeWindow,
    BodyPresentation<SyntheticProducer>,
    Instant,
) {
    use crate::body_presentation::{BodyPresentation, FrameKind};
    let origin = Instant::now();
    let mut presentation = BodyPresentation::new(SyntheticProducer::new()).unwrap();
    let mut runtime = ProbeRuntime::with_presentation(
        presentation.initial_extent(),
        FrameTiming::new(Some(ms(300))),
    )
    .placed_at(Point::new(24, 55));
    runtime.body = BodyAvailability::Ready;
    runtime.animated_shape_limit = Some(262_140);
    let window = ManagedProbeWindow {
        window_resource: Default::default(),
        colormap_resource: Default::default(),
        window: 6,
        colormap: 2,
        wm_delete_window: 3,
        wm_protocols: 4,
        requested_origin: Point::new(24, 55),
        confirmed_origin: Point::new(24, 55),
        in_flight_moves: Default::default(),
        superseded_moves: Default::default(),
        width: 160,
        height: 160,
    };
    runtime
        .present_frame_with(
            &mut presentation,
            FrameKind::Initial,
            false,
            || origin,
            |frames, request, frame, input, pointer| {
                let mut coverage = AnimatedCoverage {
                    input,
                    pointer,
                    maximum_request_bytes: 262_140,
                    set_input: |_| Ok(65_537),
                    release: || Ok(()),
                };
                frames
                    .publish_with_admission(
                        request,
                        frame,
                        |_, _| Ok(()),
                        |_| Ok(()),
                        Some(&mut coverage),
                        |_, _| Ok(true),
                    )
                    .map(|publication| match publication {
                        PreparedPublication::Committed(sequence) => sequence,
                        PreparedPublication::Skipped => panic!("startup skipped"),
                    })
            },
            |_| Ok(()),
        )
        .unwrap();
    // Simulate the accepted checked MapNotify readiness boundary.
    runtime.input_fence.enabled_after = Some(65_537);
    (runtime, window, presentation, origin)
}

#[test]
fn owner_snapshot_rejects_fenced_destroyed_invalidated_and_unsettled_targets() {
    let (mut runtime, mut window, _, _) = checked_owner();
    let capture_target = |runtime: &ProbeRuntime, window: &ManagedProbeWindow| {
        crate::observation_target(runtime, window, 7, false)
    };
    assert!(capture_target(&runtime, &window).is_some());
    runtime.input_fence.blocked = true;
    assert!(capture_target(&runtime, &window).is_none());
    runtime.input_fence.blocked = false;
    runtime.input_fence.empty_confirmed = true;
    assert!(capture_target(&runtime, &window).is_none());
    runtime.input_fence.empty_confirmed = false;
    window.requested_origin.x += 1;
    assert!(capture_target(&runtime, &window).is_none());
    window.requested_origin = window.confirmed_origin;
    runtime.body = BodyAvailability::Destroyed;
    assert!(capture_target(&runtime, &window).is_none());
    runtime.body = BodyAvailability::Ready;
    runtime.frames.invalidate();
    assert!(capture_target(&runtime, &window).is_none());
}

fn fake_worker() -> PathBuf {
    std::env::var_os("DESKTOPROOMIE_MANAGED_FIXTURE")
        .expect("explicit fake-worker required")
        .into()
}

fn supervise(
    runtime: &mut ProbeRuntime,
    origin: Instant,
    now: Instant,
    check: impl Fn(&ManagedSupervisor) -> bool,
) {
    let managed = runtime.managed.as_mut().unwrap();
    let limit = Instant::now() + Duration::from_secs(4);
    while !check(managed) {
        assert!(
            Instant::now() < limit,
            "fixture never reached expected phase"
        );
        let ready = managed.wait_until(Instant::now() + ms(20)).unwrap();
        managed.progress(ready, now.max(origin)).unwrap();
    }
}

#[test]
fn actual_managed_turn_records_refusal_and_timing_failure_without_changing_authority() {
    run_checked_turn(true, false, false);
    run_checked_turn(false, true, false);
    run_checked_turn(false, false, true);
}

fn run_checked_turn(refuse: bool, timing_failure: bool, exhausted: bool) {
    let (mut runtime, mut window, mut presentation, origin) = checked_owner();
    let worker = fake_worker();
    let mut managed = ManagedSupervisor::spawn(
        Fixture {
            executable: &worker,
            args: &["normal"],
            session: SESSION,
            policy: Policy::default(),
        },
        origin,
    )
    .unwrap();
    let mut evidence = Capture::new();
    evidence.event(Kind::Startup, None, None);
    if exhausted {
        evidence.fail("injected capture failure");
    }
    managed.evidence = Some(evidence);
    runtime.managed = Some(managed);
    supervise(&mut runtime, origin, origin, |managed| {
        managed.outcome().phase == Phase::Ready && managed.drained()
    });
    runtime
        .refresh_frame_eligibility(origin, &window, false)
        .unwrap();
    let admitted = origin + ms(300);
    let request = runtime
        .frames
        .frame_request(
            ActionIntent {
                action: Action::Idle,
                facing: Facing::Neutral,
            },
            ms(300),
            ms(40),
        )
        .unwrap();
    assert!(runtime
        .managed
        .as_mut()
        .unwrap()
        .admit(request, admitted)
        .unwrap()
        .is_some());
    let observed = admitted + ms(10);
    supervise(&mut runtime, origin, observed, |managed| {
        managed.ready().is_some() && managed.drained()
    });
    let mut buffered = None;
    let peeks = Cell::new(0);
    let uploads = Cell::new(0);
    let clock = Cell::new(observed);
    let result = runtime.managed_presentation_turn(
        &mut window,
        &mut presentation,
        None,
        || false,
        || None,
        || clock.get(),
        &mut buffered,
        || {
            peeks.set(peeks.get() + 1);
            Ok((refuse && peeks.get() == 2).then_some(91))
        },
        |frames: &mut FrameGeometry, request, frame, input, pointer, admit| {
            let mut coverage = AnimatedCoverage {
                input,
                pointer,
                maximum_request_bytes: 262_140,
                set_input: |_| Ok(65_538u64),
                release: || Ok(()),
            };
            frames.publish_with_admission(
                request,
                frame,
                |_, _| {
                    uploads.set(uploads.get() + 1);
                    Ok(())
                },
                |_| {
                    if timing_failure {
                        clock.set(origin);
                    }
                    Ok(())
                },
                Some(&mut coverage as &mut dyn CoverageCutover),
                admit,
            )
        },
        |_, _| Ok(()),
    );
    let managed = runtime.managed.as_mut().unwrap();
    let recorded = &managed.evidence.as_ref().unwrap().events;
    let has = |kind| recorded.iter().any(|event| event.kind == kind);
    if refuse {
        assert!(!result.unwrap());
        assert_eq!(buffered, Some(91));
        assert!(has(Kind::Refused) && has(Kind::Skipped) && !has(Kind::Committed));
        assert_eq!(uploads.get(), 0);
    } else if timing_failure {
        assert!(result.is_err());
        assert_eq!(uploads.get(), 1);
        assert!(
            has(Kind::Admitted)
                && has(Kind::Committed)
                && has(Kind::Unusable)
                && !has(Kind::Observed)
        );
    } else {
        assert!(result.unwrap());
        assert_eq!(uploads.get(), 1);
        assert!(managed.evidence.as_ref().unwrap().failure().is_some());
    }
    let stop = Instant::now();
    assert!(managed
        .reap_after_host_cleanup_with(|| observed + stop.elapsed())
        .is_ok());
}

#[test]
fn buffered_event_is_preserved_and_makes_observation_incomplete() {
    for found_at_end in [false, true] {
        let mut capture = Capture::new();
        let native = committed(&mut capture, 1, ms(0));
        let polls = Cell::new(0);
        let queries = Cell::new(0);
        let mut buffered = None;
        capture.observe_pending(
            &mut buffered,
            || {
                polls.set(polls.get() + 1);
                Ok((polls.get() == if found_at_end { 2 } else { 1 }).then_some(95))
            },
            || Some(native.target),
            |_| Ok(native.live),
            |_| {
                queries.set(queries.get() + 1);
                Ok(native.native)
            },
        );
        assert_eq!(buffered, Some(95));
        assert_eq!(queries.get(), usize::from(found_at_end));
        assert!(capture.failure().is_some());
        assert!(!capture
            .events
            .iter()
            .any(|event| event.kind == Kind::Observed));
    }
}

#[test]
fn launcher_flushes_a_distinct_negative_proof_and_keeps_host_error_first() {
    use crate::managed_vulkan::{verify_evidence, NativeVulkanLaunch, OwnerObservation};
    use roomie_worker_supervisor::machine::{Failure, Outcome, Shutdown};
    use std::{
        fs,
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
        sync::atomic::{AtomicUsize, Ordering},
    };
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "roomie-negative-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    {
        let worker = fake_worker();
        let driver = root.join("unavailable.json");
        fs::write(&driver, r#"{"file_format_version":"1.0.0","ICD":{"library_path":"/nonexistent/desktoproomie-unavailable-vulkan.so","api_version":"1.3.0"}}"#).unwrap();
        let launch = |leaf: &str| {
            NativeVulkanLaunch::parse([
                "--worker",
                worker.to_str().unwrap(),
                "--driver",
                driver.to_str().unwrap(),
                "--duration",
                "2",
                "--adapter",
                "hardware",
                "--session",
                "9",
                "--report-directory",
                root.join(leaf).to_str().unwrap(),
                "--evidence",
                "expected-initialization-rejection",
            ])
            .unwrap()
        };
        let observation = || OwnerObservation {
            supervisor: Some(Outcome {
                session: SESSION,
                initialize_transmitted: true,
                job: None,
                phase: Phase::Exited,
                failure: Some(Failure::BackendFault),
                unresolved: None,
                stopped: true,
                reaped: true,
                termination_requested: false,
                shutdown: Shutdown::Confirmed,
            }),
            ..OwnerObservation::default()
        };
        let mut report = String::from("roomie_acceptance_report=1\ncomplete=0\nkind_hex=6e61746976652d76756c6b616e\nexit=Controlled\ntelemetry_available=1\n");
        for key in [
            "initialization_complete",
            "initialization_ns",
            "device_initialization_ns",
            "pipeline_initialization_ns",
            "submission_attempts",
            "accepted_submissions",
            "confirmed_completions",
            "native_gpu_completions",
            "map_requests",
            "map_callbacks",
            "successful_maps",
            "unmaps",
            "timed_operations",
            "staging_allocations",
            "staging_reuses",
            "staging_retirements",
            "peak_outstanding",
            "encode_ns",
            "submit_ns",
            "wait_ns",
            "map_ns",
            "repack_ns",
            "uncertain_release",
            "telemetry_error",
        ] {
            report.push_str(&format!("{key}=0\n"));
        }
        report.push_str("controlled_release=1\ncomplete=1\n");
        let write = |launch: &NativeVulkanLaunch| {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(launch.report_directory().join("worker.telemetry"))
                .unwrap()
                .write_all(report.as_bytes())
                .unwrap();
        };
        let good = launch("negative");
        write(&good);
        let successful = good.classify(
            Some(phase_capture(&[])),
            (true, Some(0)),
            None,
            None,
            observation(),
        );
        assert!(successful.successful(), "{:?}", successful.failures);
        assert!(verify_evidence(good.report_directory())
            .unwrap()
            .contains("initialization rejection"));
        let unrelated = launch("bad");
        write(&unrelated);
        let failure = unrelated.classify(
            Some(phase_capture(&[])),
            (false, Some(0)),
            None,
            None,
            observation(),
        );
        assert!(!failure.successful());
        assert!(verify_evidence(unrelated.report_directory()).is_err());
        // A previously written evidence path causes an exclusive-write error.
        let failure = good.classify(
            Some(phase_capture(&[])),
            (true, Some(0)),
            Some("original host failure".into()),
            Some("later reap failure".into()),
            observation(),
        );
        assert_eq!(failure.failures[0], "host: original host failure");
        assert_eq!(failure.failures[1], "reaping: later reap failure");
        assert!(failure.failures.last().unwrap().contains("evidence write"));
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn checked_owner_and_worker_fixture_produce_an_offline_verifiable_cycle() {
    use std::cell::RefCell;
    use std::os::unix::net::UnixListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "roomie-i2-{}-{}.sock",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let listener = UnixListener::bind(&path).unwrap();
    listener.set_nonblocking(true).unwrap();
    let (mut runtime, mut window, mut presentation, origin) = checked_owner();
    let worker = fake_worker();
    let mut managed = ManagedSupervisor::spawn(
        Fixture {
            executable: &worker,
            args: &["managed-script", path.to_str().unwrap()],
            session: SESSION,
            policy: Policy::default(),
        },
        origin,
    )
    .unwrap();
    let mut capture = Capture::new();
    capture.event(Kind::Startup, None, None);
    managed.evidence = Some(capture);
    runtime.managed = Some(managed);
    supervise(&mut runtime, origin, origin, |managed| {
        managed.outcome().phase == Phase::Ready && managed.drained()
    });
    runtime
        .refresh_frame_eligibility(origin, &window, false)
        .unwrap();
    let connected_by = Instant::now() + Duration::from_secs(3);
    let mut gate = loop {
        match listener.accept() {
            Ok((gate, _)) => break gate,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < connected_by);
                std::thread::sleep(ms(1));
            }
            Err(error) => panic!("{error}"),
        }
    };
    std::fs::remove_file(path).unwrap();
    gate.set_read_timeout(Some(Duration::from_secs(3))).unwrap();

    // These are injected checked server states. The bytes come from the
    // transport upload and the rectangles from checked installation.
    let image = RefCell::new(Vec::<u8>::new());
    let startup_shape = runtime
        .frames
        .require_committed()
        .unwrap()
        .metadata
        .hit_region()
        .spans()
        .iter()
        .map(|span| Rectangle {
            x: span.start_x as i16,
            y: span.y as i16,
            width: (span.end_x - span.start_x) as u16,
            height: 1,
        })
        .collect::<Vec<_>>();
    let shape = RefCell::new(startup_shape);
    for interval in 5..11 {
        let now = origin + ms(interval * 300);
        let mut buffered = None::<u32>;
        let mut turn = |runtime: &mut ProbeRuntime| {
            runtime
                .managed_presentation_turn(
                    &mut window,
                    &mut presentation,
                    None,
                    || false,
                    || None,
                    || now,
                    &mut buffered,
                    || Ok(None),
                    |frames, request, frame, input, pointer, admit| {
                        let mut coverage = AnimatedCoverage {
                            input,
                            pointer,
                            maximum_request_bytes: 262_140,
                            set_input: |rectangles| {
                                *shape.borrow_mut() = rectangles;
                                Ok(65_537u64)
                            },
                            release: || Ok(()),
                        };
                        frames.publish_with_admission(
                            request,
                            frame,
                            |_, pixels| {
                                *image.borrow_mut() = pixels.to_vec();
                                Ok(())
                            },
                            |_| Ok(()),
                            Some(&mut coverage),
                            admit,
                        )
                    },
                    |_, _| panic!("checked transport should stay usable"),
                )
                .unwrap()
        };
        assert!(!turn(&mut runtime));
        supervise(&mut runtime, origin, now, |managed| {
            managed.outcome().job.is_some_and(|job| {
                job.transmission == roomie_worker_supervisor::machine::Transmission::Complete
            })
        });
        let mut marker = [0];
        gate.read_exact(&mut marker).unwrap();
        assert_eq!(marker, *b"R");
        gate.write_all(b"F").unwrap();
        gate.read_exact(&mut marker).unwrap();
        assert_eq!(marker, *b"W");
        supervise(&mut runtime, origin, now, |managed| {
            managed.ready().is_some() && managed.drained()
        });
        assert!(turn(&mut runtime));
        let target = crate::observation_target(&runtime, &window, 7, false).unwrap();
        let managed = runtime.managed.as_mut().unwrap();
        let capture = managed.evidence.as_mut().unwrap();
        let shape = shape.borrow().clone();
        let native = NativeReplies {
            layout: Layout {
                visual: 3,
                pict_format: 4,
                masks: [255; 4],
                shifts: [0, 8, 16, 24],
                format_depth: 32,
                bpp: 32,
                image_order: 0,
                pad: 32,
                reply_depth: 0,
                reply_visual: 0,
                reply_bytes: 0,
            },
            image_sequence: 65_538 + 4 * interval,
            shape_sequence: 65_539 + 4 * interval,
            image_at: ms(interval * 300),
            shape_at: ms(interval * 300),
            image: GetImageReply {
                depth: 32,
                sequence: (65_538 + 4 * interval) as u16,
                visual: 0,
                data: image.borrow().clone(),
            },
            shape: GetRectanglesReply {
                ordering: ClipOrdering::UNSORTED,
                sequence: (65_539 + 4 * interval) as u16,
                length: shape.len() as u32 * 2,
                rectangles: shape,
            },
        };
        capture.observe_pending(
            &mut buffered,
            || Ok(None),
            || Some(target),
            |_| {
                Ok(LiveBody {
                    map_state: 2,
                    visual: 3,
                    depth: 32,
                    override_redirect: false,
                    root: 1,
                    width: 160,
                    height: 160,
                    border: 0,
                    same_screen: true,
                    origin: target.origin,
                })
            },
            |_| Ok(native),
        );
        assert_eq!(capture.failure(), None);
    }
    let managed = runtime.managed.as_mut().unwrap();
    let stop = Instant::now();
    managed
        .reap_after_host_cleanup_with(|| origin + ms(3300) + stop.elapsed())
        .unwrap();
    let capture = managed.evidence.as_ref().unwrap();
    assert!(verification(&serialize(capture, OWNER))
        .unwrap()
        .contains("6 commitments"));
}

#[test]
fn cross_commitment_native_sequences_must_strictly_advance_across_wrap() {
    let phases = [0, 1, 2, 3, 4, 5];
    let verify_with = |base: &dyn Fn(usize) -> u64| {
        verification(&serialize(&phase_capture_with(&phases, base), OWNER))
    };
    // Positive: increasing, including the 16-bit reply wrap (65_535 -> 65_536).
    assert!(verify_with(&|i| 65_530 + 3 * i as u64).is_ok());
    assert!(verify_with(&|i| u64::from(u16::MAX) - 1 + 3 * i as u64).is_ok());
    // Adjacent requests: next GetImage = previous SHAPE + 1 is still ordered.
    assert!(verify_with(&|i| 65_536 + 2 * i as u64).is_ok());
    // Negative: next GetImage equals the previous SHAPE request sequence.
    assert!(verify_with(&|i| 65_536 + i as u64).is_err());
    // Negative: a later commitment's sequences move backwards (u64) while the
    // low 16 bits would look ordered.
    assert!(verify_with(&|i| if i == 3 {
        65_536 + 4
    } else {
        65_536 + 4 * i as u64
    })
    .is_err());
    assert!(verify_with(&|i| if i == 3 { 3 } else { 65_536 + 4 * i as u64 }).is_err());
    // Negative: sequence regression exactly at the wrap boundary.
    assert!(verify_with(&|i| match i {
        0 => 65_533,
        1 => 65_530,
        _ => 70_000 + 4 * i as u64,
    })
    .is_err());
    // Negative: identical sequences replayed for every commitment.
    assert!(verify_with(&|_| 65_537).is_err());
}

#[test]
fn publication_admission_after_shutdown_is_rejected_but_late_settlement_is_not() {
    let base = || {
        let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
        let shutdown = capture.events.pop().unwrap();
        (capture, shutdown)
    };
    let cohort = |completions| Cohort {
        completions,
        ..OWNER
    };
    // Rejected: selected before shutdown, admitted, committed and observed after it.
    let (mut capture, _) = base();
    let (job, ready, at) = queue(&mut capture, 7, ms(1800));
    capture.select(&ready, Some(at + ms(100)));
    capture.event(Kind::Shutdown, None, Some(at + ms(3)));
    capture.event(Kind::Admitted, Some(job), Some(at + ms(3)));
    capture.event(Kind::Committed, Some(job), Some(at + ms(4)));
    observe(&mut capture, replies(&ready.frame, at + ms(5)));
    assert!(verification(&serialize(&capture, cohort(7))).is_err());
    // Accepted: the same admission and observation before shutdown.
    let (mut capture, shutdown) = base();
    let native = committed(&mut capture, 7, ms(1800));
    observe(&mut capture, native);
    capture.record(shutdown);
    assert!(verification(&serialize(&capture, cohort(7))).is_ok());
    // Accepted: legitimate late settlement of canceled work and a post-shutdown skip.
    let (mut capture, _) = base();
    let (request, _) = frame(7, ms(1800));
    let job = JobIdentity {
        session: SESSION,
        epoch: 2,
        serial: 7,
        frame: request.identity(),
    };
    capture.admitted(job, Some(ms(2100)), request, Some(ms(2200)));
    capture.event(Kind::CanceledPending, Some(job), Some(ms(2120)));
    capture.event(Kind::Shutdown, None, Some(ms(2120)));
    capture.event(Kind::Expired, Some(job), Some(ms(2200)));
    capture.event(Kind::Obsolete, Some(job), Some(ms(2210)));
    assert!(verification(&serialize(&capture, cohort(7))).is_ok());
}

/// Complete valid cycle where `mutate(index, replies)` may alter each sample.
fn mutated_capture(mutate: impl Fn(usize, &mut Replies)) -> Capture {
    let mut capture = Capture::new();
    capture.event(Kind::Startup, None, None);
    for (index, phase) in [0u64, 1, 2, 3, 4, 5].iter().enumerate() {
        let mut native = committed(&mut capture, index as u64 + 1, ms(300 * phase));
        mutate(index, &mut native);
        observe(&mut capture, native);
        capture.event(Kind::Expose, None, None);
    }
    capture.event(Kind::Shutdown, None, Some(ms(9999)));
    capture
}

#[test]
fn native_resource_identity_is_fixed_within_a_cohort() {
    let check = |mutate: &dyn Fn(usize, &mut Replies)| {
        verification(&serialize(&mutated_capture(mutate), OWNER))
    };
    assert!(check(&|_, _| {}).is_ok());
    // Origin changes legitimately (live and target stay consistent).
    assert!(check(&|i, n| {
        if i == 3 {
            n.target.origin = Point::new(30, 61);
            n.live.origin = n.target.origin;
        }
    })
    .is_ok());
    // Negative: window and backing pixmap both change, bytes/sequences intact.
    assert!(check(&|i, n| {
        if i == 3 {
            n.target.body = 16;
            n.target.pixmap = 17;
        }
    })
    .is_err());
    assert!(check(&|i, n| {
        if i == 3 {
            n.target.body = 16;
        }
    })
    .is_err());
    assert!(check(&|i, n| {
        if i == 3 {
            n.target.pixmap = 17;
        }
    })
    .is_err());
    assert!(check(&|i, n| {
        if i == 3 {
            n.live.root = 2;
        }
    })
    .is_err());
    assert!(check(&|i, n| {
        if i == 3 {
            n.live.visual = 5;
            n.native.layout.visual = 5;
        }
    })
    .is_err());
    assert!(check(&|i, n| {
        if i == 3 {
            n.native.layout.pict_format = 9;
        }
    })
    .is_err());
}

#[test]
fn shutdown_cannot_split_admission_commitment_and_observation() {
    let cohort = |completions| Cohort {
        completions,
        ..OWNER
    };
    let split = |before: Kind| {
        let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
        capture.events.pop().unwrap();
        let (job, ready, at) = queue(&mut capture, 7, ms(1800));
        capture.select(&ready, Some(at + ms(100)));
        capture.event(Kind::Admitted, Some(job), Some(at + ms(3)));
        if before == Kind::Committed {
            capture.event(Kind::Shutdown, None, Some(at + ms(4)));
        }
        capture.event(Kind::Committed, Some(job), Some(at + ms(4)));
        if before == Kind::Observed {
            capture.event(Kind::Shutdown, None, Some(at + ms(5)));
        }
        if before == Kind::Admitted {
            return None;
        }
        observe(&mut capture, replies(&ready.frame, at + ms(5)));
        if before == Kind::Shutdown {
            capture.event(Kind::Shutdown, None, Some(at + ms(6)));
        }
        Some(verification(&serialize(&capture, cohort(7))))
    };
    assert!(split(Kind::Committed).unwrap().is_err());
    assert!(split(Kind::Observed).unwrap().is_err());
    // Positive: complete transaction and observation, then shutdown.
    assert!(split(Kind::Shutdown).unwrap().is_ok());
    // Positive: final refusal and skip after a shutdown that follows selection.
    let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
    capture.events.pop().unwrap();
    let (job, ready, at) = queue(&mut capture, 7, ms(1800));
    capture.select(&ready, Some(at + ms(100)));
    capture.event(Kind::Shutdown, None, Some(at + ms(3)));
    capture.event(Kind::Refused, Some(job), Some(at + ms(4)));
    capture.event(Kind::Skipped, Some(job), None);
    capture.discard();
    assert!(verification(&serialize(&capture, cohort(7))).is_ok());
}

/// Whole-file check of one pending job (serial 7) after a valid cycle.
/// `(kind, owner time in ms)`; `None` marks untimed events.
fn pending_job_history(events: &[(Kind, Option<u64>)]) -> std::result::Result<String, String> {
    let mut capture = phase_capture(&[0, 1, 2, 3, 4, 5]);
    capture.events.pop().unwrap();
    let (request, _) = frame(7, ms(1800));
    let job = JobIdentity {
        session: SESSION,
        epoch: 2,
        serial: 7,
        frame: request.identity(),
    };
    capture.admitted(job, Some(ms(2100)), request, Some(ms(2200)));
    for &(kind, at) in events {
        let owner = matches!(kind, Kind::Shutdown | Kind::Expose).then_some(None::<JobIdentity>);
        capture.event(kind, owner.unwrap_or(Some(job)), at.map(ms));
    }
    if !events.iter().any(|event| event.0 == Kind::Shutdown) {
        capture.event(Kind::Shutdown, None, Some(ms(9999)));
    }
    verification(&serialize(
        &capture,
        Cohort {
            completions: 7,
            ..OWNER
        },
    ))
}

#[test]
fn obsolete_completion_requires_cancellation_expiry_or_closure() {
    use Kind::*;
    let ok = |events: &[(Kind, Option<u64>)]| {
        let r = pending_job_history(events);
        assert!(r.is_ok(), "{events:?} {r:?}")
    };
    let err = |events: &[(Kind, Option<u64>)]| {
        let error = pending_job_history(events).unwrap_err();
        assert!(
            error.contains("contradictory owner event"),
            "{events:?} {error}"
        );
    };
    // Fresh, uncanceled, unexpired completion cannot be obsolete.
    err(&[(Obsolete, Some(2110))]);
    // Cancellation or expiry authorizes it; late settlement needs the Expired record.
    ok(&[(CanceledPending, Some(2120)), (Obsolete, Some(2130))]);
    ok(&[(Expired, Some(2200)), (Obsolete, Some(2200))]);
    ok(&[
        (CanceledPending, Some(2120)),
        (Expired, Some(2200)),
        (Obsolete, Some(2300)),
    ]);
    err(&[(CanceledPending, Some(2120)), (Obsolete, Some(2200))]);
    err(&[(CanceledPending, Some(2120)), (Obsolete, Some(9000))]);
    // R2-F01: shutdown with the job pending needs its earlier cancellation record.
    err(&[(Shutdown, Some(2105)), (Obsolete, Some(2110))]);
    err(&[
        (Shutdown, Some(2105)),
        (CanceledPending, Some(2106)),
        (Obsolete, Some(2110)),
    ]);
    err(&[
        (Shutdown, Some(2105)),
        (Expired, Some(2200)),
        (Obsolete, Some(2200)),
    ]);
    ok(&[
        (CanceledPending, Some(2105)),
        (Shutdown, Some(2105)),
        (Obsolete, Some(2110)),
    ]);
    ok(&[
        (CanceledPending, Some(2101)),
        (Shutdown, Some(2105)),
        (Obsolete, Some(2110)),
    ]);
    // Genuine late physical settlement after shutdown, with the expiry record.
    ok(&[
        (CanceledPending, Some(2105)),
        (Shutdown, Some(2105)),
        (Expired, Some(2200)),
        (Obsolete, Some(2210)),
    ]);
    err(&[
        (CanceledPending, Some(2105)),
        (Shutdown, Some(2105)),
        (Obsolete, Some(2210)),
    ]);
    // Cancellation and expiry before shutdown remain valid for an already expired job.
    ok(&[
        (CanceledPending, Some(2120)),
        (Expired, Some(2200)),
        (Shutdown, Some(2210)),
        (Obsolete, Some(2210)),
    ]);
    err(&[
        (Expired, Some(2200)),
        (Shutdown, Some(2210)),
        (Obsolete, Some(2210)),
    ]);
    // A real frame arriving at or after the deadline is preceded by Expired.
    err(&[(Frame, Some(2200))]);
    // R4-F01: such a delivery is recorded as Obsolete, never Frame then D1Obsolete.
    err(&[
        (Expired, Some(2200)),
        (Frame, Some(2200)),
        (D1Obsolete, Some(2200)),
    ]);
    err(&[
        (Expired, Some(2200)),
        (Frame, Some(2200)),
        (Ready, Some(2200)),
    ]);
    ok(&[
        (Frame, Some(2150)),
        (Ready, Some(2150)),
        (Selected, None),
        (Refused, Some(2160)),
        (Skipped, None),
    ]);
}

/// Accept-level table over one job's complete producer sequence
/// `Admit Frame Ready Selected Admitted Committed Observed`, inserting Expose or
/// Shutdown at every gap (R2-F02 and the shutdown grammar).
#[test]
fn owner_turn_gaps_admit_only_events_the_producers_can_interleave() {
    use Kind::*;
    let (request, _) = frame(1, ms(0));
    let job = JobIdentity {
        session: SESSION,
        epoch: 2,
        serial: 1,
        frame: request.identity(),
    };
    let run = |events: &[(Kind, Option<u64>)]| -> io::Result<()> {
        let mut trace = Trace::new()?;
        trace.accept(
            Event {
                kind: Startup,
                at: None,
                job: None,
                admission: None,
            },
            SESSION,
        )?;
        trace.accept(
            Event {
                kind: Admit,
                at: Some(ms(0)),
                job: Some(job),
                admission: Some((request, ms(100))),
            },
            SESSION,
        )?;
        for &(kind, at) in events {
            let owner = matches!(kind, Shutdown | Expose);
            trace.accept(
                Event {
                    kind,
                    at: at.map(ms),
                    job: (!owner).then_some(job),
                    admission: None,
                },
                SESSION,
            )?;
        }
        Ok(())
    };
    let sequence = [
        (Frame, Some(2)),
        (Ready, Some(2)),
        (Selected, None),
        (Admitted, Some(3)),
        (Committed, Some(4)),
        (Observed, Some(5)),
    ];
    // Gap g sits before sequence[g]; g == 6 is after Observed. Expose is
    // dispatched between owner turns only, never inside `accept_report`
    // (gap 1, R3-F06). Shutdown additionally needs prior cancellation of
    // pending work or a ready candidate, so it is checked with the
    // cancellation witnesses supplied where the producer records them.
    let expose_ok = [true, false, true, false, false, false, true];
    for (gap, allowed) in expose_ok.into_iter().enumerate() {
        let mut events = sequence.to_vec();
        events.insert(gap, (Expose, None));
        assert_eq!(run(&events).is_ok(), allowed, "Expose at gap {gap}");
    }
    // Shutdown with no cancellation witness: only after selection has begun... the
    // Selected gap (final refusal), or after the observation.
    let shutdown_plain = [false, false, false, true, false, false, true];
    for (gap, allowed) in shutdown_plain.into_iter().enumerate() {
        let mut events = sequence.to_vec();
        events.insert(gap, (Shutdown, Some([1, 2, 2, 2, 3, 4, 5][gap])));
        // Later events must remain monotone; compare only the insertion result.
        let prefix = &events[..=gap];
        assert_eq!(run(prefix).is_ok(), allowed, "Shutdown at gap {gap}");
    }
    // Shutdown with the cancellation witness recorded before it.
    assert!(run(&[(CanceledPending, Some(1)), (Shutdown, Some(1))]).is_ok());
    assert!(run(&[
        (Frame, Some(2)),
        (Ready, Some(2)),
        (CanceledReady, Some(3)),
        (Shutdown, Some(3)),
    ])
    .is_ok());
    assert!(run(&[(Frame, Some(2)), (Ready, Some(2)), (Shutdown, Some(3))]).is_err());
    // A refusal after the shutdown is legitimate; a successful admission is not.
    assert!(run(&[
        (Frame, Some(2)),
        (Ready, Some(2)),
        (Selected, None),
        (Shutdown, Some(3)),
        (Refused, Some(3)),
        (Skipped, None),
    ])
    .is_ok());
    // Expose never splits selection from its refusal, and is fine afterwards.
    assert!(run(&[
        (Frame, Some(2)),
        (Ready, Some(2)),
        (Selected, None),
        (Refused, Some(3)),
        (Expose, None),
    ])
    .is_err());
    assert!(run(&[
        (Frame, Some(2)),
        (Ready, Some(2)),
        (Selected, None),
        (Refused, Some(3)),
        (Skipped, None),
        (Expose, None),
    ])
    .is_ok());
}

#[test]
fn expose_cannot_split_a_complete_commitment_but_may_surround_it() {
    let complete = || phase_capture(&[0, 1, 2, 3, 4, 5]);
    let expose = |capture: &Capture| {
        *capture
            .events
            .iter()
            .find(|event| event.kind == Kind::Expose)
            .unwrap()
    };
    let last = |capture: &Capture, kind| {
        capture
            .events
            .iter()
            .rposition(|event| event.kind == kind)
            .unwrap()
    };
    assert!(verification(&serialize(&complete(), OWNER)).is_ok());
    for kind in [Kind::Admitted, Kind::Committed, Kind::Observed] {
        let mut capture = complete();
        let event = expose(&capture);
        let at = last(&capture, kind);
        // Before the event: splits a transaction. After Observed: between turns.
        capture.events.insert(at, event);
        let error = verification(&serialize(&capture, OWNER));
        assert!(
            error
                .as_ref()
                .is_err_and(|e| e.contains("contradictory owner event")),
            "{kind:?} {error:?}"
        );
    }
    // Between turns: before selection (after readiness) and after observation.
    for (kind, offset) in [(Kind::Selected, 0), (Kind::Observed, 1)] {
        let mut capture = complete();
        let event = expose(&capture);
        let at = last(&capture, kind);
        capture.events.insert(at + offset, event);
        assert!(
            verification(&serialize(&capture, OWNER)).is_ok(),
            "{kind:?}"
        );
    }
}

#[test]
fn shutdown_needs_ready_cancellation_and_cannot_split_frame_settlement() {
    use Kind::*;
    let rejected = |events: &[(Kind, Option<u64>)]| {
        let error = pending_job_history(events).unwrap_err();
        assert!(
            error.contains("contradictory owner event"),
            "{events:?} {error}"
        );
    };
    // R3-F03: a ready candidate is canceled (CanceledReady) before Shutdown, never after.
    rejected(&[
        (Frame, Some(2150)),
        (Ready, Some(2150)),
        (Shutdown, Some(2160)),
        (CanceledReady, Some(2160)),
    ]);
    assert!(pending_job_history(&[
        (Frame, Some(2150)),
        (Ready, Some(2150)),
        (CanceledReady, Some(2160)),
        (Shutdown, Some(2160)),
    ])
    .is_ok());
    // R3-F04: `accept_report` records Frame and its Ready/D1Obsolete result together.
    rejected(&[
        (Frame, Some(2150)),
        (Shutdown, Some(2160)),
        (Ready, Some(2160)),
    ]);
    rejected(&[
        (Frame, Some(2150)),
        (Shutdown, Some(2160)),
        (D1Obsolete, Some(2160)),
    ]);
}

/// `(kind, owner time in ms)` history of job 7 for `pending_job_history`.
type History<'a> = &'a [(Kind, Option<u64>)];

/// Each row is a producer-valid whole-file history of job 7 (admitted at
/// 2100 ms, deadline 2200 ms) and a mutation of it that must be rejected.
fn valid_and_mutated(rows: &[(History, History)]) {
    for &(valid, mutated) in rows {
        let r = pending_job_history(valid);
        assert!(r.is_ok(), "control {valid:?} {r:?}");
        let error = pending_job_history(mutated).unwrap_err();
        assert!(
            error.contains("contradictory owner event"),
            "{mutated:?} {error}"
        );
    }
}

#[test]
fn frame_and_its_d1_result_share_one_uninterrupted_settlement() {
    use Kind::*;
    // R3-F06: `accept_report` records Frame and its Ready result with the same
    // `now`, in one call. Expose may surround the pair but not split it.
    valid_and_mutated(&[
        (
            &[
                (Expose, None),
                (Frame, Some(2150)),
                (Ready, Some(2150)),
                (Expose, None),
                (CanceledReady, Some(2160)),
            ],
            &[
                (Expose, None),
                (Frame, Some(2150)),
                (Expose, None),
                (Ready, Some(2150)),
                (CanceledReady, Some(2160)),
            ],
        ),
        (
            &[
                (Frame, Some(2150)),
                (Ready, Some(2150)),
                (Stale, Some(2160)),
            ],
            &[
                (Frame, Some(2150)),
                (Ready, Some(2151)),
                (Stale, Some(2160)),
            ],
        ),
        // Neither Expired nor CanceledPending can split the pair either.
        (
            &[
                (Frame, Some(2150)),
                (Ready, Some(2150)),
                (Stale, Some(2160)),
            ],
            &[
                (Frame, Some(2150)),
                (CanceledPending, Some(2150)),
                (D1Obsolete, Some(2150)),
            ],
        ),
        // R4-F01: a canceled, expired or closed delivery is recorded as Obsolete,
        // never Frame then D1Obsolete (real fake-worker IPC order). A fresh Frame
        // is Ready, never D1Obsolete, and not after shutdown.
        (
            &[(CanceledPending, Some(2120)), (Obsolete, Some(2150))],
            &[
                (CanceledPending, Some(2120)),
                (Frame, Some(2150)),
                (D1Obsolete, Some(2150)),
            ],
        ),
        (
            &[(Expired, Some(2200)), (Obsolete, Some(2200))],
            &[
                (Expired, Some(2200)),
                (Frame, Some(2200)),
                (D1Obsolete, Some(2200)),
            ],
        ),
        (
            &[
                (CanceledPending, Some(2120)),
                (Shutdown, Some(2120)),
                (Obsolete, Some(2150)),
            ],
            &[
                (CanceledPending, Some(2120)),
                (Shutdown, Some(2120)),
                (Frame, Some(2150)),
                (D1Obsolete, Some(2150)),
            ],
        ),
        (
            &[
                (CanceledPending, Some(2120)),
                (Shutdown, Some(2120)),
                (Expired, Some(2200)),
                (Obsolete, Some(2200)),
            ],
            &[
                (CanceledPending, Some(2120)),
                (Shutdown, Some(2120)),
                (Expired, Some(2200)),
                (Frame, Some(2200)),
                (D1Obsolete, Some(2200)),
            ],
        ),
        // A fresh Frame is Ready, never D1Obsolete, and not after only a shutdown.
        (
            &[
                (Frame, Some(2150)),
                (Ready, Some(2150)),
                (Stale, Some(2160)),
            ],
            &[
                (Frame, Some(2150)),
                (D1Obsolete, Some(2150)),
                (Stale, Some(2160)),
            ],
        ),
        (
            &[
                (Frame, Some(2150)),
                (Ready, Some(2150)),
                (Stale, Some(2160)),
            ],
            &[
                (Shutdown, Some(2120)),
                (Frame, Some(2150)),
                (Ready, Some(2150)),
            ],
        ),
    ]);
}

#[test]
fn successful_skip_follows_its_refusal_without_shutdown_between() {
    use Kind::*;
    let ready = [(Frame, Some(2150)), (Ready, Some(2150)), (Selected, None)];
    let with = |tail: &[(Kind, Option<u64>)]| [&ready[..], tail].concat();
    // R3-F07: the callback records the refusal and returns directly to the
    // skip recorder; only its own supervisor observation precedes the refusal.
    valid_and_mutated(&[
        (
            &with(&[
                (Shutdown, Some(2160)),
                (Refused, Some(2170)),
                (Skipped, None),
            ]),
            &with(&[
                (Refused, Some(2160)),
                (Shutdown, Some(2170)),
                (Skipped, None),
            ]),
        ),
        (
            &with(&[
                (Shutdown, Some(2200)),
                (RefusedExpired, Some(2210)),
                (Skipped, None),
            ]),
            &with(&[
                (RefusedExpired, Some(2200)),
                (Shutdown, Some(2210)),
                (Skipped, None),
            ]),
        ),
        (
            &with(&[(Refused, Some(2160)), (Skipped, None), (Expose, None)]),
            &with(&[(Skipped, None), (Expose, None)]),
        ),
        (
            &with(&[
                (Shutdown, Some(2160)),
                (Refused, Some(2160)),
                (Skipped, None),
            ]),
            &with(&[(Shutdown, Some(2160)), (Skipped, None)]),
        ),
    ]);
}

#[test]
fn stale_classification_needs_strictly_unexpired_ready_candidate() {
    use Kind::*;
    let ready = [(Frame, Some(2150)), (Ready, Some(2150))];
    let with = |tail: (Kind, Option<u64>)| [&ready[..], &[tail]].concat();
    // R3-F08: the turn tests `observed >= deadline` (Expired) before Stale.
    valid_and_mutated(&[
        (&with((Stale, Some(2199))), &with((Stale, Some(2200)))),
        (&with((Expired, Some(2200))), &with((Stale, Some(2250)))),
    ]);
    // Independent cancellation stays valid at and after the deadline.
    for at in [2160, 2200, 2250] {
        assert!(pending_job_history(&with((CanceledReady, Some(at)))).is_ok());
    }
    assert!(pending_job_history(&with((Expired, Some(2199)))).is_err());
}

/// Producer reference model of one job (admitted at 2100 ms, deadline
/// 2200 ms), written from the D1 work slot (`gpu_handoff.rs`) and the
/// recording calls in `ManagedSupervisor::{progress, accept_report,
/// record_cancellation, begin_shutdown}`, `managed_presentation_turn` and
/// `observe_managed_commitment` rather than from verifier states. Failure
/// kinds are outside a successful cohort and never accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Work {
    Pending { fresh: bool, canceled: bool },
    Ready,
    Selected,
    Idle,
}

/// The successor recorded within the same synchronous producer call.
#[derive(Clone, Copy, Debug)]
enum Owed {
    D1Result(Kind, u64),
    Skip,
    Commit,
    Observe,
}

#[derive(Clone, Copy, Debug)]
struct Producer {
    work: Work,
    owed: Option<Owed>,
    shutdown: bool,
    at: u64,
    next_job: bool,
}

impl Producer {
    const DEADLINE: u64 = 2200;

    fn settled(&self) -> bool {
        self.owed.is_none() && self.work == Work::Idle
    }

    fn step(&mut self, kind: Kind, at: Option<u64>) -> bool {
        use Kind::*;
        if at.is_some_and(|t| t < self.at) {
            return false;
        }
        let accepted = match self.owed.take() {
            Some(owed) => {
                let (matched, next) = match owed {
                    Owed::D1Result(result, t) => (kind == result && at == Some(t), None),
                    Owed::Skip => (kind == Skipped && at.is_none(), None),
                    Owed::Commit => (kind == Committed && at.is_some(), Some(Owed::Observe)),
                    Owed::Observe => (kind == Observed && at.is_some(), None),
                };
                if matched {
                    self.owed = next;
                    if kind == Ready {
                        self.work = Work::Ready;
                    }
                }
                matched
            }
            None => self.free(kind, at),
        };
        if accepted {
            self.at = at.unwrap_or(self.at);
        }
        accepted
    }

    fn free(&mut self, kind: Kind, at: Option<u64>) -> bool {
        use Kind::*;
        let fresh_before = |t: u64| t < Self::DEADLINE;
        let (work, owed) = match (kind, at, self.work) {
            // Owner events are dispatched between turns, including after closing.
            (Expose, None, work) if work != Work::Selected => (work, None),
            // `begin_shutdown` records the pending/ready cancellation first.
            (Shutdown, Some(_), work) if !self.shutdown => match work {
                Work::Ready
                | Work::Pending {
                    canceled: false, ..
                } => return false,
                work => {
                    self.shutdown = true;
                    (work, None)
                }
            },
            (
                CanceledPending,
                Some(_),
                Work::Pending {
                    fresh,
                    canceled: false,
                },
            ) => (
                Work::Pending {
                    fresh,
                    canceled: true,
                },
                None,
            ),
            // D1 `expire`: once for fresh pending work, or drops the ready slot.
            (
                Expired,
                Some(t),
                Work::Pending {
                    fresh: true,
                    canceled,
                },
            ) if !fresh_before(t) => (
                Work::Pending {
                    fresh: false,
                    canceled,
                },
                None,
            ),
            (Expired, Some(t), Work::Ready) if !fresh_before(t) => (Work::Idle, None),
            // `progress` expires before accepting a report at the same `now`.
            (
                Frame | Obsolete | Withdrawn | Rejected,
                Some(t),
                Work::Pending { fresh, canceled },
            ) if !fresh || fresh_before(t) => match kind {
                // Only a fresh, uncanceled, open completion is reported as Frame
                // (and D1 then accepts it as Ready); the supervisor reports every
                // other delivery as Obsolete, so Frame then D1Obsolete never occurs.
                Frame if fresh && !canceled && !self.shutdown && fresh_before(t) => {
                    (Work::Idle, Some(Owed::D1Result(Ready, t)))
                }
                Frame => return false,
                Obsolete if fresh && !canceled => return false,
                _ => (Work::Idle, None),
            },
            (CanceledReady, Some(_), Work::Ready) => (Work::Idle, None),
            (Stale, Some(t), Work::Ready) if fresh_before(t) => (Work::Idle, None),
            (Selected, None, Work::Ready) if !self.shutdown => (Work::Selected, None),
            (Admitted, Some(t), Work::Selected) if !self.shutdown && fresh_before(t) => {
                (Work::Idle, Some(Owed::Commit))
            }
            (Refused, Some(t), Work::Selected) if fresh_before(t) => (Work::Idle, Some(Owed::Skip)),
            (RefusedExpired, Some(t), Work::Selected) if !fresh_before(t) => {
                (Work::Idle, Some(Owed::Skip))
            }
            // The next job's admission (`can_request`); its pending work is
            // not explored further.
            (Admit, Some(_), Work::Idle) if !self.shutdown => {
                self.next_job = true;
                let fresh = Work::Pending {
                    fresh: true,
                    canceled: false,
                };
                (fresh, None)
            }
            _ => return false,
        };
        self.work = work;
        self.owed = owed;
        true
    }
}

/// Exhaustive bounded comparison of `Trace::accept` with the producer model:
/// every one-symbol extension of every accepted prefix, over all job, owner,
/// failure and malformed (timed/untimed) events at times before, at and after
/// the original deadline. Covers omitted, duplicated, reordered, interleaved
/// and retimed events up to the depth bound, and end-of-trace settlement.
#[test]
fn bounded_histories_match_the_producer_reference_model() {
    use Kind::*;
    let (request, _) = frame(1, ms(0));
    let job = JobIdentity {
        session: SESSION,
        epoch: 2,
        serial: 1,
        frame: request.identity(),
    };
    let (next_request, _) = frame(2, ms(300));
    let next = JobIdentity {
        serial: 2,
        frame: next_request.identity(),
        ..job
    };
    let event = |kind: Kind, at: Option<u64>| Event {
        kind,
        at: at.map(ms),
        job: match kind {
            Startup | Expose | Shutdown => None,
            Admit => Some(next),
            _ => Some(job),
        },
        admission: (kind == Admit).then(|| (next_request, at.map_or(ms(0), ms) + ms(100))),
    };
    let mut alphabet = Vec::new();
    for kind in [
        Frame,
        Obsolete,
        Withdrawn,
        Rejected,
        CanceledPending,
        Expired,
        Ready,
        CanceledReady,
        Stale,
        Refused,
        RefusedExpired,
        D1Obsolete,
        Admitted,
        Committed,
        Observed,
        Shutdown,
        Admit,
        InvalidFrame,
        Failed,
        Unresolved,
    ] {
        for at in [2150, 2160, 2200, 2250] {
            alphabet.push((kind, Some(at)));
        }
        alphabet.push((kind, None));
    }
    for kind in [
        Expose,
        Selected,
        Skipped,
        PublicationFailed,
        Unusable,
        Startup,
    ] {
        alphabet.push((kind, None));
        alphabet.push((kind, Some(2160)));
    }
    let verifier = |history: &[(Kind, Option<u64>)]| -> Option<bool> {
        let mut trace = Trace::new().ok()?;
        trace.accept(event(Startup, None), SESSION).ok()?;
        trace
            .accept(
                Event {
                    kind: Admit,
                    at: Some(ms(2100)),
                    job: Some(job),
                    admission: Some((request, ms(2200))),
                },
                SESSION,
            )
            .ok()?;
        for &(kind, at) in history {
            trace.accept(event(kind, at), SESSION).ok()?;
        }
        Some(trace.settled())
    };
    let start = Producer {
        work: Work::Pending {
            fresh: true,
            canceled: false,
        },
        owed: None,
        shutdown: false,
        at: 2100,
        next_job: false,
    };
    let mut stack = vec![(Vec::new(), start)];
    let (mut accepted, mut checked, mut observed, mut obsolete, mut d1_obsolete) = (0, 0, 0, 0, 0);
    while let Some((history, model)) = stack.pop() {
        for &(kind, at) in &alphabet {
            // Repeated Expose is idempotent for both; skip it to bound the search.
            if kind == Expose
                && history
                    .last()
                    .is_some_and(|last: &(Kind, _)| last.0 == Expose)
            {
                continue;
            }
            let mut extended = history.clone();
            extended.push((kind, at));
            let mut successor = model;
            let expected = successor.step(kind, at).then(|| successor.settled());
            checked += 1;
            assert_eq!(verifier(&extended), expected, "{extended:?}");
            if expected.is_some() {
                accepted += 1;
                observed += usize::from(kind == Observed);
                obsolete += usize::from(kind == Obsolete);
                d1_obsolete += usize::from(kind == D1Obsolete);
                if extended.len() < 8 && !successor.next_job {
                    stack.push((extended, successor));
                }
            }
        }
    }
    // Non-vacuous: Ready, genuine Obsolete settlement and complete observed
    // commitments are reached, while D1Obsolete is unreachable (R4-F01).
    assert!(
        accepted > 1000 && observed > 0 && obsolete > 0 && d1_obsolete == 0,
        "{accepted} {checked} {obsolete} {d1_obsolete}"
    );
    eprintln!("bounded producer model: {accepted} accepted of {checked} checked histories");
}

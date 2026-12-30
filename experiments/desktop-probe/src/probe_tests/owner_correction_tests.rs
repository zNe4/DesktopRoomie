//! The correction of Here, Send and Recover through whole operations, and what
//! is left of it afterwards. Only the X server and the window manager are
//! absent; a second operation shows what the first one left behind.
use super::recover_tests::Host;
use super::*;

const COMMANDS: [Command; 3] = [Command::BringHere, Command::Send, Command::Recover];
/// Outside every allowed place, so that each operation has to correct it.
const OUTSIDE: Point = Point::new(-30, 999);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// Too late to send anything.
    Skipped,
    /// The server refuses the request that was sent.
    ServerError,
    Success,
    /// Sent and accepted, but the window stays where it is.
    Refused,
    /// The whole operation runs out of time with the correction on its way.
    TimedOut,
    /// The display goes away meanwhile.
    Interrupted,
}

fn begin(h: &mut Host, command: Command) -> Option<ActiveOperation> {
    let mut op = ActiveOperation::begin(control::Origin::Startup, command, 2, h.here.now);
    op.start();
    Some(op)
}

/// One turn of the production dispatcher.
fn turn(h: &mut Host, active: &mut Option<ActiveOperation>) -> Result<Option<Status>, HostError> {
    let mut status = None;
    mark_remote_observation(active.as_mut().unwrap(), false);
    service_admitted_placement_with(active, h, |result| {
        status = Some(result.status());
        Ok(())
    })?;
    Ok(status)
}

/// What `service_owner_operation` does with a result.
fn finish(h: &mut Host, op: &ActiveOperation, status: Status) {
    let here = &mut h.here;
    here.runtime
        .finish_owner_operation(&mut here.window, op, status)
        .unwrap();
}

/// Until it ends. A correction gets its answer, or none, at its deadline.
fn run(h: &mut Host, command: Command) -> Status {
    let mut active = begin(h, command);
    let op = active.unwrap();
    for _ in 0..12 {
        if let Some(status) = turn(h, &mut active).unwrap() {
            finish(h, &op, status);
            return status;
        }
        if let Some((_, deadline)) = active.unwrap().placement.correction() {
            h.here.now = h.here.now.max(deadline);
        }
    }
    panic!("{command:?} never ended");
}

fn position(h: &Host) -> Point {
    let window = &h.here.window;
    (h.here.runtime)
        .semantic_admission(window, layout().valid_origins, false)
        .origin
}

/// The notification arrives now, and the window is at `live`.
fn notified(h: &mut Host, at: Point, live: Point) -> Option<&'static str> {
    let (runtime, window) = (&mut h.here.runtime, &mut h.here.window);
    let event = x11rb::protocol::xproto::ConfigureNotifyEvent {
        response_type: 0x80 | 22,
        x: at.x as i16,
        y: at.y as i16,
        width: 160,
        height: 160,
        ..Default::default()
    };
    let pending = runtime.ordinary_target_pending(window);
    let size = runtime.committed_size().unwrap();
    let reconciliation = window
        .reconcile_configure_with(size, &event, runtime.verifies_notifications(), || Ok(live))
        .unwrap();
    runtime
        .settle_ordinary_notification(window, reconciliation, pending, h.here.now)
        .unwrap()
}

/// One operation up to `end`. True if it could be ended as an operation; an
/// error of the server ends the run of the Host instead.
fn end(h: &mut Host, command: Command, end: End) -> bool {
    h.here.actual = Rect::new(OUTSIDE.x, OUTSIDE.y, 160, 160);
    h.here.refuse_correction = end != End::Success;
    let mut active = begin(h, command);
    let op = active.unwrap();
    if end == End::Skipped {
        h.here.now = remote_operation_deadline(&op) - CONFIRMATION_TIMEOUT / 2;
        let status = turn(h, &mut active).unwrap().unwrap();
        assert_eq!(status, Status::Failed);
        finish(h, &op, status);
        return true;
    }
    if end == End::ServerError {
        h.here.faults.push(("correct", 1));
        assert!(turn(h, &mut active).is_err());
        return false;
    }
    assert_eq!(turn(h, &mut active).unwrap(), None);
    let target = active.unwrap().placement.correction().unwrap().0;
    assert_eq!(h.here.count("correct"), 1);
    // She is where she was sent, whatever is seen until the answer is due.
    assert_eq!(position(h), target);
    assert_eq!(h.here.window.in_flight_moves, [target]);
    let status = match end {
        End::Interrupted => {
            let op = active.as_mut().unwrap();
            let result = interrupted_control(op, h.here.now);
            finalize_bring_here_with(op, h, Ok(Some(result)))
                .unwrap()
                .unwrap()
                .status()
        }
        _ => {
            h.here.now = match end {
                End::TimedOut => op.deadline,
                _ => active.unwrap().placement.correction().unwrap().1,
            };
            (0..8)
                .find_map(|_| match active {
                    Some(_) => turn(h, &mut active).unwrap(),
                    None => panic!("ended without a result"),
                })
                .expect("a result")
        }
    };
    assert_eq!(status == Status::Success, end == End::Success, "{end:?}");
    finish(h, &op, status);
    true
}

/// Every end of a correction, then a second operation that has to correct her
/// as well. The second one used to fail the whole run, because the first
/// request was still thought to be on its way.
#[test]
fn a_correction_leaves_nothing_behind_however_it_ends() {
    for command in COMMANDS {
        for ending in [
            End::Skipped,
            End::ServerError,
            End::Success,
            End::Refused,
            End::TimedOut,
            End::Interrupted,
        ] {
            let mut h = Host::new(false, false, L::Normal);
            let target = layout().valid_origins.clamp(OUTSIDE);
            let ended = end(&mut h, command, ending);
            let moved = ending == End::Success;
            assert_eq!(
                position(&h),
                if moved { target } else { OUTSIDE },
                "{command:?} {ending:?}"
            );
            assert!(h.here.window.in_flight_moves.is_empty());
            if !ended {
                continue;
            }
            // The next one is served from the start, and sends its own request.
            let before = h.here.count("correct");
            let elsewhere = Point::new(5000, 40);
            h.here.actual = Rect::new(elsewhere.x, elsewhere.y, 160, 160);
            h.here.refuse_correction = false;
            let status = run(&mut h, command);
            assert_eq!(status, Status::Success, "{command:?} after {ending:?}");
            assert_eq!(h.here.count("correct"), before + 1);
            let target = layout().valid_origins.clamp(elsewhere);
            assert_eq!(position(&h), target);
            assert!(h.here.runtime.accepts_input());
        }
    }
}

/// The correction arrives after all, once the operation has given up on it.
#[test]
fn a_correction_that_arrives_late_is_seen() {
    for command in COMMANDS {
        for ending in [End::Refused, End::TimedOut, End::Interrupted] {
            let target = layout().valid_origins.clamp(OUTSIDE);
            // The window did not go: the notification is old news.
            let mut h = Host::new(false, false, L::Normal);
            end(&mut h, command, ending);
            assert_eq!(notified(&mut h, target, OUTSIDE), None);
            assert_eq!(position(&h), OUTSIDE);
            // It really is there now. This used to be dropped as old news.
            assert_eq!(
                notified(&mut h, target, target),
                Some("WM movement mismatch"),
                "{command:?} {ending:?}"
            );
            h.here.runtime.settle_window(&mut h.here.window);
            assert_eq!(position(&h), target);
        }
    }
}

/// Refused as Busy, an operation has no correction. What the hand or a layout
/// has asked for goes on.
#[test]
fn an_operation_refused_as_busy_touches_no_move() {
    let target = Point::new(140, 120);
    for command in COMMANDS {
        let mut h = Host::new(false, false, L::Normal);
        let here = &mut h.here;
        here.runtime
            .move_window(&mut here.window, target, |w, p| {
                w.requested_origin = p;
                w.in_flight_moves.push_back(p);
                Ok(())
            })
            .unwrap();
        // A correction of the runtime is on its way and keeps its deadline.
        let due = (target, here.now + CONFIRMATION_TIMEOUT);
        here.runtime.correction = Some(due);
        let mut active = begin(&mut h, command);
        let op = active.unwrap();
        let status = turn(&mut h, &mut active).unwrap().unwrap();
        assert_eq!(status, Status::Busy, "{command:?}");
        for fenced in [false, true] {
            h.here.runtime.input_fence.blocked = fenced;
            finish(&mut h, &op, status);
            assert_eq!(h.here.runtime.correction, Some(due));
            assert_eq!(position(&h), target);
            assert_eq!(h.here.window.in_flight_moves, [target]);
        }
        // The same for a drag, which is not fenced.
        h.here.runtime.correction = None;
        h.here.runtime.input_fence.blocked = false;
        finish(&mut h, &op, Status::Busy);
        assert_eq!(position(&h), target);
        assert_eq!(h.here.window.in_flight_moves, [target]);
    }
}

use std::os::unix::io::AsRawFd;
use std::time::Instant;

use x11rb::connection::Connection;

use crate::diagnostics::Fault;
use crate::HostError;

#[repr(C)]
struct PollFd {
    fd: std::os::raw::c_int,
    events: std::os::raw::c_short,
    revents: std::os::raw::c_short,
}

const POLLIN: std::os::raw::c_short = 0x0001;
pub(crate) const POLLERR: i16 = 0x0008;
pub(crate) const POLLHUP: i16 = 0x0010;
pub(crate) const POLLNVAL: i16 = 0x0020;

extern "C" {
    fn poll(fds: *mut PollFd, nfds: usize, timeout: std::os::raw::c_int) -> std::os::raw::c_int;
}

pub(crate) fn input_ready(fd: std::os::fd::RawFd) -> std::io::Result<i16> {
    let mut descriptor = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: one initialized descriptor and a zero timeout.
    let result = unsafe { poll(&mut descriptor, 1, 0) };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(descriptor.revents)
}

pub(crate) fn wait_x11(
    conn: &x11rb::rust_connection::RustConnection,
    deadline: Option<Instant>,
) -> Result<(), HostError> {
    wait_x11_with_input(conn, deadline, None)
}

pub(crate) fn wait_x11_with_input(
    conn: &x11rb::rust_connection::RustConnection,
    deadline: Option<Instant>,
    input: Option<std::os::fd::RawFd>,
) -> Result<(), HostError> {
    conn.flush()?;
    let timeout_ms = deadline.map_or(-1, |deadline| {
        // Round up: a sub-millisecond remaining interval should not spin on poll(0).
        deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min(i32::MAX as u128) as i32
    });
    let mut descriptors = [
        PollFd {
            fd: conn.stream().as_raw_fd(),
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: input.unwrap_or(-1),
            events: POLLIN,
            revents: 0,
        },
    ];
    let result = unsafe { poll(descriptors.as_mut_ptr(), descriptors.len(), timeout_ms) };
    let pfd = &descriptors[0];
    // A display that is lost while she waits has the class of one lost in a call.
    if result < 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(Fault::X11Io.attach(error));
        }
    } else if pfd.revents & (POLLERR | POLLHUP | POLLNVAL) != 0 {
        return Err(Fault::X11Io.attach(format!(
            "X11 socket unavailable (poll revents=0x{:x})",
            pfd.revents
        )));
    }
    Ok(())
}

#[cfg(feature = "managed-supervisor-fixture")]
pub(crate) fn wait_managed(
    conn: Option<&x11rb::rust_connection::RustConnection>,
    interest: &roomie_worker_supervisor::WaitInterest,
    deadline: Option<Instant>,
) -> Result<roomie_worker_supervisor::Readiness, HostError> {
    if let Some(conn) = conn {
        conn.flush()?;
    }
    poll_managed(
        conn.map(|conn| conn.stream().as_raw_fd()),
        interest,
        deadline,
    )
}

#[cfg(feature = "managed-supervisor-fixture")]
pub(crate) fn poll_managed(
    host: Option<std::os::fd::RawFd>,
    interest: &roomie_worker_supervisor::WaitInterest,
    deadline: Option<Instant>,
) -> Result<roomie_worker_supervisor::Readiness, HostError> {
    const POLLOUT: i16 = 0x0004;
    const POLLERR: i16 = 0x0008;
    const POLLHUP: i16 = 0x0010;
    const POLLNVAL: i16 = 0x0020;
    let mut descriptors = [
        PollFd {
            fd: host.unwrap_or(-1),
            events: POLLIN,
            revents: 0,
        },
        PollFd {
            fd: interest.socket.unwrap_or(-1),
            events: POLLIN | if interest.writable { POLLOUT } else { 0 },
            revents: 0,
        },
        PollFd {
            fd: interest.process.unwrap_or(-1),
            events: POLLIN,
            revents: 0,
        },
    ];
    let timeout = deadline.map_or(-1, |deadline| {
        deadline
            .saturating_duration_since(Instant::now())
            .as_nanos()
            .div_ceil(1_000_000)
            .min(i32::MAX as u128) as i32
    });
    // SAFETY: poll borrows the three live entries and writes their revents.
    let result = unsafe { poll(descriptors.as_mut_ptr(), descriptors.len(), timeout) };
    if result < 0 {
        let error = std::io::Error::last_os_error();
        return if error.kind() == std::io::ErrorKind::Interrupted {
            Ok(roomie_worker_supervisor::Readiness::default())
        } else {
            Err(error.into())
        };
    }
    let [x11, worker, process] = descriptors.map(|descriptor| descriptor.revents);
    if x11 & (POLLERR | POLLHUP | POLLNVAL) != 0 {
        return Err(format!("X11 socket unavailable (poll revents=0x{x11:x})").into());
    }
    Ok(roomie_worker_supervisor::Readiness {
        readable: worker & POLLIN != 0,
        writable: worker & POLLOUT != 0,
        hangup: worker & POLLHUP != 0,
        error: worker & (POLLERR | POLLNVAL) != 0,
        exited: process != 0,
    })
}

/// Drains available X11 events into a bounded batch, prepending any previously buffered event.
pub(crate) fn drain_events_bounded<T, E, F>(
    buffered_event: &mut Option<T>,
    max_batch: usize,
    mut poll_fn: F,
) -> Result<Vec<T>, E>
where
    F: FnMut() -> Result<Option<T>, E>,
{
    let mut batch = Vec::new();
    if let Some(ev) = buffered_event.take() {
        batch.push(ev);
    }
    while batch.len() < max_batch {
        match poll_fn()? {
            Some(ev) => batch.push(ev),
            None => break,
        }
    }
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;
    use x11rb::rust_connection::{DefaultStream, RustConnection};

    #[test]
    fn a_display_lost_while_waiting_has_the_class_of_one_lost_in_a_call() {
        let (client, peer) = UnixStream::pair().unwrap();
        let (client, _) = DefaultStream::from_unix_stream(client).unwrap();
        let setup = x11rb::protocol::xproto::Setup {
            resource_id_mask: 0x1f_ffff,
            ..Default::default()
        };
        let conn = RustConnection::for_connected_stream(client, setup).unwrap();
        wait_x11(&conn, Some(Instant::now())).unwrap();
        drop(peer);
        // With and without a deadline, and beside another input.
        for (deadline, input) in [(Some(Instant::now()), None), (None, None), (None, Some(0))] {
            let error = wait_x11_with_input(&conn, deadline, input).unwrap_err();
            assert_eq!(Fault::of(&*error), Fault::X11Io);
            assert!(error.to_string().starts_with("X11 socket unavailable"));
        }
        let error = conn.poll_for_event().unwrap_err();
        assert_eq!(Fault::of(&error), Fault::X11Io);
    }
}

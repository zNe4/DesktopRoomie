//! Launch-scoped Linux developer input. All reads occur on the owner thread.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, RawFd};
use std::os::raw::{c_int, c_ulong};
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::x11::events::{input_ready, POLLERR, POLLHUP, POLLNVAL};

// ABI used by the supported Linux x86-64 host. Controller::open rejects
// opt-in on other hosts before using these constants or signal sets.
const O_NOCTTY: c_int = 0o400;
const O_NONBLOCK: c_int = 0o4000;
const O_CLOEXEC: c_int = 0o2000000;
const O_ACCMODE: c_int = 3;
const O_WRONLY: c_int = 1;
const F_GETFL: c_int = 3;
const SIG_BLOCK: c_int = 0;
const SIG_SETMASK: c_int = 2;
const SIGTTIN: c_int = 21;
const SIGTTOU: c_int = 22;

#[repr(C)]
struct SignalSet {
    words: [c_ulong; 16],
}

extern "C" {
    fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
    fn tcgetpgrp(fd: c_int) -> c_int;
    fn getpgrp() -> c_int;
    fn isatty(fd: c_int) -> c_int;
    fn sigemptyset(set: *mut SignalSet) -> c_int;
    fn sigaddset(set: *mut SignalSet, signal: c_int) -> c_int;
    fn pthread_sigmask(how: c_int, set: *const SignalSet, previous: *mut SignalSet) -> c_int;
}

const LINE_LIMIT: usize = 256;
const READ_LIMIT: usize = 512;

pub(crate) struct Controller {
    input: Option<File>,
    tty: bool,
    bytes: [u8; READ_LIMIT],
    next: usize,
    end: usize,
    line: Vec<u8>,
    overlong: bool,
    invalidated: bool,
    reject_through: usize,
}

pub(crate) enum Line {
    Unavailable,
    Complete(Vec<u8>),
    Overlong,
    Incomplete,
}

impl Controller {
    pub(crate) fn open() -> io::Result<Self> {
        if !cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            return Err(io::Error::other("Developer stdin requires Linux x86-64"));
        }
        // SAFETY: F_GETFL reads the flags of the process stdin descriptor.
        let flags = unsafe { fcntl(0, F_GETFL) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        if flags & O_ACCMODE == O_WRONLY {
            return Err(io::Error::other("Developer stdin is write-only"));
        }
        Self::open_description(Path::new("/proc/self/fd/0"))
    }

    fn open_description(path: &Path) -> io::Result<Self> {
        let original = std::fs::metadata(path)?;
        if !original.file_type().is_fifo() && !original.file_type().is_char_device() {
            return Err(io::Error::other(
                "Developer stdin requires a terminal or pipe",
            ));
        }
        let input = OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK | O_NOCTTY | O_CLOEXEC)
            .open(path)?;
        let opened = input.metadata()?;
        let fd = input.as_raw_fd();
        // SAFETY: fd is owned by input for both observations.
        let tty = unsafe { isatty(fd) } == 1;
        if original.dev() != opened.dev()
            || original.ino() != opened.ino()
            || original.file_type() != opened.file_type()
            || (!tty && !opened.file_type().is_fifo())
            || (tty && !foreground(fd))
        {
            return Err(io::Error::other(
                "Developer stdin requires the same pipe or a foreground terminal",
            ));
        }
        Ok(Self {
            input: Some(input),
            tty,
            bytes: [0; READ_LIMIT],
            next: 0,
            end: 0,
            line: Vec::with_capacity(LINE_LIMIT),
            overlong: false,
            invalidated: false,
            reject_through: 0,
        })
    }

    pub(crate) fn fd(&self) -> Option<RawFd> {
        self.input.as_ref().map(AsRawFd::as_raw_fd)
    }

    pub(crate) fn buffered(&self) -> bool {
        self.next < self.end || (self.input.is_none() && (self.overlong || !self.line.is_empty()))
    }

    fn invalidate(&mut self) {
        self.input = None;
        self.invalidated = true;
        self.next = self.end;
        self.line.clear();
        self.overlong = false;
    }

    /// Inspect hangup and foreground status without reading when a line is deferred.
    pub(crate) fn valid(&mut self) -> bool {
        self.readiness();
        !self.invalidated
    }

    fn readiness(&mut self) -> bool {
        let Some(fd) = self.fd() else {
            return false;
        };
        let available = match input_ready(fd) {
            Ok(available) => available,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => return false,
            Err(_) => {
                self.invalidate();
                return false;
            }
        };
        if available & (POLLERR | POLLNVAL) != 0
            || (self.tty && (available & POLLHUP != 0 || !foreground(fd)))
        {
            self.invalidate();
            return false;
        }
        available != 0
    }

    pub(crate) fn reject_buffered(&mut self) {
        self.reject_through = self.bytes[self.next..self.end]
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |i| self.next + i + 1);
    }

    pub(crate) fn next_line(&mut self) -> Option<Line> {
        let ready = self.readiness();
        if self.invalidated {
            return None;
        }
        if self.next == self.end && ready {
            if let Some(input) = &mut self.input {
                let read = if self.tty {
                    with_blocked(SIGTTIN, || input.read(&mut self.bytes))
                } else {
                    input.read(&mut self.bytes)
                };
                match read {
                    Ok(0) => self.input = None,
                    Ok(bytes) => {
                        self.next = 0;
                        self.end = bytes;
                        self.reject_through = 0;
                    }
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                        ) =>
                    {
                        return None
                    }
                    Err(_) => {
                        self.invalidate();
                        return None;
                    }
                }
            }
        }
        while self.next < self.end {
            let byte = self.bytes[self.next];
            self.next += 1;
            if byte == b'\n' {
                if std::mem::take(&mut self.overlong) {
                    return Some(Line::Overlong);
                }
                let line = self.line.clone();
                self.line.clear();
                return Some(if self.next <= self.reject_through {
                    Line::Unavailable
                } else {
                    Line::Complete(line)
                });
            }
            if self.line.len() == LINE_LIMIT {
                self.line.clear();
                self.overlong = true;
            }
            if !self.overlong {
                self.line.push(byte);
            }
        }
        if self.input.is_none() && (std::mem::take(&mut self.overlong) || !self.line.is_empty()) {
            self.line.clear();
            return Some(Line::Incomplete);
        }
        None
    }
}

fn foreground(fd: RawFd) -> bool {
    // SAFETY: the calls observe the terminal and current process group.
    unsafe { tcgetpgrp(fd) == getpgrp() }
}

fn with_blocked<T>(signal: c_int, action: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    // SAFETY: sigemptyset initializes the set, and pthread_sigmask initializes
    // the saved mask on success. Only this thread's mask changes.
    unsafe {
        let mut set = MaybeUninit::uninit();
        if sigemptyset(set.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut set = set.assume_init();
        if sigaddset(&mut set, signal) != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut saved = MaybeUninit::uninit();
        let result = pthread_sigmask(SIG_BLOCK, &set, saved.as_mut_ptr());
        if result != 0 {
            return Err(io::Error::from_raw_os_error(result));
        }
        let result = action();
        let restored = pthread_sigmask(SIG_SETMASK, saved.as_ptr(), std::ptr::null_mut());
        if restored != 0 {
            return Err(io::Error::from_raw_os_error(restored));
        }
        result
    }
}

/// Every line about her actions.
pub(crate) fn diagnostic(message: std::fmt::Arguments<'_>) {
    loud!(Action, "[INTENT] {message}");
}

/// Only for the sink. A job in the background is never stopped by it.
pub(crate) fn write_action(line: std::fmt::Arguments<'_>) {
    use std::io::Write;
    let stderr = std::io::stderr();
    // SAFETY: observation of the process-owned stderr descriptor.
    if cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && unsafe { isatty(stderr.as_raw_fd()) } == 1
    {
        if foreground(stderr.as_raw_fd()) {
            let _ = with_blocked(SIGTTOU, || writeln!(stderr.lock(), "{line}"));
        }
    } else {
        // Use the existing stderr stream. An I/O error does not fail the owner.
        let _ = writeln!(stderr.lock(), "{line}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    pub(crate) fn pipe_controller() -> (Controller, File) {
        let (reader, writer) = std::io::pipe().unwrap();
        let fd = reader.as_raw_fd();
        let flags = || {
            // SAFETY: reader owns fd throughout setup.
            unsafe { fcntl(fd, F_GETFL) }
        };
        let original = flags();
        let input =
            Controller::open_description(Path::new(&format!("/proc/self/fd/{fd}"))).unwrap();
        assert_eq!(flags(), original);
        assert_eq!(original & O_NONBLOCK, 0);
        // SAFETY: input owns this description.
        let reopened = unsafe { fcntl(input.fd().unwrap(), F_GETFL) };
        assert_ne!(reopened & O_NONBLOCK, 0);
        (input, File::from(std::os::fd::OwnedFd::from(writer)))
    }

    #[test]
    fn interruption_rejects_complete_buffered_lines_but_preserves_a_partial() {
        let (mut input, mut writer) = pipe_controller();
        writer.write_all(b"sit\nstop\npoke\nst").unwrap();
        assert!(matches!(input.next_line(), Some(Line::Complete(_))));
        input.reject_buffered();
        assert!(matches!(input.next_line(), Some(Line::Unavailable)));
        assert!(matches!(input.next_line(), Some(Line::Unavailable)));
        assert!(input.next_line().is_none());
        writer.write_all(b"and\n").unwrap();
        assert!(matches!(input.next_line(),Some(Line::Complete(line)) if line==b"stand"));
    }
    #[test]
    fn one_read_provides_independent_buffered_turns_and_orderly_hup_preserves_complete_lines() {
        let (mut input, mut writer) = pipe_controller();
        writer
            .write_all(b"walk -1 4\nstop\nturn left\npartial")
            .unwrap();
        assert!(matches!(input.next_line(), Some(Line::Complete(line)) if line == b"walk -1 4"));
        assert!(input.buffered());
        // The kernel no longer holds bytes. The next turn still has a command.
        assert!(!input.readiness());
        assert!(matches!(input.next_line(), Some(Line::Complete(line)) if line == b"stop"));
        drop(writer);
        assert!(matches!(input.next_line(), Some(Line::Complete(line)) if line == b"turn left"));
        assert!(input.next_line().is_none()); // consumes the partial bytes
        assert!(matches!(input.next_line(), Some(Line::Incomplete)));
        assert_eq!(input.fd(), None);
        assert!(!input.buffered());
        assert!(input.next_line().is_none());
    }

    #[test]
    fn partial_and_overlong_input_remain_bounded_and_resume_at_next_line() {
        let (mut input, mut writer) = pipe_controller();
        writer.write_all(b"st").unwrap();
        assert!(input.next_line().is_none());
        writer.write_all(b"op\n").unwrap();
        assert!(matches!(input.next_line(), Some(Line::Complete(line)) if line == b"stop"));
        writer.write_all(&[b'x'; READ_LIMIT]).unwrap();
        assert!(input.next_line().is_none());
        assert!(input.overlong);
        assert!(input.line.is_empty());
        writer.write_all(b"xxx\npet\n").unwrap();
        assert!(matches!(input.next_line(), Some(Line::Overlong)));
        assert!(matches!(input.next_line(), Some(Line::Complete(line)) if line == b"pet"));
    }

    #[test]
    #[ignore = "requires an isolated controlling terminal"]
    fn terminal_foreground_loss_rejects_controller_and_blocked_sigttin_read_returns_eio() {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};

        extern "C" {
            fn tcsetpgrp(fd: c_int, group: c_int) -> c_int;
            fn sigismember(set: *const SignalSet, signal: c_int) -> c_int;
        }
        const EIO: c_int = 5;

        let mut input = Controller::open().unwrap();
        let mut independent = OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK | O_NOCTTY)
            .open("/proc/self/fd/0")
            .unwrap();
        let mut background = Command::new("cat")
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        // SAFETY: this ignored test is run with its own isolated terminal.
        assert_eq!(unsafe { tcsetpgrp(0, background.id() as c_int) }, 0);
        let rejected = Controller::open().is_err();
        let invalid = !input.valid() && input.fd().is_none();
        let mut byte = [0];
        let error = with_blocked(SIGTTIN, || independent.read(&mut byte));
        let restore = with_blocked(SIGTTOU, || {
            if unsafe { tcsetpgrp(0, getpgrp()) } == 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        });
        drop(background.stdin.take());
        let child_exit = background.wait().unwrap();
        restore.unwrap();
        assert!(child_exit.success());
        assert!(rejected && invalid);
        assert_eq!(error.unwrap_err().raw_os_error(), Some(EIO));
        // SAFETY: pthread_sigmask writes this thread's current mask.
        let mut current = MaybeUninit::uninit();
        assert_eq!(
            unsafe { pthread_sigmask(SIG_SETMASK, std::ptr::null(), current.as_mut_ptr()) },
            0
        );
        assert_eq!(unsafe { sigismember(current.as_ptr(), SIGTTIN) }, 0);
    }
}

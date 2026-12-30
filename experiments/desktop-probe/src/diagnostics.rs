//! The one sink of a direct run, for the host and its backend.
//!
//! Every line names its form for a character whose reactions depend on where
//! she is touched. Such a run is quiet: from Ready on it writes only the lines
//! of [`Kept`], in the form they have there. A line without such a form is
//! silent, also one that is added later. For any other character each line is
//! written as it stands, on its own stream.
use std::{
    cell::RefCell,
    error::Error,
    fmt,
    panic::Location,
    sync::atomic::{AtomicU8, Ordering},
};

use x11rb::{
    errors::{ConnectionError, ReplyError, ReplyOrIdError},
    protocol::xproto::GrabStatus,
};

use crate::HostError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Out,
    Err,
    /// Standard error, without ever stopping a job in the background.
    Action,
}

/// A line without a neutral form: silent in a quiet run.
#[macro_export]
macro_rules! loud {
    ($stream:ident, $($text:tt)+) => {
        $crate::diagnostics::write($crate::diagnostics::Stream::$stream, format_args!($($text)+), None)
    };
}

/// A line on the closed list, with its form there.
#[macro_export]
macro_rules! kept {
    ($stream:ident, $kept:expr, $($text:tt)+) => {
        $crate::diagnostics::write(
            $crate::diagnostics::Stream::$stream,
            format_args!($($text)+),
            Some($kept),
        )
    };
}

/// A line that the closed list keeps word for word.
#[macro_export]
macro_rules! same {
    ($stream:ident, $($text:tt)+) => {
        $crate::kept!($stream, $crate::diagnostics::Kept::Same, $($text)+)
    };
}

/// A line that ends with an error. Its class takes the place of its text.
#[macro_export]
macro_rules! failed {
    ($stream:ident, $what:literal, $error:expr) => {
        $crate::failed!(
            $stream,
            $what,
            $error,
            $crate::diagnostics::Fault::of(&**$error)
        )
    };
    ($stream:ident, $what:literal, $error:expr, $fault:expr) => {
        $crate::kept!(
            $stream,
            $crate::diagnostics::Kept::Failed($what, $fault),
            concat!($what, ": {}"),
            $error
        )
    };
}

/// The closed list of a quiet run, with every field that its lines may have.
#[derive(Clone, Copy)]
pub enum Kept<'a> {
    /// As for any other character. Only for lines that never depend on her.
    Same,
    /// What failed, and the class of its error.
    Failed(&'static str, Fault),
    /// An error at the end of a run, after its fixed prefix.
    Class(&'static str, Fault),
    /// The step of an input fence that failed.
    Fence(&'static str, Fault),
    CaptureDenied(GrabStatus),
    MenuCaptureDenied(GrabStatus),
    /// Counts pickups, and the carry drawn for this one.
    Carried {
        generation: u64,
        held: u32,
    },
    DragStarted,
    DragReleased,
    Cancelled(&'a str),
    MenuOpened,
    Suspended,
    DisplayFenced {
        hidden: bool,
    },
    DisplayRestored,
    WakeRedraw,
    WakeChecked,
    Refusal {
        crossed: bool,
        prior: bool,
    },
    PresentStalled {
        crossed: bool,
    },
    /// Of the window system. The phase is one of a few fixed words.
    Wsi {
        phase: &'static str,
        elapsed: std::time::Duration,
    },
    WsiOrdered,
    WsiDisconnected,
}

/// The reasons that a cancelled gesture may name. Any other one is `other`.
const REASONS: [(&str, &str); 7] = [
    ("shutdown", "shutdown"),
    ("body unavailable", "body unavailable"),
    ("popup unavailable", "popup unavailable"),
    ("menu acquisition denied", "menu acquisition denied"),
    (
        "host or right-button interruption",
        "host or right-button interruption",
    ),
    ("map verification", "map verification"),
    (
        "QueryPointer confirmed initiating button released",
        "button released",
    ),
];

impl Kept<'_> {
    fn write(self, full: fmt::Arguments<'_>, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Same => f.write_fmt(full),
            Self::Failed(what, fault) => write!(f, "{what}: {fault}"),
            Self::Class(prefix, fault) => write!(f, "{prefix} {fault}"),
            Self::Fence(step, fault) => write!(f, "[INPUT FENCE] {step}: {fault}"),
            Self::CaptureDenied(status) => write!(f, "[WARN] Pointer capture denied: {status:?}"),
            Self::MenuCaptureDenied(status) => {
                write!(f, "[WARN] Menu pointer capture denied: {status:?}")
            }
            Self::Carried { generation, held } => {
                write!(f, "[Held] generation={generation} held={held}")
            }
            Self::DragStarted => f.write_str("[INPUT] Drag started"),
            Self::DragReleased => f.write_str("[INPUT] Drag released"),
            Self::Cancelled(reason) => {
                let known = REASONS.iter().find(|(from, _)| *from == reason);
                let reason = known.map_or("other", |(_, to)| to);
                write!(f, "[INPUT] Cancelling gesture: {reason}")
            }
            Self::MenuOpened => f.write_str("[MENU] Opened popup"),
            Self::Suspended => f.write_str("[DIRECT] Suspended"),
            Self::DisplayFenced { hidden } => {
                write!(f, "[DIRECT] Display fenced hidden={hidden}")
            }
            Self::DisplayRestored => f.write_str("[DIRECT] Display restored"),
            Self::WakeRedraw => f.write_str("[DIRECT] Wake redraw"),
            Self::WakeChecked => f.write_str("[DIRECT] Wake checked SET"),
            Self::Refusal { crossed, prior } => {
                write!(f, "[DIRECT] Refusal crossed={crossed} prior={prior}")
            }
            Self::PresentStalled { crossed } => {
                write!(f, "[DIRECT] Present stalled crossed={crossed}")
            }
            Self::Wsi { phase, elapsed } => write!(f, "[DIRECT] WSI {phase}: elapsed={elapsed:?}"),
            Self::WsiOrdered => f.write_str("[DIRECT] WSI X11 ordering round trip returned"),
            Self::WsiDisconnected => f.write_str("[DIRECT] Dedicated WSI disconnected"),
        }
    }
}

const OPEN: u8 = 0;
/// Quiet from Ready on.
const ARMED: u8 = 1;
const QUIET: u8 = 2;
/// Of the whole process, so that no thread can write past it.
static MODE: AtomicU8 = AtomicU8::new(OPEN);

/// The lines of one thread, for a test. It has a mode of its own.
struct Capture {
    mode: u8,
    bytes: Vec<u8>,
    /// For `both`.
    #[cfg(test)]
    lines: Vec<(String, Option<String>)>,
}
thread_local! {
    static CAPTURE: RefCell<Option<Capture>> = const { RefCell::new(None) };
}

fn mode() -> u8 {
    let own = CAPTURE.try_with(|c| c.borrow().as_ref().map(|c| c.mode));
    (own.ok().flatten()).unwrap_or_else(|| MODE.load(Ordering::Relaxed))
}

fn set_mode(mode: u8) {
    CAPTURE.with(|capture| match &mut *capture.borrow_mut() {
        Some(capture) => capture.mode = mode,
        None => MODE.store(mode, Ordering::Relaxed),
    });
}

/// Whether only the closed list is written now.
pub fn quiet() -> bool {
    mode() == QUIET
}

/// Her actions will not be logged. The package decides this, before her window
/// exists. Nothing turns it off again.
pub(crate) fn arm() {
    if mode() != OPEN {
        return;
    }
    set_mode(ARMED);
    crate::loud!(Action, "[INTENT] actions are not logged for this character");
    crate::loud!(
        Err,
        "[Held] DESKTOPROOMIE_HELD_TRACE is off for this character"
    );
}

/// She can be touched from now on.
pub(crate) fn ready() {
    if mode() == ARMED {
        set_mode(QUIET);
    }
}

/// Write one line. Sites use the macros of this module.
pub fn write(stream: Stream, full: fmt::Arguments<'_>, kept: Option<Kept<'_>>) {
    if !quiet() {
        #[cfg(test)]
        record(full, Some(full.to_string()));
        return emit(stream, full);
    }
    #[cfg(test)]
    record(
        full,
        kept.map(|kept| from_fn(|f| kept.write(full, f)).to_string()),
    );
    if let Some(kept) = kept {
        emit(stream, format_args!("{}", from_fn(|f| kept.write(full, f))));
    }
}

/// Every line of `action` as another run writes it, and what this one wrote.
#[cfg(test)]
pub(crate) fn both(action: impl FnOnce()) -> Vec<(String, Option<String>)> {
    let mut lines = Vec::new();
    captured(|| {
        action();
        CAPTURE.with(|c| lines = std::mem::take(&mut c.borrow_mut().as_mut().unwrap().lines));
    });
    lines
}

#[cfg(test)]
fn record(full: fmt::Arguments<'_>, written: Option<String>) {
    CAPTURE.with(|capture| {
        if let Some(capture) = &mut *capture.borrow_mut() {
            capture.lines.push((full.to_string(), written));
        }
    });
}

/// A panic in a quiet run: only its place in the source.
pub fn panicked(at: &Location<'_>) {
    emit(
        Stream::Err,
        format_args!("[DIRECT] panic at {}:{}", at.file(), at.line()),
    );
}

fn emit(stream: Stream, line: fmt::Arguments<'_>) {
    use std::io::Write;
    let captured = CAPTURE.try_with(|capture| {
        let mut capture = capture.borrow_mut();
        let capture = capture.as_mut()?;
        writeln!(capture.bytes, "{line}").ok()
    });
    if matches!(captured, Ok(Some(()))) {
        return;
    }
    match stream {
        Stream::Out => println!("{line}"),
        Stream::Err => eprintln!("{line}"),
        Stream::Action => crate::developer_input::write_action(line),
    }
}

struct FromFn<F>(F);
impl<F: Fn(&mut fmt::Formatter<'_>) -> fmt::Result> fmt::Display for FromFn<F> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (self.0)(f)
    }
}
fn from_fn<F: Fn(&mut fmt::Formatter<'_>) -> fmt::Result>(f: F) -> FromFn<F> {
    FromFn(f)
}

/// Run `action` with this thread's lines collected, both streams in order.
/// Only for tests, also those of a backend.
#[doc(hidden)]
pub fn captured<T>(action: impl FnOnce() -> T) -> (T, String) {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            CAPTURE.with(|c| c.borrow_mut().take());
        }
    }
    CAPTURE.with(|c| {
        let capture = Capture {
            mode: OPEN,
            bytes: Vec::new(),
            #[cfg(test)]
            lines: Vec::new(),
        };
        assert!(c.borrow_mut().replace(capture).is_none(), "nested capture");
    });
    let restore = Restore;
    let result = action();
    let bytes = CAPTURE.with(|c| std::mem::take(&mut c.borrow_mut().as_mut().unwrap().bytes));
    drop(restore);
    (result, String::from_utf8(bytes).expect("lines are text"))
}

/// What a quiet run says of an error: one of these words, never its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    WsiSurfaceLost,
    AlphaTimeout,
    CoverageRecoveryExpired,
    BodyResized,
    /// Her monitor is gone, or the layout it belongs to.
    MonitorRemoved,
    X11Io,
    SettingsIo,
    ControlLost,
    PresenterPresent,
    PresenterReactionContract,
    PresenterRegionContract,
    PresenterPanic,
    Other,
}

impl Fault {
    pub const fn word(self) -> &'static str {
        match self {
            Self::WsiSurfaceLost => "wsi-surface-lost",
            Self::AlphaTimeout => "alpha-timeout",
            Self::CoverageRecoveryExpired => "coverage-recovery-expired",
            Self::BodyResized => "body-resized",
            Self::MonitorRemoved => "monitor-removed",
            Self::X11Io => "x11-io",
            Self::SettingsIo => "settings-io",
            Self::ControlLost => "control-lost",
            Self::PresenterPresent => "presenter-present",
            Self::PresenterReactionContract => "presenter-reaction-contract",
            Self::PresenterRegionContract => "presenter-region-contract",
            Self::PresenterPanic => "presenter-panic",
            Self::Other => "other",
        }
    }

    /// The class that was attached first, or the one its own type stands for.
    pub fn of(error: &(dyn Error + 'static)) -> Self {
        if let Some(classed) = error.downcast_ref::<Classed>() {
            classed.fault
        } else if error.is::<crate::direct::RecoveryExpired>() {
            Self::CoverageRecoveryExpired
        } else if error.is::<crate::x11::control::OwnershipLost>() {
            Self::ControlLost
        } else if error.is::<crate::x11::monitors::LayoutPending>() {
            Self::MonitorRemoved
        } else if error.is::<ReplyError>()
            || error.is::<ConnectionError>()
            || error.is::<ReplyOrIdError>()
        {
            Self::X11Io
        } else {
            Self::Other
        }
    }

    /// Attach this class to an error that has none. Its text stays.
    pub fn attach(self, error: impl Into<HostError>) -> HostError {
        let error = error.into();
        if self == Self::Other || Self::of(&*error) != Self::Other {
            return error;
        }
        Box::new(Classed { fault: self, error })
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.word())
    }
}

/// An error with its class. It reads as the error alone.
struct Classed {
    fault: Fault,
    error: HostError,
}
impl fmt::Debug for Classed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.error, f)
    }
}
impl fmt::Display for Classed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.error, f)
    }
}
impl Error for Classed {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.error.source()
    }
}

#[cfg(test)]
#[path = "probe_tests/diagnostics_tests.rs"]
mod tests;

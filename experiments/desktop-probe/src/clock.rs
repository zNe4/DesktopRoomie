//! The clock for decisions about her. A test can set it for its own thread.
use std::time::Instant;

#[cfg(not(test))]
pub(crate) fn now() -> Instant {
    Instant::now()
}

#[cfg(test)]
thread_local!(static SET: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });

#[cfg(test)]
pub(crate) fn now() -> Instant {
    SET.get().unwrap_or_else(Instant::now)
}

/// `None` gives the thread the real clock again.
#[cfg(test)]
pub(crate) fn set(now: Option<Instant>) {
    SET.set(now);
}

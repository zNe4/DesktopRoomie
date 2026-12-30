//! Direct presentation admission. All observations belong to the host connection.
use super::*;
use x11rb::protocol::{
    dpms, screensaver as saver,
    xproto::{AtomEnum, ConnectionExt, GetPropertyReply},
};

pub(super) const BACKSTOP: Duration = Duration::from_secs(1);
pub(super) const WAKE: Duration = Duration::from_secs(5);
pub(super) const RECHECK: Duration = Duration::from_millis(50);

/// Cumulative service. Pausing never replaces time already charged.
#[derive(Debug, Default)]
pub(super) struct Budget {
    spent: Duration,
    since: Option<Instant>,
}
impl Budget {
    pub fn run(&mut self, now: Instant, running: bool) {
        if running {
            self.since.get_or_insert(now);
        } else if let Some(start) = self.since.take() {
            self.spent = self.spent.saturating_add(now.duration_since(start));
        }
    }
    pub fn deadline(&self, limit: Duration) -> Option<Instant> {
        self.since
            .map(|start| start + limit.saturating_sub(self.spent))
    }
    pub fn exhausted(&self, now: Instant, limit: Duration) -> bool {
        self.spent >= limit || self.deadline(limit).is_some_and(|end| now >= end)
    }
}

#[derive(Default, Debug, PartialEq, Copy, Clone)]
struct Levels {
    saver: bool,
    power: bool,
    vt: Option<bool>, // true means away
}
impl Levels {
    fn absent(self) -> bool {
        self.saver || self.power || self.vt == Some(true)
    }
}

fn vt_away(reply: &GetPropertyReply) -> Option<bool> {
    if reply.type_ != AtomEnum::INTEGER.into()
        || reply.format != 32
        || reply.length != 1
        || reply.value_len != 1
        || reply.bytes_after != 0
        || reply.value.len() != 4
    {
        return None;
    }
    match reply.value32()?.next()? {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}
fn saved(state: saver::State) -> Result<bool, HostError> {
    match state {
        saver::State::ON => Ok(true),
        saver::State::OFF | saver::State::DISABLED => Ok(false),
        _ => Err("Invalid MIT-SCREEN-SAVER state".into()),
    }
}
fn powered_down(enabled: bool, level: dpms::DPMSMode) -> Result<bool, HostError> {
    if !enabled {
        return Ok(false);
    }
    match level {
        dpms::DPMSMode::ON => Ok(false),
        dpms::DPMSMode::STANDBY | dpms::DPMSMode::SUSPEND | dpms::DPMSMode::OFF => Ok(true),
        _ => Err("Invalid DPMS level".into()),
    }
}

#[derive(Default)]
struct ResumeClock(Option<i128>);
impl ResumeClock {
    fn record(&mut self, a: i128, boot: i128, b: i128) -> Result<bool, HostError> {
        if a > b {
            return Err("Reversed monotonic bracket".into());
        }
        let low = boot.checked_sub(b).ok_or("Clock offset overflow")?;
        let high = boot.checked_sub(a).ok_or("Clock offset overflow")?;
        let old = self.0.unwrap_or(high);
        let resumed = low.checked_sub(old).ok_or("Clock jump overflow")? >= 10_000_000;
        self.0 = Some(if resumed { high } else { old.min(high) });
        Ok(resumed)
    }
    #[cfg(target_os = "linux")]
    fn read(&mut self) -> Result<bool, HostError> {
        use rustix::time::{clock_gettime_dynamic, ClockId, DynamicClockId};
        let ns = |id| -> Result<i128, HostError> {
            let t = clock_gettime_dynamic(id)?;
            Ok(i128::from(t.tv_sec) * 1_000_000_000 + i128::from(t.tv_nsec))
        };
        let mono = || ns(DynamicClockId::Known(ClockId::Monotonic));
        self.record(mono()?, ns(DynamicClockId::Boottime)?, mono()?)
    }
    #[cfg(not(target_os = "linux"))]
    fn read(&mut self) -> Result<bool, HostError> {
        Err("Linux resume detection unsupported".into())
    }
}

struct Signals {
    root: u32,
    saver: bool,
    dpms: bool,
    vt: u32,
    clock: Option<ResumeClock>,
}
fn dpms_supported(major: u16, minor: u16) -> bool {
    major == 1 && minor >= 1
}

impl Signals {
    fn subscribe(conn: &impl Connection, root: u32) -> Result<Self, HostError> {
        let mut notify = false;
        let saver = if conn
            .extension_information(saver::X11_EXTENSION_NAME)?
            .is_some()
            && saver::query_version(conn, 1, 1)?
                .reply()?
                .server_major_version
                == 1
        {
            match saver::select_input(conn, root, saver::Event::NOTIFY_MASK)?.check() {
                Ok(()) => notify = true,
                Err(x11rb::errors::ReplyError::X11Error(e))
                    if e.error_kind == x11rb::protocol::ErrorKind::Request => {}
                Err(e) => return Err(e.into()),
            }
            true
        } else {
            false
        };
        let dpms = if conn
            .extension_information(dpms::X11_EXTENSION_NAME)?
            .is_some()
        {
            let v = dpms::get_version(conn, 1, 1)?.reply()?;
            dpms_supported(v.server_major_version, v.server_minor_version)
                && dpms::capable(conn)?.reply()?.capable
        } else {
            false
        };
        let vt = conn.intern_atom(false, b"XFree86_has_VT")?.reply()?.atom;
        let mut clock = ResumeClock::default();
        let clock = match clock.read() {
            Ok(_) => Some(clock),
            Err(e) => {
                loud!(Err, "[DIRECT] Resume clock unavailable: {e}");
                None
            }
        };
        loud!(
            Err,
            "[DIRECT] Display saver={saver} notify={notify} dpms_info={dpms} resume={}",
            clock.is_some()
        );
        Ok(Self {
            root,
            saver,
            dpms,
            vt,
            clock,
        })
    }
    fn current(&self, conn: &impl Connection) -> Result<Levels, HostError> {
        let screen = self
            .saver
            .then(|| saver::query_info(conn, self.root))
            .transpose()?;
        let power = self.dpms.then(|| dpms::info(conn)).transpose()?;
        let vt = conn.get_property(false, self.root, self.vt, AtomEnum::ANY, 0, 1)?;
        let saver = match screen {
            Some(c) => saved(c.reply()?.state.into())?,
            None => false,
        };
        let power = match power {
            Some(c) => {
                let r = c.reply()?;
                powered_down(r.state, r.power_level)?
            }
            None => false,
        };
        Ok(Levels {
            saver,
            power,
            vt: vt_away(&vt.reply()?),
        })
    }
    fn notification(&self, event: &Event) -> Option<bool> {
        match event {
            Event::ScreensaverNotify(e)
                if self.saver && e.root == self.root && e.response_type & 128 == 0 =>
            {
                Some(e.state == saver::State::ON)
            }
            Event::PropertyNotify(e)
                if e.window == self.root && e.atom == self.vt && e.response_type & 128 == 0 =>
            {
                Some(false)
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Display {
    signals: Option<Signals>,
    levels: Levels,
    backstop: Option<Instant>,
    pub hidden: bool,
    pub wake: bool,
    pub layout: bool,
    workarea_seen: bool,
    pub budget: Budget,
    pub retry: Option<Instant>,
    pub layout_error: Option<HostError>,
    pub redrawn: bool,
    pub installed: bool,
    pub origin: Option<Point>,
    pub first_step: bool,
    pub pending: Option<Return>,
}

/// Keep the original observation interval open until buffered evidence is serviced.
pub(super) struct Return {
    pub began: Instant,
    pub returned: Instant,
    pub opportunity: Option<Option<Duration>>,
    pub stop: Option<Instant>,
    pub decision: Decision,
}
pub(super) enum Decision {
    Complete,
    Retry(bool),
    Expired(HostError),
}

impl Display {
    pub fn init(&mut self, conn: &impl Connection, root: u32) -> Result<(), HostError> {
        self.signals = Some(Signals::subscribe(conn, root)?);
        self.observe(conn, true, None)?;
        loud!(Err, "[DIRECT] Initial levels {:?}", self.levels);
        Ok(())
    }
    pub fn absent(&self) -> bool {
        self.levels.absent()
    }
    pub fn blocked(&self) -> bool {
        self.absent() || self.wake
    }
    #[cfg(test)]
    pub(super) fn simulate_absence(&mut self, absent: bool) {
        self.levels.saver = absent;
    }
    pub fn busy(&self, command: control::Command) -> bool {
        command != control::Command::Hide && self.blocked()
    }
    pub fn reconciling(&self) -> bool {
        self.wake || self.layout
    }
    pub fn notification(&self, event: &Event) -> Option<bool> {
        self.signals.as_ref()?.notification(event)
    }
    fn query_due(
        &self,
        now: Instant,
        force: bool,
        notification: Option<bool>,
        resume: bool,
    ) -> bool {
        force
            || resume
            || notification.is_some()
            || self.backstop.is_some_and(|t| now >= t) && (self.absent() || self.reconciling())
    }
    pub fn observe(
        &mut self,
        conn: &impl Connection,
        force: bool,
        event: Option<bool>,
    ) -> Result<bool, HostError> {
        let Some(signals) = &mut self.signals else {
            return Ok(false);
        };
        let resume = signals
            .clock
            .as_mut()
            .map(ResumeClock::read)
            .transpose()?
            .unwrap_or(false);
        self.observe_with(Instant::now, force, event, resume, |s| s.current(conn))
    }
    fn observe_with(
        &mut self,
        now: impl Fn() -> Instant,
        force: bool,
        event: Option<bool>,
        resume: bool,
        query: impl FnOnce(&Signals) -> Result<Levels, HostError>,
    ) -> Result<bool, HostError> {
        if !self.query_due(now(), force, event, resume) {
            return Ok(false);
        }
        let levels = query(self.signals.as_ref().unwrap())?;
        let now = now();
        self.backstop = Some(now + BACKSTOP);
        Ok(self.update(levels, resume, event == Some(true), now))
    }
    fn update(&mut self, levels: Levels, resume: bool, pulse: bool, now: Instant) -> bool {
        let before = self.levels;
        let interrupted = resume || (!before.absent() && (pulse || levels.absent()));
        self.levels = levels;
        if before != levels || interrupted {
            same!(
                Err,
                "[DIRECT] Display at {now:?} {levels:?} resumed={resume} interrupted={interrupted}"
            );
            self.retry = None;
        }
        if interrupted {
            self.redrawn = false;
            self.installed = false;
            self.first_step = true;
        }
        if levels.absent() {
            self.budget.run(now, false);
        } else if before.absent() && self.reconciling() {
            self.budget.run(now, true);
        }
        interrupted
    }
    pub fn visibility(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.wake = false;
            self.redrawn = false;
            self.installed = false;
            if !self.layout {
                self.finish()
            }
        } else if self.absent() {
            self.wake = true
        }
    }
    pub fn finish(&mut self) {
        self.budget = Budget::default();
        self.layout = false;
        self.layout_error = None;
        self.wake = false;
        self.redrawn = false;
        self.installed = false;
        self.retry = None;
    }
    pub fn observe_workarea(&mut self, layout: &x11::monitors::DesktopLayout) {
        self.workarea_seen |= layout.desktop_workarea.is_some();
    }

    pub fn deadline(&self, now: Instant, can_service: bool) -> Option<Instant> {
        let idle = self.signals.as_ref()?.clock.is_some() && !self.hidden;
        let observing = self.absent() || self.reconciling();
        [
            idle.then_some(now + BACKSTOP),
            self.backstop.filter(|_| observing),
            self.budget.deadline(WAKE).filter(|_| can_service),
            self.retry.filter(|_| can_service && !self.absent()),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

pub(super) fn transient(e: &HostError) -> bool {
    e.is::<x11::monitors::LayoutPending>()
        || matches!(
            e.downcast_ref::<geometry::PlacementError>(),
            Some(
                geometry::PlacementError::EmptyUsableArea
                    | geometry::PlacementError::WindowExceedsBounds { .. }
            )
        )
}

impl Display {
    pub fn startup_layout(
        &mut self,
        conn: &x11rb::rust_connection::RustConnection,
        owner: &mut ControlWindow,
        root: u32,
        atoms: &x11::monitors::LayoutAtoms,
        size: Size,
    ) -> Result<x11::monitors::DesktopLayout, HostError> {
        self.init(conn, root)?;
        let mut interrupted = self.absent();
        loop {
            let now = Instant::now();
            self.budget.run(now, interrupted && !self.absent());
            if !self.absent() {
                if self.budget.exhausted(now, WAKE) {
                    return Err(self
                        .layout_error
                        .take()
                        .unwrap_or_else(|| "Direct startup layout expired".into()));
                }
                owner.verify_startup_ownership(conn)?;
                let result = query_desktop_layout(conn, root, atoms, None).and_then(|layout| {
                    checked_probe_bounds(layout.usable_area, size)?;
                    Ok(layout)
                });
                if self.observe(conn, true, None)? {
                    interrupted = true;
                    continue;
                }
                match result {
                    Ok(layout) => {
                        self.observe_workarea(&layout);
                        self.finish();
                        return Ok(layout);
                    }
                    Err(e) if interrupted && transient(&e) => self.layout_error = Some(e),
                    Err(e) => return Err(e),
                }
            }
            let until = if self.absent() {
                self.backstop
            } else {
                Some((Instant::now() + RECHECK).min(self.budget.deadline(WAKE).unwrap()))
            };
            let events = x11::events::drain_events_bounded(&mut None, 64, || {
                conn.poll_for_event_with_sequence()
            })?;
            if events.is_empty() {
                x11::events::wait_x11(conn, until)?;
            }
            for (e, _) in events {
                if owner.handle_event(conn, &e)? {
                    return Err(
                        Fault::ControlLost.attach("Control endpoint lost during display wait")
                    );
                }
                if let Event::Error(err) = &e {
                    return Err(format!("X11 startup: {err:?}").into());
                }
                owner.route_request(conn, &e, None, false)?;
                interrupted |= self.observe(conn, false, self.notification(&e))?;
            }
            interrupted |= self.observe(conn, false, None)?;
        }
    }
}

pub(super) fn exceptional(began: Instant, returned: Instant) -> bool {
    returned.duration_since(began) >= Duration::from_millis(100)
}

impl ProbeRuntime {
    pub(super) fn return_lookahead(
        &mut self,
        conn: &impl Connection,
        buffered_event: &mut Option<(Event, u64)>,
    ) -> Result<(), HostError> {
        *buffered_event = conn.poll_for_event_with_sequence()?;
        if buffered_event.is_none() {
            self.settle_return(false)?;
        }
        Ok(())
    }

    pub(super) fn defer_layout_loss(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        error: &HostError,
    ) -> Result<bool, HostError> {
        if self.direct.is_some()
            && transient(error)
            && (self.display_check(conn, window, true, None)?
                || self.display.reconciling()
                || self.display.absent())
        {
            self.display.layout = true;
            return Ok(true);
        }
        Ok(false)
    }
    pub(super) fn settle_return(&mut self, crossed: bool) -> Result<(), HostError> {
        let Some(ret) = self.display.pending.take() else {
            return Ok(());
        };
        let state = self.direct.as_mut().unwrap();
        if let Some(evaluated) = ret.opportunity {
            let skipped = self.frame_timing.finish_direct_opportunity(
                evaluated,
                if crossed { ret.began } else { ret.returned },
            )?;
            state.note_lattice_skips(skipped);
        }
        if crossed || exceptional(ret.began, ret.returned) {
            kept!(
                Err,
                Kept::PresentStalled { crossed },
                "[DIRECT] Return dispatch={:?} returned={:?} stall={:?} excluded={crossed}",
                ret.began,
                ret.returned,
                ret.returned.duration_since(ret.began)
            );
        }
        if crossed {
            self.frame_timing.update_eligibility(ret.began, false)?;
        } else if let Some(stop) = ret.stop {
            self.frame_timing.update_eligibility(stop, false)?;
        }
        match ret.decision {
            Decision::Retry(scheduled) => state.refusal(scheduled, ret.returned, crossed)?,
            Decision::Expired(error) if !crossed => return Err(error),
            _ => {}
        }
        Ok(())
    }

    pub(super) fn display_check(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        force: bool,
        notification: Option<bool>,
    ) -> Result<bool, HostError> {
        // A genuine On is already positive. Do not wait for another reply
        // before fencing, even when Off has overtaken this notification.
        if notification == Some(true) && !self.display.absent() {
            self.display.update(
                Levels {
                    saver: true,
                    ..self.display.levels
                },
                false,
                true,
                Instant::now(),
            );
            self.interrupt_display(window, |runtime, window| {
                runtime.fence_visibility_input(conn, window)
            })?;
            self.display.observe(conn, true, None)?;
            return Ok(true);
        }
        if !self.display.observe(conn, force, notification)? {
            return Ok(false);
        }
        self.interrupt_display(window, |runtime, window| {
            runtime.fence_visibility_input(conn, window)
        })?;
        Ok(true)
    }
    pub(super) fn interrupt_display(
        &mut self,
        window: &mut ManagedProbeWindow,
        fence: impl FnOnce(&mut Self, &mut ManagedProbeWindow) -> Result<(), HostError>,
    ) -> Result<(), HostError> {
        self.settle_return(true)?;
        let now = crate::clock::now();
        self.interrupt_frame_eligibility(now)?;
        let direct = self.direct.as_mut().unwrap();
        if direct.startup_sample_deadline.is_some() {
            self.display.layout = true;
            return Ok(());
        }
        self.display.wake = !self.display.hidden;
        if self.display.wake && !self.display.absent() {
            self.display.budget.run(now, true);
        }
        if let Some(input) = &mut self.developer_input {
            input.reject_buffered()
        }
        if self.body == BodyAvailability::AwaitingMap && self.pending_map_input.is_some() {
            // Initial input is still the checked empty shape. Keep only the
            // sequence needed to recognize the genuine map.
            self.input_fence.blocked = true;
            self.input_fence.empty_confirmed = true;
            return Ok(());
        }
        direct.retire_on_wake();
        direct.retirement_service(now, false);
        if self.input_fence.blocked && self.input_fence.empty_confirmed {
            // A required correction owns its original confirmation deadline.
            self.leave_view();
            self.interrupt_intent("display unavailable")?;
        } else {
            fence(self, window)?;
        }
        if self.layers.pending().is_some() {
            abort_layer(&mut self.layers, "display unavailable");
        }
        kept!(
            Err,
            Kept::DisplayFenced {
                hidden: self.display.hidden
            },
            "[DIRECT] Display fenced at {now:?} hidden={} retiring={}",
            self.display.hidden,
            self.direct.as_ref().unwrap().retiring()
        );
        Ok(())
    }
    pub(super) fn display_visibility(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        atoms: &x11::visibility::VisibilityAtoms,
        root: u32,
    ) -> Result<(), HostError> {
        if self.body == BodyAvailability::AwaitingMap || self.body == BodyAvailability::Destroyed {
            return Ok(());
        }
        let snapshot = atoms.observe(conn, root, window.window)?;
        use control::Visibility::*;
        if snapshot.evidence.destroyed {
            window.window_resource.externally_destroyed();
            self.unavailable(true);
        } else if matches!(
            snapshot.candidate.visibility,
            Minimized | NotMinimizedElsewhere
        ) || !window.is_viewable(conn)?
        {
            self.display.visibility(true);
        } else if snapshot.candidate.visibility == NotMinimizedHere {
            self.display.visibility(false);
        }
        Ok(())
    }
}

/// The normal frame gate requires installed input. This is the only branch
/// allowed to use the presenter behind a checked empty display fence.
pub(super) struct WakeTurn<'a, 'd> {
    pub owner: &'a mut ControlWindow,
    pub target: direct::NativeTarget<'d>,
    pub presenter: &'a mut dyn direct::Presenter,
    pub desktop: &'a mut u32,
    pub buffered: &'a mut Option<(Event, u64)>,
    pub host_deadline: Option<Instant>,
    pub startup: Option<Instant>,
}
impl Display {
    pub(super) fn validation_allowed(&self, now: Instant) -> bool {
        self.redrawn || !self.budget.exhausted(now, WAKE)
    }
    pub(super) fn invalidate_proof(&mut self, layout: bool, repaint: bool) -> bool {
        self.layout |= layout;
        self.retry = None;
        // A layout notification invalidates the observation, not the redraw.
        // Reconciliation compares fresh layout and placement before re-enabling.
        if repaint {
            self.redrawn = false
        }
        std::mem::take(&mut self.installed)
    }
    fn admission(&mut self, now: Instant) -> Result<(), HostError> {
        if self.budget.exhausted(now, WAKE) {
            return Err(self
                .layout_error
                .take()
                .unwrap_or_else(|| "Direct wake admission expired".into()));
        }
        Ok(())
    }
    fn defer(&mut self, now: Instant, e: HostError) -> Result<(), HostError> {
        if self.budget.exhausted(now, WAKE) {
            return Err(e);
        }
        self.layout_error = Some(e);
        self.retry = Some(now + RECHECK);
        Ok(())
    }
}

impl<C: Connection> NativeVisibility<'_, C> {
    pub(super) fn observe_admission(&mut self) -> Result<bool, HostError> {
        self.runtime
            .display_check(self.conn, self.window, true, None)?;
        Ok(!self.runtime.display.blocked())
    }
    pub(super) fn wake_layout(
        &mut self,
    ) -> Result<(x11::monitors::DesktopLayout, geometry::ValidOriginBounds), HostError> {
        let layout = x11::monitors::query_control_layout(
            self.conn,
            self.root,
            self.layout_atoms,
            self.selected_monitor,
        )?;
        // A WM that has never supplied a workarea can use monitor bounds.
        // Withdrawal of a previously valid workarea can mean layout settling.
        if self.runtime.display.workarea_seen && layout.desktop_workarea.is_none() {
            return Err(
                x11::monitors::LayoutPending("Missing current desktop workarea".into()).into(),
            );
        }
        let bounds = checked_probe_bounds(layout.usable_area, self.runtime.committed_size()?)?;
        self.runtime.carry.layout(&layout);
        self.runtime.display.observe_workarea(&layout);
        Ok((layout, bounds))
    }
    fn wake_ready(&mut self, turn: &mut WakeTurn<'_, '_>, force: bool) -> Result<bool, HostError> {
        if self
            .runtime
            .display_check(self.conn, self.window, force, None)?
            || self.runtime.display.absent()
        {
            return Ok(false);
        }
        *turn.buffered = self.conn.poll_for_event_with_sequence()?;
        let now = Instant::now();
        Ok(turn.buffered.is_none()
            && !turn
                .host_deadline
                .into_iter()
                .chain(turn.startup)
                .any(|d| now >= d))
    }

    /// Returns true for an immediate owner continuation, false to wait on
    /// the composed host, display and slot deadlines.
    pub(super) fn reconcile(&mut self, mut turn: WakeTurn<'_, '_>) -> Result<bool, HostError> {
        let now = Instant::now();
        let completing = self.runtime.display.redrawn;
        let expired = !self.runtime.display.validation_allowed(now);
        if expired && !self.wake_ready(&mut turn, true)? {
            return Ok(true);
        }
        if !expired && self.runtime.display.retry.is_some_and(|t| now < t) {
            return Ok(false);
        }
        self.runtime.display.retry = None;
        if self.runtime.body == BodyAvailability::AwaitingMap && self.runtime.display.wake {
            return Ok(false);
        }
        turn.owner.verify_startup_ownership(self.conn)?;
        let snapshot = if expired || turn.owner.is_starting() {
            self.atoms
                .observe(self.conn, self.root, self.window.window)?
        } else {
            self.observe()?
        };
        if snapshot.evidence.destroyed {
            self.window.window_resource.externally_destroyed();
            self.runtime.unavailable(true);
        }
        if self.runtime.body == BodyAvailability::Destroyed {
            return Ok(true);
        }
        let local = snapshot.candidate.visibility == control::Visibility::NotMinimizedHere;
        if !self.runtime.display.reconciling() {
            return Ok(true);
        }
        if self.runtime.display.wake && !turn.owner.is_starting() && !local {
            self.runtime
                .display_visibility(self.conn, self.window, self.atoms, self.root)?;
            if !self.runtime.display.reconciling() {
                return Ok(true);
            }
        }
        // An ordered nonlocal transition can finish the remaining layout
        // validation after cutoff. Require fresh membership and a settled fence.
        let retiring_nonlocal = !turn.owner.is_starting()
            && self.runtime.display.hidden
            && !self.runtime.display.wake
            && snapshot.candidate.visibility == control::Visibility::NotMinimizedElsewhere
            && self.runtime.visibility_dispatch_eligible()
            && self.window.in_flight_moves.is_empty();
        let past_admission = !self.runtime.display.validation_allowed(Instant::now());
        if past_admission && !retiring_nonlocal {
            if !expired && !self.wake_ready(&mut turn, true)? {
                return Ok(true);
            }
            self.runtime.display.admission(Instant::now())?;
        }
        let (layout, bounds) = match self.wake_layout() {
            Ok(result) => result,
            Err(e) if transient(&e) => {
                if self
                    .runtime
                    .display_check(self.conn, self.window, true, None)?
                {
                    return Ok(true);
                }
                self.runtime.display.layout = true;
                self.runtime.display.defer(Instant::now(), e)?;
                return Ok(false);
            }
            Err(e) => return Err(e),
        };
        let monitor = layout
            .primary_monitor
            .as_ref()
            .ok_or("Missing wake monitor")?;
        let refresh = x11::monitors::monitor_refresh(self.conn, self.root, monitor)?;
        let attrs = self
            .conn
            .get_window_attributes(self.window.window)?
            .reply()?;
        let geom = self.conn.get_geometry(self.window.window)?.reply()?;
        let actual = self
            .window
            .query_actual_root_geometry(self.conn, self.root)?;
        if attrs.visual != turn.target.visual
            || geom.root != self.root
            || geom.depth != turn.target.depth
            || actual.size() != turn.target.extent.size()
            || self.window.window != turn.target.window
        {
            return Err("Direct wake body identity or extent changed".into());
        }
        if !self.wake_ready(&mut turn, false)? {
            return Ok(true);
        }
        if retiring_nonlocal
            && past_admission
            && (snapshot.observation.as_ref().is_none_or(|o| {
                o.current_desktop != control::Evidence::Readable(layout.current_desktop)
            }) || !bounds.contains(actual.origin())
                || attrs.map_state == x11rb::protocol::xproto::MapState::VIEWABLE)
        {
            self.runtime.display.defer(
                Instant::now(),
                "Direct nonlocal wake placement or workspace unresolved".into(),
            )?;
            return Ok(false);
        }
        let changed = *self.area != layout.usable_area || *turn.desktop != layout.current_desktop;
        let redraw_invalid =
            completing && (changed || self.runtime.display.origin != Some(actual.origin()));
        if redraw_invalid {
            // Keep the invalidation even if visibility still needs settling.
            self.runtime.display.redrawn = false;
        }
        self.runtime.observe_routine_bounds(*self.bounds, bounds);
        *self.bounds = bounds;
        *self.area = layout.usable_area;
        *turn.desktop = layout.current_desktop;
        if self.runtime.display.layout
            || !completing && self.runtime.body != BodyAvailability::Ready
        {
            let period = self
                .runtime
                .direct
                .as_mut()
                .unwrap()
                .configure_rate(refresh)?;
            self.runtime
                .frame_timing
                .rearm_direct(Instant::now(), period)?;
        }
        self.runtime.display.layout = false;
        self.runtime.display.layout_error = None;
        if !self.runtime.display.wake {
            self.runtime.display.finish();
            if local && !turn.owner.is_starting() && self.fenced() {
                restore_deferred_input(self)?;
            }
            return Ok(true);
        }
        if !local
            || attrs.map_state != x11rb::protocol::xproto::MapState::VIEWABLE
            || snapshot.observation.as_ref().is_none_or(|o| {
                o.current_desktop != control::Evidence::Readable(layout.current_desktop)
            })
        {
            self.runtime
                .display
                .defer(Instant::now(), "Direct wake visibility unresolved".into())?;
            return Ok(false);
        }
        if redraw_invalid {
            self.runtime.display.admission(Instant::now())?;
            return Ok(true);
        }
        if !bounds.contains(actual.origin()) {
            self.runtime.display.admission(Instant::now())?;
        }
        self.runtime.body = BodyAvailability::Validating;
        self.runtime
            .placement_snapshot(self.conn, self.window, actual, &bounds)?;
        if self.runtime.body != BodyAvailability::Ready
            || !self.runtime.visibility_dispatch_eligible()
            || !self.window.in_flight_moves.is_empty()
        {
            self.runtime
                .display
                .defer(Instant::now(), "Direct wake placement unsettled".into())?;
            return Ok(false);
        }
        self.runtime.require_body_region()?;
        if completing {
            turn.owner.verify_startup_ownership(self.conn)?;
            if !self.wake_ready(&mut turn, true)? {
                return Ok(true);
            }
            let input = InputPlacement {
                selected_monitor: self.selected_monitor,
                observed_monitor: monitor.name_atom,
                geometry: actual,
                bounds,
            };
            if let Err(original) =
                self.runtime
                    .restore_visibility_input(self.conn, self.window, &snapshot, &input)
            {
                if let Err(cleanup) = self.fence() {
                    loud!(Err, "[DIRECT] Wake SET cleanup: {cleanup}");
                }
                return Err(original);
            }
            self.runtime.display.hidden = false;
            self.runtime.display.installed = true;
            kept!(
                Err,
                Kept::WakeChecked,
                "[DIRECT] Wake checked SET sequence={:?}",
                self.runtime.input_fence.enabled_after
            );
            self.runtime
                .display_check(self.conn, self.window, true, None)?;
            *turn.buffered = self.conn.poll_for_event_with_sequence()?;
            return Ok(true);
        }
        self.runtime.display.admission(Instant::now())?;
        if self.runtime.direct.as_ref().unwrap().retiring() {
            return self
                .runtime
                .retire_turn(self.conn, self.window, turn.presenter, turn.buffered);
        }
        if let Some(t) = self
            .runtime
            .direct
            .as_ref()
            .unwrap()
            .retry()
            .filter(|t| *t > Instant::now())
        {
            self.runtime.display.retry = Some(t);
            return Ok(false);
        }
        if !self.wake_ready(&mut turn, true)? {
            return Ok(true);
        }
        self.runtime
            .wake_redraw(turn.presenter, actual.origin(), Instant::now)?;
        self.runtime
            .display_check(self.conn, self.window, true, None)?;
        self.runtime.return_lookahead(self.conn, turn.buffered)?;
        Ok(true)
    }
}
impl ProbeRuntime {
    fn wake_redraw(
        &mut self,
        presenter: &mut dyn direct::Presenter,
        origin: Point,
        mut now: impl FnMut() -> Instant,
    ) -> Result<(), HostError> {
        let began = now();
        self.display.admission(began)?;
        let outcome = direct::call("wake redraw", || presenter.present(None))?;
        let returned = now();
        kept!(
            Err,
            Kept::WakeRedraw,
            "[DIRECT] Wake redraw began={began:?} returned={returned:?}"
        );
        if matches!(outcome, direct::Present::Retry) {
            self.display.pending = Some(Return {
                began,
                returned,
                opportunity: None,
                stop: None,
                decision: Decision::Retry(false),
            });
        } else {
            self.direct
                .as_mut()
                .unwrap()
                .finish_present(outcome, None, began, returned)?;
            self.display.redrawn = true;
            self.display.origin = Some(origin);
        }
        Ok(())
    }
    pub(super) fn retire_turn(
        &mut self,
        conn: &impl Connection,
        window: &mut ManagedProbeWindow,
        presenter: &mut dyn direct::Presenter,
        buffered: &mut Option<(Event, u64)>,
    ) -> Result<bool, HostError> {
        self.display.retry = None;
        let state = self.direct.as_mut().unwrap();
        let now = Instant::now();
        let deadline = state.retirement_service(now, true).unwrap();
        if !state.has_completed_sample() {
            if now < deadline {
                self.display.retry = Some(deadline);
                return Ok(false);
            }
            if state.admit_retirement(now).is_err() {
                self.display_check(conn, window, true, None)?;
                return Err(Fault::AlphaTimeout.attach("Direct stale alpha retirement expired"));
            }
            if self.display.wake {
                self.display.admission(now)?;
            }
            let result = direct::call("retire alpha", || presenter.poll_alpha())?;
            let returned = Instant::now();
            state.note_poll(result, returned)?;
            if !state.has_completed_sample() && state.admit_retirement(returned).is_err() {
                self.display_check(conn, window, true, None)?;
                return Err(Fault::AlphaTimeout.attach("Direct stale alpha retirement expired"));
            }
        }
        if state.has_completed_sample() {
            state.discard_retired()?;
            loud!(
                Err,
                "[DIRECT] Revoked alpha retired at {:?}",
                Instant::now()
            );
        }
        self.display_check(
            conn,
            window,
            now.elapsed() >= Duration::from_millis(100),
            None,
        )?;
        *buffered = conn.poll_for_event_with_sequence()?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::test_window;
    use control::{
        Capability, Command, Evidence, MapState, VisibilityEvidence, WmState, Workspace,
    };

    #[test]
    fn subscription_evidence_and_query_policy() {
        let start = Instant::now();
        for ns in [99_999_999, 100_000_000, 100_000_001] {
            assert_eq!(
                exceptional(start, start + Duration::from_nanos(ns)),
                ns >= 100_000_000
            );
        }
        assert!(dpms_supported(1, 1) && dpms_supported(1, 2));
        assert!(!dpms_supported(1, 0) && !dpms_supported(2, 0));
        let sig = Signals {
            root: 7,
            saver: true,
            dpms: true,
            vt: 88,
            clock: None,
        };
        let mut e = saver::NotifyEvent {
            root: 7,
            state: saver::State::ON,
            forced: true,
            ..Default::default()
        };
        assert_eq!(sig.notification(&Event::ScreensaverNotify(e)), Some(true));
        e.root = 8;
        assert_eq!(sig.notification(&Event::ScreensaverNotify(e)), None);
        e.root = 7;
        e.response_type = 128;
        assert_eq!(sig.notification(&Event::ScreensaverNotify(e)), None);
        let mut property = x11rb::protocol::xproto::PropertyNotifyEvent {
            window: 7,
            atom: 88,
            state: x11rb::protocol::xproto::Property::DELETE,
            ..Default::default()
        };
        assert_eq!(
            sig.notification(&Event::PropertyNotify(property)),
            Some(false)
        );
        property.atom = 89;
        assert_eq!(sig.notification(&Event::PropertyNotify(property)), None);
        let t = Instant::now();
        let mut d = Display {
            backstop: Some(t),
            signals: Some(sig),
            ..Default::default()
        };
        for hidden in [false, true] {
            d.visibility(hidden);
            assert_eq!(
                (0..1000)
                    .filter(|i| d.query_due(t + direct::SAMPLE_POLL * *i, false, None, false))
                    .count(),
                0
            );
        }
        for (force, hint, resume) in [
            (true, None, false),
            (false, Some(true), false),
            (false, Some(false), false),
            (false, None, true),
        ] {
            assert!(d.query_due(t, force, hint, resume))
        }
        d.simulate_absence(true);
        assert!(d.query_due(t, false, None, false));
        assert!(saved(saver::State::ON).unwrap());
        assert!(!saved(saver::State::DISABLED).unwrap());
        assert!(saved(255.into()).is_err());
        assert!(!powered_down(false, 65535u16.into()).unwrap());
        assert!(powered_down(true, 65535u16.into()).is_err());
        for level in [
            dpms::DPMSMode::STANDBY,
            dpms::DPMSMode::SUSPEND,
            dpms::DPMSMode::OFF,
        ] {
            assert!(powered_down(true, level).unwrap())
        }
    }

    #[test]
    fn activation_in_lookahead_revokes_pending_motion_and_prevents_dispatch() {
        let mut r = ProbeRuntime::test_input_enabled();
        let mut w = test_window();
        let t = Instant::now();
        direct::install_test_coverage(&mut r, w.window, t, false);
        r.body = BodyAvailability::Ready;
        r.pending_move = Some(Point::new(110, 120));
        r.display.signals = Some(Signals {
            root: 9,
            saver: true,
            dpms: true,
            vt: 10,
            clock: None,
        });
        let mut queue = (0..64)
            .map(|_| Event::PropertyNotify(Default::default()))
            .chain([Event::ScreensaverNotify(saver::NotifyEvent {
                root: 9,
                state: saver::State::ON,
                ..Default::default()
            })]);
        let batch =
            x11::events::drain_events_bounded(&mut None, 64, || Ok::<_, ()>(queue.next())).unwrap();
        assert_eq!(batch.len(), 64);
        assert!(batch.iter().all(|e| r.display.notification(e).is_none()));
        let positive = r.display.notification(&queue.next().unwrap()).unwrap();
        assert!(r.display.update(
            Levels {
                saver: true,
                ..Default::default()
            },
            false,
            positive,
            t
        ));
        let mut releases = 0;
        r.interrupt_display(&mut w, |r, w| {
            r.fence_visibility_input_with(
                w,
                || Ok(80),
                |_, _| {
                    releases += 1;
                    Ok(())
                },
                |_| Ok(()),
            )
        })
        .unwrap();
        assert_eq!(releases, 1);
        assert!(r.pending_move.is_none());
        assert!(!r.accepts_input());
        assert!(r.direct_service_at(&w, false, t + WAKE).is_none());
        assert!(!r.display.update(
            Levels {
                saver: true,
                ..Default::default()
            },
            false,
            true,
            t + WAKE
        ));
        assert!(!r.display.update(Levels::default(), false, false, t + WAKE));
        assert!(r.display.wake && !r.display.absent());
        assert!(r.direct_service_at(&w, false, t + WAKE).is_none());
    }

    #[test]
    fn current_observations_are_conditional_and_fail_closed() {
        let start = Instant::now();
        let mut d = Display {
            signals: Some(Signals {
                root: 1,
                saver: false,
                dpms: true,
                vt: 8,
                clock: None,
            }),
            ..Default::default()
        };
        let mut queries = 0;
        let mut sample = |d: &mut Display, t, force, away| {
            d.observe_with(
                || t,
                force,
                None,
                false,
                |sig| {
                    assert!(sig.dpms);
                    queries += 1;
                    Ok(Levels {
                        power: away,
                        ..Default::default()
                    })
                },
            )
            .unwrap()
        };
        for i in 0..500 {
            assert!(!sample(
                &mut d,
                start + direct::SAMPLE_POLL * i,
                false,
                true
            ));
        }
        let t = start + WAKE;
        assert!(sample(&mut d, t, true, true));
        assert!(d.absent());
        assert!(!sample(
            &mut d,
            t + BACKSTOP - Duration::from_nanos(1),
            false,
            false
        ));
        assert!(d.absent());
        assert!(d
            .observe_with(
                || t + BACKSTOP,
                false,
                None,
                false,
                |_| Err("transport".into())
            )
            .is_err());
        assert!(d.absent());
        assert!(!sample(&mut d, t + BACKSTOP, false, false));
        assert!(!d.absent());
        assert_eq!(queries, 2);
    }

    #[test]
    fn property_and_interleaved_levels() {
        let mut prop = GetPropertyReply {
            type_: AtomEnum::INTEGER.into(),
            format: 32,
            value_len: 1,
            length: 1,
            value: 0u32.to_ne_bytes().to_vec(),
            ..Default::default()
        };
        assert_eq!(vt_away(&prop), Some(true));
        prop.value = 1u32.to_ne_bytes().to_vec();
        assert_eq!(vt_away(&prop), Some(false));
        for bad in [
            GetPropertyReply::default(),
            GetPropertyReply {
                format: 8,
                ..prop.clone()
            },
            GetPropertyReply {
                value_len: 2,
                ..prop.clone()
            },
            GetPropertyReply {
                bytes_after: 4,
                ..prop.clone()
            },
            GetPropertyReply {
                type_: AtomEnum::CARDINAL.into(),
                ..prop.clone()
            },
            GetPropertyReply {
                value: 2u32.to_ne_bytes().to_vec(),
                ..prop.clone()
            },
        ] {
            assert_eq!(vt_away(&bad), None);
        }
        let mut d = Display::default();
        let now = Instant::now();
        let mut levels = Levels {
            saver: true,
            power: true,
            vt: Some(false),
        };
        assert!(d.update(levels, false, false, now));
        levels.saver = false;
        assert!(!d.update(levels, false, false, now));
        assert!(d.absent());
        levels.power = false;
        levels.vt = Some(true);
        assert!(!d.update(levels, false, false, now));
        assert!(d.absent());
        levels.vt = None;
        assert!(!d.update(levels, false, false, now));
        assert!(!d.absent());
        assert!(d.update(levels, false, true, now)); // complete On-Off
        assert!(d.update(levels, true, false, now));
    }

    #[test]
    fn resume_requires_offset_proof_even_after_a_long_stop() {
        let mut c = ResumeClock::default();
        assert!(!c.record(0, 100, 10).unwrap());
        assert!(!c
            .record(1_000_000_000, 1_000_000_100, 1_000_000_000)
            .unwrap());
        assert!(!c.record(0, 20_000_000, 20_000_000).unwrap());
        assert!(!c.record(0, 10_000_099, 0).unwrap());
        assert!(c.record(0, 10_000_100, 0).unwrap());
        assert!(!c.record(0, 10_000_100, 0).unwrap());
        assert!(c.record(0, 20_000_101, 0).unwrap());
        assert!(c.record(1, 0, 0).is_err());
        assert!(c.record(1, i128::MIN, 1).is_err());
    }

    #[test]
    fn hidden_ends_only_body_work_and_preserves_dirty_layout_limit() {
        let mut d = Display::default();
        let start = Instant::now();
        d.wake = true;
        d.layout = true;
        d.budget.run(start, true);
        d.budget.run(start + Duration::from_secs(3), false);
        d.visibility(true);
        d.simulate_absence(true);
        assert!(!d.busy(Command::Hide));
        for c in [
            Command::Show,
            Command::BringTop,
            Command::BringHere,
            Command::Recover,
        ] {
            assert!(d.busy(c))
        }
        assert!(!d.wake && d.layout);
        d.simulate_absence(false);
        assert!(!d.busy(Command::Show));
        let resume = start + Duration::from_secs(100);
        d.budget.run(resume, true);
        let end = resume + Duration::from_secs(2);
        let area = geometry::Rect::new(0, 0, 100, 10);
        let err = checked_probe_bounds(area, Size::new(160, 160)).unwrap_err();
        assert!(transient(&err));
        assert!(!transient(&HostError::from("broken transport")));
        d.defer(resume, err).unwrap();
        assert_eq!(d.retry, Some(resume + RECHECK));
        assert!(d.admission(end - Duration::from_nanos(1)).is_ok());
        assert!(
            checked_probe_bounds(geometry::Rect::new(0, 0, 300, 300), Size::new(160, 160)).is_ok()
        );
        assert!(d.admission(end).is_err());
        assert!(d.admission(end + Duration::from_nanos(1)).is_err());
        d.finish();
        assert!(!d.reconciling());
    }

    #[test]
    fn interrupted_operations_retain_their_single_deadline_and_never_claim_input() {
        let t = Instant::now();
        for command in [
            Command::BringTop,
            Command::BringHere,
            Command::Show,
            Command::Recover,
        ] {
            for expired in [false, true] {
                let mut active = None;
                let request = control::Request {
                    command,
                    reply_xid: 9,
                    request_id: 99,
                    epoch: 11,
                };
                let destination = if matches!(command, Command::BringHere | Command::Recover) {
                    2
                } else {
                    control::NO_DESTINATION
                };
                assert_eq!(
                    control::admit(
                        &mut active,
                        request,
                        destination,
                        control::Lifecycle::Ready,
                        true,
                        t
                    ),
                    control::Admission::Reply(
                        control::Status::Busy,
                        control::Reason::Busy,
                        control::Stage::Preflight
                    )
                );
                assert!(active.is_none());
                assert_eq!(
                    control::admit(
                        &mut active,
                        request,
                        destination,
                        control::Lifecycle::Ready,
                        false,
                        t
                    ),
                    control::Admission::Admitted
                );
                let op = active.as_mut().unwrap();
                let limit = op.deadline;
                let result = interrupted_control(op, if expired { limit } else { t });
                assert_eq!(result.status(), control::Status::Failed);
                assert!(!result.detail().progress.input_ready);
                assert_eq!(op.deadline, limit);
            }
        }
    }
    #[test]
    fn activation_preserves_initial_map_proof_and_a_pending_ordinary_correction() {
        let mut w = test_window();
        let t = Instant::now();
        let mut r = ProbeRuntime::test_input_enabled();
        direct::install_test_coverage(&mut r, w.window, t, false);
        r.arm_map_input_sync(90);
        r.body = BodyAvailability::AwaitingMap;
        r.interrupt_display(&mut w, |_, _| panic!("already empty"))
            .unwrap();
        let map = MapNotifyEvent {
            response_type: x11rb::protocol::xproto::MAP_NOTIFY_EVENT,
            window: w.window,
            event: w.window,
            ..Default::default()
        };
        assert!(!r.genuine_pending_map(&map, w.window, 89));
        assert!(r.genuine_pending_map(&map, w.window, 90));
        assert!(!r.map_input_pending_for(&map, w.window, 90));
        assert!(!r.direct_startup_ready(&w));
        r.pending_map_input = None;
        r.body = BodyAvailability::Validating;
        let correction = (Point::new(100, 100), t + CONFIRMATION_TIMEOUT);
        r.correction = Some(correction);
        r.interrupt_display(&mut w, |_, _| panic!("must not erase correction"))
            .unwrap();
        assert_eq!(r.correction, Some(correction));
    }

    struct Blit(usize);
    impl direct::Presenter for Blit {
        fn prepare(
            &mut self,
            _: direct::NativeTarget<'_>,
            _: direct::Capture,
        ) -> Result<(), HostError> {
            panic!()
        }
        fn poll_alpha(&mut self) -> Result<Option<direct::AlphaSample>, HostError> {
            panic!()
        }
        fn present(
            &mut self,
            step: Option<direct::RenderStep>,
        ) -> Result<direct::Present, HostError> {
            assert!(step.is_none());
            self.0 += 1;
            Ok(direct::Present::Returned(None))
        }
        fn shutdown(&mut self) -> Result<(), HostError> {
            Ok(())
        }
    }

    #[test]
    fn late_redraw_finishes_once_across_bounded_unrelated_batches() {
        for empty in [true, false] {
            let t = Instant::now();
            let mut w = test_window();
            let mut r = ProbeRuntime::test_input_enabled();
            direct::install_test_coverage(&mut r, w.window, t, empty);
            r.body = BodyAvailability::Ready;
            r.interrupt_display(&mut w, |runtime, window| {
                runtime.fence_visibility_input_with(window, || Ok(10), |_, _| Ok(()), |_| Ok(()))
            })
            .unwrap();
            assert!(!r.accepts_input() && r.visibility_dispatch_eligible());
            let end = r.display.budget.deadline(WAKE).unwrap();
            let mut times = [end - Duration::from_nanos(1), end + WAKE].into_iter();
            let mut p = Blit(0);
            r.wake_redraw(&mut p, w.confirmed_origin(), || times.next().unwrap())
                .unwrap();
            let mut events = (0..130).map(|_| Event::PropertyNotify(Default::default()));
            let mut count = 0;
            loop {
                let batch =
                    x11::events::drain_events_bounded(&mut None, 64, || Ok::<_, ()>(events.next()))
                        .unwrap();
                if batch.is_empty() {
                    break;
                }
                count += batch.len();
                assert!(r.display.validation_allowed(end + WAKE));
            }
            assert_eq!(count, 130);
            assert!(r.display.admission(end).is_err());
            assert_eq!(p.0, 1);
            let input = InputPlacement {
                selected_monitor: 4,
                observed_monitor: 4,
                geometry: geometry::Rect::new(100, 100, 160, 160),
                bounds: geometry::ValidOriginBounds::new(0, 200, 0, 200),
            };
            let evidence = VisibilityEvidence {
                destroyed: false,
                wm_state: WmState::Normal,
                map_state: Evidence::Readable(MapState::Viewable),
                hidden: Evidence::Readable(false),
                workspace: Workspace::Current,
                capability: Capability::Supported,
                coherent: true,
            };
            r.body = BodyAvailability::Ready;
            let mut sets = 0;
            r.restore_visibility_input_with(&w, evidence, &input, |region| {
                assert_eq!(region.spans().is_empty(), empty);
                sets += 1;
                Ok(42)
            })
            .unwrap();
            assert_eq!(sets, 1);
            assert_eq!(r.input_fence.enabled_after, Some(42));
            assert!(!r.body_input_ready());
            r.display.finish();
            assert!(r.body_input_ready());
            assert!(r.direct.as_ref().unwrap().redraw_at().is_none());
        }
    }
    #[test]
    fn layout_notification_requires_validation_without_admitting_a_second_late_blit() {
        let t = Instant::now();
        let mut d = Display {
            redrawn: true,
            wake: true,
            ..Default::default()
        };
        d.budget.run(t, true);
        assert!(d.validation_allowed(t + WAKE));
        assert!(d.defer(t + WAKE, "inconclusive placement".into()).is_err());
        assert!(!d.invalidate_proof(true, false));
        assert!(d.layout && d.validation_allowed(t + WAKE));
        assert!(d.admission(t + WAKE).is_err());
        d.installed = true;
        assert!(d.invalidate_proof(true, false));
        assert!(!d.installed && d.redrawn);
        d.invalidate_proof(false, true);
        assert!(!d.validation_allowed(t + WAKE));
    }
}

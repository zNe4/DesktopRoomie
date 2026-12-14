//! Intentional actions driven by confirmed geometry and returned direct poses.

use std::time::{Duration, Instant};

use crate::developer_input::diagnostic;
use crate::geometry::{Point, ValidOriginBounds};
use crate::HostError;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Facing {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Front,
    Back,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pose {
    #[default]
    Idle,
    Walk,
    SitDown,
    Sitting,
    StandUp,
    Pet,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub id: u64,
    pub pose: Pose,
    pub facing: Facing,
    pub view: View,
    pub phase: Duration,
}

#[derive(Clone, Copy, Debug)]
pub struct Capabilities {
    pub walk_edges_per_second: f64,
    pub posture: Option<PostureDurations>,
    pub pet: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
pub struct PostureDurations {
    pub sit_down: Duration,
    pub stand_up: Duration,
}

impl Capabilities {
    pub(crate) fn validate(self) -> Result<(), HostError> {
        const MAX_FINITE_POSE: Duration = Duration::from_secs(60);
        let valid = |duration: Duration| !duration.is_zero() && duration <= MAX_FINITE_POSE;
        if !self
            .posture
            .is_none_or(|posture| valid(posture.sit_down) && valid(posture.stand_up))
            || !self.pet.is_none_or(valid)
        {
            return Err("Invalid direct finite pose duration".into());
        }
        Ok(())
    }

    pub(crate) fn speed(
        self,
        edge: u32,
        multiplier: f64,
        period: Duration,
    ) -> Result<f64, HostError> {
        let speed = self.walk_edges_per_second * f64::from(edge) * multiplier;
        let progress = speed * period.as_secs_f64();
        if !speed.is_finite()
            || speed <= 0.0
            || !multiplier.is_finite()
            || multiplier <= 0.0
            || !self.walk_edges_per_second.is_finite()
            || self.walk_edges_per_second <= 0.0
            || !progress.is_normal()
        {
            return Err("Invalid size-relative walking speed".into());
        }
        Ok(speed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Walk(Point),
    Turn(Facing),
    Stop,
    Sit,
    Stand,
    Pet,
    Poke,
}

impl Command {
    pub(crate) fn parse(line: &[u8]) -> Option<Self> {
        let mut words = std::str::from_utf8(line).ok()?.split_ascii_whitespace();
        let command = match words.next()? {
            "walk" => Self::Walk(Point::new(
                words.next()?.parse().ok()?,
                words.next()?.parse().ok()?,
            )),
            "turn" => Self::Turn(match words.next()? {
                "left" => Facing::Left,
                "right" => Facing::Right,
                _ => return None,
            }),
            "stop" => Self::Stop,
            "sit" => Self::Sit,
            "stand" => Self::Stand,
            "pet" => Self::Pet,
            "poke" => Self::Poke,
            _ => return None,
        };
        words.next().is_none().then_some(command)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Admission {
    pub origin: Point,
    pub bounds: ValidOriginBounds,
    pub ground: bool,
    pub paused: bool,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rejection {
    Busy,
    Unsupported,
    InvalidTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Terminal {
    Completed,
    Cancelled(&'static str),
    Failed(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionOrigin {
    Popup,
    Stroke,
    Developer,
    Routine,
}

impl ActionOrigin {
    fn label(self) -> &'static str {
        match self {
            Self::Popup => "menu",
            Self::Stroke => "stroke",
            Self::Developer => "stdin",
            Self::Routine => "routine",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AdmitOutcome {
    Accepted(u64),
    NoOp(u64),
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ActionOutcome {
    pub id: u64,
    pub origin: ActionOrigin,
    pub command: Command,
    pub terminal: Terminal,
}

#[derive(Debug)]
struct Walk {
    start: Point,
    target: Point,
    distance: f64,
    travelled: f64,
    eligible_since: Option<Instant>,
    arrived: bool,
    facing: Facing,
    view: View,
    requests: u64,
    confirmations: u64,
}

impl Walk {
    fn new(start: Point, target: Point, facing: Facing, view: View) -> Self {
        let (dx, dy) = differences(start, target);
        Self {
            start,
            target,
            distance: (dx as f64).hypot(dy as f64),
            travelled: 0.0,
            eligible_since: None,
            arrived: false,
            facing,
            view,
            requests: 0,
            confirmations: 0,
        }
    }

    fn step(
        &mut self,
        confirmed: Point,
        now: Instant,
        period: Duration,
        speed: f64,
    ) -> Option<Point> {
        let armed = self.eligible_since?;
        if now < armed + period {
            return None;
        }
        let elapsed = (now - armed).min(period * 2).as_secs_f64();
        self.travelled = (self.travelled + elapsed * speed).min(self.distance);
        let (dx, dy) = differences(self.start, self.target);
        let ratio = self.travelled / self.distance;
        let target = if ratio >= 1.0 {
            self.target
        } else {
            // Each interpolation stays between two checked i32 endpoints.
            Point::new(
                (f64::from(self.start.x) + dx as f64 * ratio).round() as i32,
                (f64::from(self.start.y) + dy as f64 * ratio).round() as i32,
            )
        };
        if target == confirmed {
            self.eligible_since = Some(now);
            None
        } else {
            self.eligible_since = None;
            Some(target)
        }
    }
}

fn differences(start: Point, target: Point) -> (i64, i64) {
    (
        i64::from(target.x) - i64::from(start.x),
        i64::from(target.y) - i64::from(start.y),
    )
}

fn heading(start: Point, target: Point, facing: Facing, ground: bool) -> (Facing, View) {
    let (dx, dy) = differences(start, target);
    let facing = match dx.cmp(&0) {
        std::cmp::Ordering::Less => Facing::Left,
        std::cmp::Ordering::Equal => facing,
        std::cmp::Ordering::Greater => Facing::Right,
    };
    let view = if !ground && dy < 0 && dy.abs() > dx.abs() {
        View::Back
    } else {
        View::Front
    };
    (facing, view)
}

enum Action {
    Walk(Walk),
    Sit,
    Stand,
    Pet,
    Turn,
    Stop,
    StandAfterWalk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Posture {
    Standing,
    Sitting,
}

impl Posture {
    fn pose(self) -> Pose {
        match self {
            Self::Standing => Pose::Idle,
            Self::Sitting => Pose::Sitting,
        }
    }
}

struct Active {
    id: u64,
    origin: ActionOrigin,
    command: Command,
    action: Action,
}

pub(crate) struct Intentional {
    speed: f64,
    capabilities: Capabilities,
    posture: Posture,
    seated_by_routine: bool,
    routine_terminal: Option<ActionOutcome>,
    pet_terminal: Option<Instant>,
    period: Duration,
    action_id: u64,
    active: Option<Active>,
    planned: Selection,
    submitted: Selection,
    started_at: Option<Duration>,
    restoring: bool,
    // Present only while the sole ordinary directed request awaits settlement.
    deferred: Option<(u64, Command)>,
}

impl Intentional {
    pub(crate) fn new(speed: f64, period: Duration, capabilities: Capabilities) -> Self {
        Self {
            speed,
            capabilities,
            posture: Posture::Standing,
            seated_by_routine: false,
            routine_terminal: None,
            pet_terminal: None,
            period,
            action_id: 0,
            active: None,
            planned: Selection::default(),
            submitted: Selection::default(),
            started_at: Some(Duration::ZERO),
            restoring: false,
            deferred: None,
        }
    }

    fn select(
        &mut self,
        pose: Pose,
        facing: Facing,
        view: View,
        phase: Duration,
    ) -> Result<(), HostError> {
        self.planned = Selection {
            id: self
                .planned
                .id
                .checked_add(1)
                .ok_or("Direct selection ID exhausted")?,
            pose,
            facing,
            view,
            phase,
        };
        self.started_at = None;
        Ok(())
    }

    fn front(&mut self, pose: Pose, facing: Facing) -> Result<(), HostError> {
        self.select(pose, facing, View::Front, Duration::ZERO)
    }

    fn current_action(&self) -> Option<&Action> {
        self.active.as_ref().map(|active| &active.action)
    }

    fn next_action_id(&mut self) -> Result<u64, HostError> {
        self.action_id = self
            .action_id
            .checked_add(1)
            .ok_or("Direct action ID exhausted")?;
        Ok(self.action_id)
    }

    fn noop(&mut self, command: Command, origin: ActionOrigin) -> Result<AdmitOutcome, HostError> {
        let id = self.next_action_id()?;
        let source = origin.label();
        diagnostic(format_args!("source={source} id={id} Accepted {command:?}"));
        diagnostic(format_args!("source={source} id={id} Completed"));
        Ok(AdmitOutcome::NoOp(id))
    }

    fn finish(&mut self, terminal: Terminal, now: Instant) {
        if let Some(active) = self.active.take() {
            let outcome = ActionOutcome {
                id: active.id,
                origin: active.origin,
                command: active.command,
                terminal,
            };
            if outcome.origin == ActionOrigin::Routine {
                assert!(
                    self.routine_terminal.is_none(),
                    "unconsumed routine terminal"
                );
                self.routine_terminal = Some(outcome);
            }
            if outcome.command == Command::Pet {
                self.pet_terminal = Some(now);
            }
            diagnostic(format_args!(
                "source={} id={} {terminal:?}",
                active.origin.label(),
                active.id
            ));
            if let Action::Walk(walk) = active.action {
                diagnostic(format_args!(
                    "id={} directed_requests={} directed_confirmations={} arrived={}",
                    active.id, walk.requests, walk.confirmations, walk.arrived
                ));
            }
        }
    }

    fn walk_prerequisite(&self) -> bool {
        self.walking() && self.posture == Posture::Sitting
    }

    pub(crate) fn menu_items(&self) -> [Option<crate::interaction::MenuItem>; 2] {
        use crate::interaction::MenuItem;
        [
            (self.capabilities.pet.is_some() && self.posture == Posture::Standing)
                .then_some(MenuItem::Pet),
            self.capabilities.posture.map(|_| match self.posture {
                Posture::Standing => MenuItem::Sit,
                Posture::Sitting => MenuItem::Stand,
            }),
        ]
    }

    pub(crate) fn validate(
        &self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
    ) -> Result<(), Rejection> {
        let popup_can_restore = origin == ActionOrigin::Popup
            && matches!(command, Command::Pet | Command::Sit | Command::Stand)
            && self.active.is_none()
            && self.planned.pose == self.posture.pose();
        if !host.ready
            || (self.restoring && !popup_can_restore)
            || (host.paused && matches!(command, Command::Walk(_)))
            || (origin == ActionOrigin::Routine && !self.routine_ready())
        {
            return Err(Rejection::Busy);
        }
        let busy = match self.current_action() {
            None => false,
            Some(Action::Walk(_)) if origin == ActionOrigin::Stroke => {
                self.routine_walk_step().is_none() || self.walk_prerequisite()
            }
            Some(Action::Walk(_)) => self.walk_prerequisite() && command != Command::Stop,
            Some(Action::Stop) => true,
            Some(_) => command != Command::Stop,
        };
        if busy {
            return Err(Rejection::Busy);
        }
        match command {
            Command::Sit | Command::Stand if self.capabilities.posture.is_none() => {
                return Err(Rejection::Unsupported);
            }
            Command::Pet if self.capabilities.pet.is_none() || self.posture == Posture::Sitting => {
                return Err(Rejection::Unsupported);
            }
            Command::Poke => return Err(Rejection::Unsupported),
            _ => {}
        }
        if let Command::Walk(target) = command {
            if !host.bounds.contains(target)
                || i16::try_from(target.x).is_err()
                || i16::try_from(target.y).is_err()
                || (host.ground
                    && (host.origin.y != host.bounds.max_y || target.y != host.origin.y))
            {
                return Err(Rejection::InvalidTarget);
            }
        }
        Ok(())
    }

    pub(crate) fn admit(
        &mut self,
        command: Command,
        origin: ActionOrigin,
        host: Admission,
    ) -> Result<AdmitOutcome, HostError> {
        let source = origin.label();
        if let Err(reason) = self.validate(command, origin, host) {
            reject(source, reason);
            return Ok(AdmitOutcome::Rejected(reason));
        }
        let walking = self.walking();
        let facing = self.planned.facing;
        let stationary = self.posture.pose();
        let (pose, facing, view, phase, action) = match command {
            Command::Walk(target) if target != host.origin => {
                let (next_facing, next_view) = heading(host.origin, target, facing, host.ground);
                let walk = Walk::new(host.origin, target, next_facing, next_view);
                if self.posture == Posture::Sitting {
                    (
                        Pose::StandUp,
                        facing,
                        View::Front,
                        Duration::ZERO,
                        Action::Walk(walk),
                    )
                } else {
                    let phase = if walking && self.submitted.pose == Pose::Walk {
                        self.submitted.phase
                    } else {
                        Duration::ZERO
                    };
                    (
                        Pose::Walk,
                        next_facing,
                        next_view,
                        phase,
                        Action::Walk(walk),
                    )
                }
            }
            Command::Walk(_) | Command::Stop if walking => (
                stationary,
                facing,
                View::Front,
                Duration::ZERO,
                Action::Stop,
            ),
            Command::Turn(requested) if walking || self.submitted.facing != requested => (
                stationary,
                requested,
                View::Front,
                Duration::ZERO,
                Action::Turn,
            ),
            Command::Sit if self.posture == Posture::Standing => (
                Pose::SitDown,
                facing,
                View::Front,
                Duration::ZERO,
                Action::Sit,
            ),
            Command::Stand if walking => (
                Pose::Idle,
                facing,
                View::Front,
                Duration::ZERO,
                Action::StandAfterWalk,
            ),
            Command::Stand if self.posture == Posture::Sitting => (
                Pose::StandUp,
                facing,
                View::Front,
                Duration::ZERO,
                Action::Stand,
            ),
            Command::Pet => (Pose::Pet, facing, View::Front, Duration::ZERO, Action::Pet),
            _ => return self.noop(command, origin),
        };
        let unchanged_walk = pose == Pose::Walk
            && self.planned.id == self.submitted.id
            && (
                self.submitted.pose,
                self.submitted.facing,
                self.submitted.view,
            ) == (pose, facing, view);
        let id = self.next_action_id()?;
        if !unchanged_walk {
            self.select(pose, facing, view, phase)?;
        }
        self.finish(Terminal::Cancelled("superseded"), Instant::now());
        self.restoring = false;
        diagnostic(format_args!("source={source} id={id} Accepted {command:?}"));
        self.active = Some(Active {
            id,
            origin,
            command,
            action,
        });
        Ok(AdmitOutcome::Accepted(id))
    }

    pub(crate) fn walking(&self) -> bool {
        matches!(self.current_action(), Some(Action::Walk(_)))
    }

    pub(crate) fn press_interrupts(&self) -> bool {
        self.walking()
            || self
                .active
                .as_ref()
                .is_some_and(|a| a.origin == ActionOrigin::Routine)
    }

    pub(crate) fn routine_walk_step(&self) -> Option<(u64, u64)> {
        let active = self.active.as_ref()?;
        match &active.action {
            Action::Walk(walk) if active.origin == ActionOrigin::Routine => {
                Some((active.id, walk.requests))
            }
            _ => None,
        }
    }

    pub(crate) fn routine_ready(&self) -> bool {
        self.active.is_none() && !self.restoring && self.routine_terminal.is_none()
    }

    pub(crate) fn routine_choices(&self) -> (bool, bool) {
        let posture_supported = self.capabilities.posture.is_some();
        (
            self.posture == Posture::Standing,
            posture_supported && (self.posture == Posture::Standing || self.seated_by_routine),
        )
    }

    pub(crate) fn walk_speed(&self) -> f64 {
        self.speed
    }

    pub(crate) fn pet_active(&self) -> bool {
        matches!(self.current_action(), Some(Action::Pet))
    }

    pub(crate) fn pet_terminal(&self) -> Option<Instant> {
        self.pet_terminal
    }

    pub(crate) fn take_routine_terminal(&mut self) -> Option<ActionOutcome> {
        self.routine_terminal.take()
    }

    fn walk(&mut self) -> Option<&mut Walk> {
        match &mut self.active.as_mut()?.action {
            Action::Walk(walk) => Some(walk),
            _ => None,
        }
    }

    pub(crate) fn defer(&mut self, command: Command) {
        debug_assert!(self.deferred.is_none() && self.walking());
        self.deferred = Some((self.active.as_ref().expect("walk action").id, command));
    }

    pub(crate) fn has_deferred(&self) -> bool {
        self.deferred.is_some()
    }

    pub(crate) fn take_deferred(&mut self) -> Option<Command> {
        let (id, command) = self.deferred.take()?;
        if !self.walking() || self.active.as_ref().is_none_or(|active| active.id != id) {
            reject("stdin", "walk retired");
            return None;
        }
        Some(command)
    }

    pub(crate) fn reject_deferred(&mut self, reason: &'static str) {
        if self.deferred.take().is_some() {
            reject("stdin", reason);
        }
    }

    pub(crate) fn interrupt(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.reject_deferred(reason);
        if self.active.is_some() {
            self.finish(Terminal::Cancelled(reason), Instant::now());
            self.restore(self.posture)?;
        }
        Ok(())
    }

    pub(crate) fn fail_walk(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.reject_deferred(reason);
        if self.walking() {
            self.finish(Terminal::Failed(reason), Instant::now());
            self.restore(self.posture)?;
        }
        Ok(())
    }

    pub(crate) fn reset_standing(&mut self, reason: &'static str) -> Result<(), HostError> {
        self.reject_deferred(reason);
        self.finish(Terminal::Cancelled(reason), Instant::now());
        self.restore(Posture::Standing)
    }

    fn restore(&mut self, posture: Posture) -> Result<(), HostError> {
        if !self.restoring || self.planned.pose != posture.pose() {
            self.front(posture.pose(), self.submitted.facing)?;
            self.restoring = true;
        }
        Ok(())
    }

    fn finite_duration(&self, pose: Pose) -> Option<Duration> {
        match pose {
            Pose::SitDown => self.capabilities.posture.map(|posture| posture.sit_down),
            Pose::StandUp => self.capabilities.posture.map(|posture| posture.stand_up),
            Pose::Pet => self.capabilities.pet,
            _ => None,
        }
    }

    pub(crate) fn close(&mut self, fatal: bool) {
        self.reject_deferred("owner closing");
        self.finish(
            if fatal {
                Terminal::Failed("owner error")
            } else {
                Terminal::Cancelled("owner closing")
            },
            Instant::now(),
        );
    }

    pub(crate) fn sample(
        &self,
        pose_time: Duration,
        delta: Duration,
    ) -> Result<Selection, HostError> {
        if delta.is_zero() {
            return Ok(self.submitted);
        }
        let mut sample = self.planned;
        if let Some(started) = self.started_at {
            let elapsed = pose_time
                .checked_sub(started)
                .ok_or("Direct selection clock reversed")?;
            sample.phase = sample
                .phase
                .checked_add(elapsed)
                .ok_or("Direct selection phase exhausted")?;
        }
        if let Some(end) = self.finite_duration(sample.pose) {
            sample.phase = sample.phase.min(end);
        }
        Ok(sample)
    }

    pub(crate) fn returned(
        &mut self,
        selection: Selection,
        pose_time: Duration,
        now: Instant,
    ) -> Result<(), HostError> {
        self.submitted = selection;
        if self.started_at.is_none() {
            self.started_at = Some(pose_time);
        }
        match selection.pose {
            Pose::Walk => {
                if let Some(walk) = self.walk() {
                    if walk.eligible_since.is_none() && !walk.arrived {
                        walk.eligible_since = Some(now);
                    }
                }
            }
            Pose::SitDown | Pose::StandUp | Pose::Pet => {
                if self.finite_duration(selection.pose) == Some(selection.phase) {
                    let successor = if selection.pose == Pose::SitDown {
                        Pose::Sitting
                    } else {
                        Pose::Idle
                    };
                    self.front(successor, selection.facing)?;
                }
            }
            Pose::Idle | Pose::Sitting => {
                self.posture = if selection.pose == Pose::Idle {
                    Posture::Standing
                } else {
                    Posture::Sitting
                };
                if self.posture == Posture::Standing {
                    self.seated_by_routine = false;
                } else if let Some(active) =
                    self.active.as_ref().filter(|a| a.command == Command::Sit)
                {
                    self.seated_by_routine = active.origin == ActionOrigin::Routine;
                }
                self.restoring = false;
                if let Some((facing, view)) = self
                    .walk()
                    .filter(|walk| !walk.arrived)
                    .map(|walk| (walk.facing, walk.view))
                {
                    self.select(Pose::Walk, facing, view, Duration::ZERO)?;
                } else {
                    self.finish(Terminal::Completed, now);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn confirmed(&mut self, origin: Point, now: Instant) {
        let id = self.active.as_ref().map(|active| active.id);
        if let Some(walk) = self.walk() {
            walk.confirmations += 1;
            if walk.target == origin {
                walk.arrived = true;
                diagnostic(format_args!(
                    "id={} ArrivalConfirmed {origin}",
                    id.expect("walk ID")
                ));
            } else {
                walk.eligible_since = Some(now);
            }
        }
    }

    pub(crate) fn settle_arrival(&mut self) -> Result<(), HostError> {
        if self.planned.pose == Pose::Walk && self.walk().is_some_and(|walk| walk.arrived) {
            self.front(Pose::Idle, self.planned.facing)?;
        }
        Ok(())
    }

    pub(crate) fn deadline(&mut self) -> Option<Instant> {
        let period = self.period;
        Some(self.walk()?.eligible_since? + period)
    }

    pub(crate) fn step(&mut self, origin: Point, now: Instant) -> Option<Point> {
        let (period, speed) = (self.period, self.speed);
        let walk = self.walk()?;
        let target = walk.step(origin, now, period, speed)?;
        walk.requests += 1;
        Some(target)
    }
}

pub(crate) fn reject(source: &str, reason: impl std::fmt::Debug) {
    diagnostic(format_args!("source={source} Rejected {reason:?}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_millis(20);
    const FINITE: Duration = Duration::from_millis(100);
    const CAPS: Capabilities = Capabilities {
        walk_edges_per_second: 0.5,
        posture: Some(PostureDurations {
            sit_down: FINITE,
            stand_up: FINITE,
        }),
        pet: Some(FINITE),
    };

    fn host(origin: Point) -> Admission {
        Admission {
            origin,
            bounds: ValidOriginBounds::new(-100, 100, -100, 100),
            ground: false,
            paused: false,
            ready: true,
        }
    }

    fn returned(intent: &mut Intentional, time: Duration) -> Selection {
        let selection = intent.sample(time, PERIOD).unwrap();
        intent.returned(selection, time, Instant::now()).unwrap();
        selection
    }

    fn sit(intent: &mut Intentional, host: Admission) {
        intent
            .admit(Command::Sit, ActionOrigin::Developer, host)
            .unwrap();
        assert_eq!(returned(intent, PERIOD).pose, Pose::SitDown);
        let endpoint = returned(intent, PERIOD + FINITE);
        assert_eq!((endpoint.pose, endpoint.phase), (Pose::SitDown, FINITE));
        assert_eq!(intent.posture, Posture::Standing);
        assert_eq!(returned(intent, PERIOD * 2 + FINITE).pose, Pose::Sitting);
        assert_eq!(intent.posture, Posture::Sitting);
        assert!(intent.active.is_none());
    }

    #[test]
    fn popup_noop_and_rejection_leave_restoration_and_routine_terminal_intact() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        let AdmitOutcome::Accepted(id) = intent
            .admit(Command::Sit, ActionOrigin::Routine, host)
            .unwrap()
        else {
            panic!("routine Sit should start")
        };
        returned(&mut intent, PERIOD);
        intent.interrupt("press").unwrap();
        assert!(matches!(
            intent
                .admit(Command::Stand, ActionOrigin::Popup, host)
                .unwrap(),
            AdmitOutcome::NoOp(_)
        ));
        assert!(intent.restoring);
        assert_eq!(
            intent
                .admit(Command::Sit, ActionOrigin::Routine, host)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Busy)
        );
        assert!(matches!(
            intent
                .admit(Command::Pet, ActionOrigin::Popup, host)
                .unwrap(),
            AdmitOutcome::Accepted(_)
        ));
        assert!(!intent.restoring);
        assert_eq!(intent.take_routine_terminal().unwrap().id, id);
        assert!(intent.take_routine_terminal().is_none());
        assert!(!intent.seated_by_routine);
        assert_eq!(intent.pet_terminal(), None);
        intent.interrupt("hide").unwrap();
        let cancelled = intent.pet_terminal().unwrap();
        intent.interrupt("hide").unwrap();
        assert_eq!(intent.pet_terminal(), Some(cancelled));
    }

    #[test]
    fn routine_sitting_survives_unreturned_stand_and_unsafe_physical_reset_stays_busy() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        intent
            .admit(Command::Sit, ActionOrigin::Routine, host)
            .unwrap();
        returned(&mut intent, PERIOD);
        returned(&mut intent, PERIOD + FINITE);
        assert!(!intent.seated_by_routine);
        returned(&mut intent, PERIOD * 2 + FINITE);
        assert!(intent.seated_by_routine);
        assert_eq!(
            intent.take_routine_terminal().unwrap().terminal,
            Terminal::Completed
        );
        intent
            .admit(Command::Stand, ActionOrigin::Routine, host)
            .unwrap();
        intent.interrupt("press").unwrap();
        assert_eq!(
            intent
                .admit(Command::Pet, ActionOrigin::Popup, host)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Unsupported)
        );
        assert!(intent.restoring);
        assert_eq!(
            returned(&mut intent, PERIOD * 3 + FINITE).pose,
            Pose::Sitting
        );
        assert!(intent.seated_by_routine);
        intent.reset_standing("drag").unwrap();
        assert_eq!(
            intent
                .admit(Command::Stand, ActionOrigin::Popup, host)
                .unwrap(),
            AdmitOutcome::Rejected(Rejection::Busy)
        );
        assert!(intent.seated_by_routine);
        assert_eq!(returned(&mut intent, PERIOD * 4 + FINITE).pose, Pose::Idle);
        assert!(!intent.seated_by_routine);
    }

    #[test]
    fn failed_prerequisite_or_interrupted_endpoint_preserves_committed_posture() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        intent
            .admit(Command::Sit, ActionOrigin::Developer, host)
            .unwrap();
        returned(&mut intent, PERIOD);
        returned(&mut intent, FINITE + PERIOD);
        assert_eq!(intent.planned.pose, Pose::Sitting);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        let id = intent.active.as_ref().unwrap().id;
        // Stop is a genuine no-op and must leave the transition active.
        intent
            .admit(Command::Stop, ActionOrigin::Developer, host)
            .unwrap();
        assert_eq!(intent.active.as_ref().unwrap().id, id);
        intent.interrupt("layout").unwrap();
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, FINITE + PERIOD * 2).pose, Pose::Idle);
        assert_eq!(intent.posture, Posture::Standing);

        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        sit(&mut intent, host);
        let walk = Command::Walk(Point::new(15, -40));
        intent.admit(walk, ActionOrigin::Developer, host).unwrap();
        assert_eq!(
            returned(&mut intent, FINITE + PERIOD * 3).pose,
            Pose::StandUp
        );
        assert!(intent.deadline().is_none());
        assert_eq!(
            intent.validate(Command::Turn(Facing::Left), ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        returned(&mut intent, FINITE * 2 + PERIOD * 3);
        assert_eq!(intent.posture, Posture::Sitting);
        intent
            .admit(Command::Stop, ActionOrigin::Developer, host)
            .unwrap();
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(
            returned(&mut intent, FINITE * 2 + PERIOD * 4).pose,
            Pose::Sitting
        );
        assert!(intent.active.is_none());
        assert!(intent.deadline().is_none());
    }

    #[test]
    fn seated_walk_commits_standing_before_returning_walk_and_arming_motion() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        sit(&mut intent, host);
        let zero = Command::Walk(host.origin);
        intent.admit(zero, ActionOrigin::Developer, host).unwrap();
        assert_eq!(intent.posture, Posture::Sitting);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Unsupported)
        );
        intent
            .admit(
                Command::Walk(Point::new(20, -45)),
                ActionOrigin::Developer,
                host,
            )
            .unwrap();
        returned(&mut intent, FINITE + PERIOD * 3);
        returned(&mut intent, FINITE * 2 + PERIOD * 3);
        assert_eq!(intent.posture, Posture::Sitting);
        assert!(intent.deadline().is_none());
        assert_eq!(
            returned(&mut intent, FINITE * 2 + PERIOD * 4).pose,
            Pose::Idle
        );
        assert_eq!(intent.posture, Posture::Standing);
        assert!(intent.deadline().is_none());
        let gait = returned(&mut intent, FINITE * 2 + PERIOD * 5);
        assert_eq!(
            (gait.pose, gait.facing, gait.view),
            (Pose::Walk, Facing::Right, View::Back)
        );
        assert!(intent.deadline().is_some());
    }

    #[test]
    fn retained_sample_and_retry_leave_reaction_pending_until_endpoint_and_idle_return() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        intent
            .admit(Command::Pet, ActionOrigin::Developer, host)
            .unwrap();
        assert_eq!(
            intent.sample(PERIOD, Duration::ZERO).unwrap(),
            Selection::default()
        );
        let attempted = intent.sample(PERIOD, PERIOD).unwrap();
        // No returned receipt for a retry.
        assert_eq!(intent.sample(PERIOD * 2, PERIOD).unwrap(), attempted);
        assert_eq!(returned(&mut intent, PERIOD * 2), attempted);
        assert_eq!(
            intent.validate(Command::Pet, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(
            intent.validate(Command::Poke, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, PERIOD * 2 + FINITE).phase, FINITE);
        assert!(intent.active.is_some());
        assert_eq!(
            intent
                .sample(PERIOD * 2 + FINITE, Duration::ZERO)
                .unwrap()
                .pose,
            Pose::Pet
        );
        assert_eq!(returned(&mut intent, PERIOD * 3 + FINITE).pose, Pose::Idle);
        assert!(intent.active.is_none());
        assert_eq!(
            intent.validate(Command::Poke, ActionOrigin::Developer, host),
            Err(Rejection::Unsupported)
        );
    }

    #[test]
    fn physical_standing_reset_overrides_seated_posture_and_waits_for_pose_and_geometry() {
        let host = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        sit(&mut intent, host);
        intent.reset_standing("ground fall").unwrap();
        intent.interrupt("hidden").unwrap();
        assert_eq!(intent.posture, Posture::Sitting);
        assert_eq!(
            intent.validate(Command::Stop, ActionOrigin::Developer, host),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, FINITE + PERIOD * 4).pose, Pose::Idle);
        assert_eq!(intent.posture, Posture::Standing);
        assert_eq!(
            intent.validate(
                Command::Stop,
                ActionOrigin::Developer,
                Admission {
                    ready: false,
                    ..host
                }
            ),
            Err(Rejection::Busy)
        );
        assert!(intent
            .validate(Command::Pet, ActionOrigin::Developer, host)
            .is_ok());
    }

    #[test]
    fn invalid_retarget_preserves_action_and_valid_retarget_recomputes_leg_from_confirmed_origin() {
        let start = host(Point::new(0, 0));
        let mut intent = Intentional::new(100.0, PERIOD, CAPS);
        intent
            .admit(
                Command::Walk(Point::new(60, -1)),
                ActionOrigin::Developer,
                start,
            )
            .unwrap();
        returned(&mut intent, PERIOD);
        let gait = returned(&mut intent, PERIOD * 2);
        let original_id = intent.active.as_ref().unwrap().id;
        intent
            .admit(
                Command::Walk(Point::new(101, 0)),
                ActionOrigin::Developer,
                start,
            )
            .unwrap();
        assert_eq!(intent.active.as_ref().unwrap().id, original_id);
        let settled = host(Point::new(10, 0));
        intent
            .admit(
                Command::Walk(Point::new(10, -60)),
                ActionOrigin::Developer,
                settled,
            )
            .unwrap();
        assert_ne!(intent.active.as_ref().unwrap().id, original_id);
        assert_eq!(intent.sample(PERIOD * 2, Duration::ZERO).unwrap(), gait);
        assert!(intent.deadline().is_none());
        let retarget = returned(&mut intent, PERIOD * 3);
        assert_eq!(
            (retarget.facing, retarget.view, retarget.phase),
            (Facing::Right, View::Back, gait.phase)
        );
        assert_eq!(intent.walk().unwrap().start, settled.origin);
        intent
            .admit(
                Command::Turn(Facing::Right),
                ActionOrigin::Developer,
                settled,
            )
            .unwrap();
        assert!(!intent.walking());
        assert_eq!(
            intent.validate(Command::Sit, ActionOrigin::Developer, settled),
            Err(Rejection::Busy)
        );
        assert_eq!(returned(&mut intent, PERIOD * 4).pose, Pose::Idle);
        assert!(intent.active.is_none());
    }

    #[test]
    fn heading_uses_wide_leg_differences_and_keeps_vertical_side() {
        let origin = Point::new(-10, -10);
        for (target, ground, expected) in [
            (Point::new(5, -25), false, (Facing::Right, View::Front)),
            (Point::new(5, -26), false, (Facing::Right, View::Back)),
            (Point::new(-10, -40), false, (Facing::Left, View::Back)),
            (Point::new(5, -26), true, (Facing::Right, View::Front)),
            (
                Point::new(i32::MAX, i32::MIN),
                false,
                (Facing::Right, View::Front),
            ),
        ] {
            assert_eq!(heading(origin, target, Facing::Left, ground), expected);
        }
    }

    #[test]
    fn trajectory_accumulates_fractional_progress_and_excludes_confirmation_delay() {
        let now = Instant::now();
        let start = Point::new(-10, -10);
        let target = Point::new(-6, -7);
        let mut walk = Walk::new(start, target, Facing::Right, View::Front);
        walk.eligible_since = Some(now);
        let mut confirmed = start;
        for turn in 1..30 {
            let tick = now + PERIOD * turn;
            if let Some(point) = walk.step(confirmed, tick, PERIOD, 15.0) {
                assert!(point.x >= confirmed.x && point.y >= confirmed.y);
                assert!(point.x <= target.x && point.y <= target.y);
                assert_eq!(
                    walk.step(confirmed, tick + Duration::from_secs(5), PERIOD, 15.0),
                    None
                );
                if point == target {
                    return;
                }
                confirmed = point;
                walk.eligible_since = Some(tick);
            }
        }
        panic!("fractional trajectory did not arrive");
    }

    #[test]
    fn stalled_owner_turn_caps_motion_and_arrives_exactly_on_a_short_leg() {
        let now = Instant::now();
        let start = Point::new(-10, -10);
        let mut walk = Walk::new(start, Point::new(30, 20), Facing::Right, View::Front);
        walk.eligible_since = Some(now);
        assert_eq!(
            walk.step(start, now + PERIOD * 10, PERIOD, 125.0),
            Some(Point::new(-6, -7))
        );
        let target = Point::new(-9, -9);
        let mut short = Walk::new(start, target, Facing::Right, View::Front);
        short.eligible_since = Some(now);
        assert_eq!(short.step(start, now + PERIOD, PERIOD, 125.0), Some(target));
    }

    #[test]
    fn pack_speed_capabilities_and_parser_reject_inconsistent_input() {
        CAPS.validate().unwrap();
        assert_eq!(CAPS.speed(380, 0.5, PERIOD).unwrap(), 95.0);
        for multiplier in [
            0.0,
            -1.0,
            f64::INFINITY,
            f64::NAN,
            f64::MAX,
            f64::from_bits(1),
        ] {
            assert!(CAPS.speed(380, multiplier, PERIOD).is_err());
        }
        assert!(Capabilities {
            pet: Some(Duration::ZERO),
            ..CAPS
        }
        .validate()
        .is_err());
        for invalid in [
            b"walk 1 2147483648".as_slice(),
            b"walk 1",
            b"stop extra",
            b"turn up",
            b"\xff",
            b"",
        ] {
            assert_eq!(Command::parse(invalid), None);
        }
        assert_eq!(
            Command::parse(b"walk -20 0\r"),
            Some(Command::Walk(Point::new(-20, 0)))
        );
        let origin = Point::new(10, 10);
        let intent = Intentional::new(100.0, PERIOD, CAPS);
        let exact = Admission {
            bounds: ValidOriginBounds::new(10, 10, 10, 10),
            ..host(origin)
        };
        assert!(intent
            .validate(Command::Walk(origin), ActionOrigin::Developer, exact)
            .is_ok());
        assert_eq!(
            intent.validate(
                Command::Walk(Point::new(10, 9)),
                ActionOrigin::Developer,
                exact
            ),
            Err(Rejection::InvalidTarget)
        );
    }
}

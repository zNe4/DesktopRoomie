use super::*;
use crate::geometry::ValidOriginBounds;
use crate::intentional::*;
use crate::pet_gesture::{PetStroke, Seek, Stroke};
use crate::reaction::*;
use crate::transition::{Track, MAX_TRANSITION_LEAVES};
use std::time::Duration;

const fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}
pub(crate) const PET: ReactionHandle = ReactionHandle(3);
/// The times of Crown petting v3.
pub(crate) const CROWN: Sustain = Sustain {
    loop_start: ms(1500),
    loop_end: ms(9500),
    exit: Some(ms(9500)),
    blend_ms: Some(300),
    slow_strokes: true,
    away: ms(700),
    still: ms(1500),
    max: None,
    response: None,
};
fn rule(trigger: ReactionTrigger, sustain: Option<Sustain>) -> ReactionRule {
    ReactionRule {
        trigger,
        posture: None,
        ground: None,
        origin: None,
        weight: 1,
        cooldown: ms(0),
        effect: ReactionEffect::Performance(ReactionPerformance {
            handle: PET,
            duration: ms(11_500),
            channels: Default::default(),
            transitions: PerformanceTransitions::default(),
            sustain,
        }),
        region: None,
    }
}
pub(crate) fn table(sustain: Option<Sustain>) -> ReactionTable {
    ReactionTable::new(vec![rule(ReactionTrigger::Pet, sustain)], None, false, 0).unwrap()
}
pub(crate) struct Sim {
    pub intent: Intentional,
    table: ReactionTable,
    pub t: Duration,
    epoch: Instant,
    pub last: Selection,
    pub fps: u32,
}
impl Sim {
    pub fn new(sustain: Option<Sustain>, fps: u32) -> Self {
        Self::with(sustain, fps, Capabilities::IDLE)
    }
    pub fn with(sustain: Option<Sustain>, fps: u32, caps: Capabilities) -> Self {
        let mut caps = Capabilities {
            transitions: true,
            held: vec![crate::held::HeldPerformance {
                handle: crate::held::HeldHandle(0),
                weight: 1,
                pins: [[100, 100]; 2],
                springs: [None; 8],
            }],
            ..caps
        };
        let table = table(sustain);
        table.declare(&mut caps);
        caps.validate().unwrap();
        let mut intent = Intentional::new(None, ms(20), caps, 5).with_transitions(ms(250));
        intent.replay_source(Selection::default()).unwrap();
        Self {
            intent,
            table,
            t: Duration::ZERO,
            epoch: Instant::now(),
            last: Selection::default(),
            fps,
        }
    }
    pub fn pet(&mut self, origin: ActionOrigin, slow: bool) -> AdmitOutcome {
        let table = self.table.clone();
        self.ask(origin, slow, &mut move |t,
                                          c,
                                          s,
                                          f: &dyn Fn(
            ReactionRuleId,
        ) -> bool| {
            Ok(table.resolve(t, c, s, f))
        })
        .unwrap()
    }
    fn ask(
        &mut self,
        origin: ActionOrigin,
        slow: bool,
        resolve: &mut ReactionResolver<'_>,
    ) -> Result<AdmitOutcome, crate::HostError> {
        let host = Admission {
            origin: Point::new(0, 0),
            bounds: ValidOriginBounds::new(-9, 9, -9, 9),
            ground: false,
            paused: false,
            ready: true,
        };
        let now = self.epoch + self.t;
        if slow {
            let region = Default::default();
            (self.intent).admit_stroke(true, region, host, resolve, now)
        } else {
            self.intent
                .admit_at(Command::Pet, origin, host, resolve, now)
        }
    }
    fn frame(&mut self) -> Selection {
        let delta = Duration::from_nanos(1_000_000_000 / u64::from(self.fps));
        self.t += delta;
        let s = self.intent.sample(self.t, delta).unwrap();
        self.intent
            .returned(s, self.t, self.epoch + self.t)
            .unwrap();
        self.last = s;
        s
    }
    pub fn run(&mut self, time: Duration) {
        let end = self.t + time;
        while self.t < end {
            self.frame();
        }
    }
}

#[test]
fn a_loop_repeats_from_its_end_exactly() {
    let track = Track::Loops {
        start: ms(1500),
        end: ms(9500),
    };
    let day = 24 * 3_600_000;
    for (played, shown) in [
        (0, 0),
        (1500, 1500),
        (9499, 9499),
        (9500, 1500),
        (9501, 1501),
        (17_499, 9499),
        (17_500, 1500),
        (day + 1500, 1500),
        (day + 1501, 1501),
    ] {
        assert_eq!(track.at(ms(played)), ms(shown), "{played}");
    }
}

#[test]
fn a_contact_repeats_the_loop_for_as_long_as_it_lasts() {
    for fps in [24, 30, 60, 144] {
        let mut sim = Sim::new(Some(CROWN), fps);
        assert!(matches!(
            sim.pet(ActionOrigin::Stroke, true),
            AdmitOutcome::Accepted(_)
        ));
        assert_eq!(
            (sim.frame().pose, sim.last.phase),
            (Pose::Reaction(PET), ms(0))
        );
        let (start, mut rounds, mut last) = (sim.t, 0, Duration::ZERO);
        while sim.t < start + Duration::from_secs(180) {
            let s = sim.frame();
            let played = (sim.t - start).as_nanos();
            let expected = if played < 9_500_000_000 {
                played
            } else {
                1_500_000_000 + (played - 1_500_000_000) % 8_000_000_000
            };
            assert_eq!(s.phase.as_nanos(), expected);
            rounds += u32::from(s.phase < last);
            last = s.phase;
        }
        assert_eq!(rounds, 22, "{fps}");
    }
}

#[test]
fn she_leaves_from_any_place_and_the_outgoing_loop_keeps_playing() {
    for fps in [30, 60, 144] {
        for at in (20..19_000).step_by(377) {
            let mut sim = Sim::new(Some(CROWN), fps);
            sim.pet(ActionOrigin::Stroke, false);
            sim.frame();
            sim.run(ms(at));
            sim.intent.leave(false).unwrap();
            let mut left = None;
            loop {
                let s = sim.frame();
                if s.pose == Pose::Idle {
                    break;
                }
                left.get_or_insert(sim.t);
                assert!(s.phase >= ms(9500) && s.phase <= ms(11_500));
                if let Some(blend) = s.transition {
                    let from = if blend.stage_count == 1 {
                        blend.base
                    } else {
                        blend.stages[0].unwrap().to
                    };
                    assert!(from.phase < ms(9500), "{from:?}");
                    assert_eq!(
                        blend.stages[usize::from(blend.stage_count) - 1]
                            .unwrap()
                            .duration,
                        ms(300)
                    );
                }
                assert!(sim.t < left.unwrap() + ms(3000));
            }
            let took = sim.t - left.unwrap();
            assert!(
                took >= ms(2000) && took <= ms(2000 + 2 * 1000 / u64::from(fps) + 2),
                "{took:?}"
            );
            assert_eq!(sim.intent.sustained(), None);
        }
    }
}

#[test]
fn strokes_bring_her_back_however_often() {
    let mut sim = Sim::new(Some(CROWN), 60);
    sim.pet(ActionOrigin::Stroke, false);
    sim.frame();
    for k in 0..200u64 {
        sim.run(ms(17 + k * 37 % 700));
        sim.intent.leave(false).unwrap();
        sim.run(ms(17 + k * 61 % 1500));
        assert!(sim.intent.resume().unwrap().is_some());
        let s = sim.frame();
        assert_eq!(s.phase, ms(1500));
        assert!(usize::from(s.transition.unwrap().stage_count) < MAX_TRANSITION_LEAVES);
    }
    sim.intent.leave(false).unwrap();
    sim.run(ms(2700));
    assert_eq!(sim.last.pose, Pose::Idle);
    assert!(!sim.intent.resume().unwrap().is_some());
}

#[test]
fn other_origins_and_undeclared_performances_play_once_exactly_as_before() {
    for origin in [
        ActionOrigin::Popup,
        ActionOrigin::Developer,
        ActionOrigin::Stroke,
    ] {
        let (mut a, mut b) = (
            Sim::new(None, 60),
            Sim::new(
                if origin == ActionOrigin::Stroke {
                    None
                } else {
                    Some(CROWN)
                },
                60,
            ),
        );
        assert_eq!(a.pet(origin, false), b.pet(origin, false));
        for _ in 0..900 {
            assert_eq!(a.frame(), b.frame());
            assert_eq!(a.intent.telling(&a.last), Telling::Everything);
            assert_eq!(b.intent.telling(&b.last), Telling::Everything);
        }
        assert_eq!(a.last.pose, Pose::Idle);
    }
    assert_eq!(
        Sim::new(None, 60).pet(ActionOrigin::Stroke, true),
        AdmitOutcome::Rejected(Rejection::Unsupported)
    );
    let quick = Sustain {
        slow_strokes: false,
        ..CROWN
    };
    assert_eq!(
        Sim::new(Some(quick), 60).pet(ActionOrigin::Stroke, true),
        AdmitOutcome::Rejected(Rejection::Unsupported)
    );
}

#[test]
fn a_backend_cannot_answer_a_slow_stroke_with_anything_else() {
    for sustain in [
        None,
        Some(Sustain {
            slow_strokes: false,
            ..CROWN
        }),
    ] {
        let mut sim = Sim::new(Some(CROWN), 60);
        let wrong = table(sustain);
        let mut resolve =
            move |t, mut c: ReactionContext, s, f: &dyn Fn(ReactionRuleId) -> bool| {
                c.slow_stroke = false;
                Ok(wrong.resolve(t, c, s, f))
            };
        assert!(sim.ask(ActionOrigin::Stroke, true, &mut resolve).is_err());
    }
    for trigger in [ReactionTrigger::Poke, ReactionTrigger::IdleCue] {
        assert!(ReactionTable::new(vec![rule(trigger, Some(CROWN))], None, false, 0).is_err());
    }
    let ok = Capabilities {
        reactions: true,
        stroke_pet: true,
        sustained_pet: true,
        slow_stroke_standing: true,
        ..Capabilities::IDLE
    };
    ok.validate().unwrap();
    for wrong in [
        Capabilities {
            reactions: false,
            ..ok.clone()
        },
        Capabilities {
            stroke_pet: false,
            ..ok.clone()
        },
        Capabilities {
            sustained_pet: false,
            ..ok.clone()
        },
        Capabilities {
            slow_stroke_sitting: true,
            ..ok.clone()
        },
    ] {
        assert!(wrong.validate().is_err());
    }
}

#[test]
fn a_maximum_ends_it_once() {
    for fps in [30, 60, 144] {
        let mut sim = Sim::new(
            Some(Sustain {
                max: Some(ms(12_000)),
                ..CROWN
            }),
            fps,
        );
        sim.pet(ActionOrigin::Stroke, false);
        sim.frame();
        let start = sim.t;
        while matches!(sim.intent.sustained(), Some((_, Hold::Looping))) {
            sim.frame();
        }
        let ran = sim.t - start;
        assert!(ran >= ms(12_000) && ran < ms(12_050), "{ran:?}");
        assert!(matches!(sim.intent.sustained(), Some((_, Hold::Spent))));
        assert!(!sim.intent.resume().unwrap().is_some());
    }
}

#[test]
fn without_an_exit_or_before_a_frame_she_goes_straight_back_and_a_drag_cuts() {
    let mut sim = Sim::new(
        Some(Sustain {
            exit: None,
            ..CROWN
        }),
        60,
    );
    sim.pet(ActionOrigin::Stroke, false);
    sim.frame();
    sim.run(ms(4000));
    sim.intent.leave(false).unwrap();
    let s = sim.frame();
    assert_eq!(
        (s.pose, s.transition.unwrap().stages[0].unwrap().duration),
        (Pose::Idle, ms(250))
    );
    let mut sim = Sim::new(Some(CROWN), 60);
    sim.pet(ActionOrigin::Stroke, false);
    sim.intent.leave(false).unwrap();
    assert_eq!(sim.frame().pose, Pose::Idle);
    for leaving in [false, true] {
        let mut sim = Sim::new(Some(CROWN), 60);
        sim.pet(ActionOrigin::Stroke, false);
        sim.run(ms(3000));
        if leaving {
            sim.intent.leave(false).unwrap();
            sim.frame();
        }
        sim.intent.acquire(crate::held::HeldHandle(0)).unwrap();
        let s = sim.frame();
        assert!(matches!(s.pose, Pose::Held(_)) && s.transition.is_none());
        assert_eq!(sim.intent.sustained(), None);
    }
}

#[test]
fn a_resting_hand_and_a_moving_outline_end_a_contact_in_time() {
    let t = Instant::now();
    let here = Point::new(190, 100);
    // At rest for 1.4 s and then gone: over 1.5 s after the last movement.
    let mut contact = Contact::new(CROWN, 380, here, t);
    contact.away(t + ms(1400));
    assert!(!contact.over(t + ms(1499)) && contact.over(t + ms(1500)));
    // Her outline passes under the hand again and again.
    let mut contact = Contact::new(CROWN, 380, here, t);
    for k in 1..15 {
        contact.away(t + ms(k * 100));
        contact.touch(Point::new(190 + (k % 3) as i32, 100), t + ms(k * 100 + 50));
        assert!(!contact.over(t + ms(k * 100 + 50)));
    }
    assert!(contact.over(t + ms(1500)));
    // Gone while moving.
    let mut contact = Contact::new(CROWN, 380, here, t);
    contact.away(t);
    contact.away(t + ms(500));
    assert!(!contact.over(t + ms(699)) && contact.over(t + ms(700)));
}

const START: Seek = Seek::Start { slow: true };
/// A sideways rub at 125 Hz: only events that change the pixel.
fn rub(
    stroke: &mut PetStroke,
    x: i32,
    amp: f64,
    period: f64,
    from: u32,
    seconds: f64,
    seek: Seek,
) -> Option<(u32, Stroke)> {
    let (epoch, mut last) = (Instant::now(), None);
    for k in 0..(seconds * 125.0) as u32 {
        let t = f64::from(k) * 0.008;
        let p = Point::new(
            x + (amp * (t / period * std::f64::consts::TAU).sin()).round() as i32,
            100,
        );
        if last.replace(p) != Some(p) {
            if let Some((kind, None)) = stroke.motion(
                p,
                None,
                from.wrapping_add(k * 8),
                epoch + ms(u64::from(k) * 8),
                None,
                seek,
            ) {
                return Some((k * 8, kind));
            }
        }
    }
    None
}

#[test]
fn the_slow_rule_shares_every_guard_of_the_fast_one() {
    // Across the wrap of X time.
    let base = u32::MAX - 1000;
    let slow = |seek| {
        let mut s = PetStroke::new(380);
        rub(&mut s, 190, 40.0, 2.5, base, 12.0, seek)
    };
    assert!(slow(START).is_some_and(|(at, kind)| at < 3400 && kind == Stroke::Slow));
    assert_eq!(slow(Seek::Start { slow: false }), None);
    assert_eq!(slow(Seek::Nothing), None);
    assert!(slow(Seek::Resume).unwrap().0 < slow(START).unwrap().0);
    // One pass across her brings nobody back.
    let mut stroke = PetStroke::new(380);
    assert!((0..80).all(|k| stroke
        .motion(
            Point::new(110 + 2 * k, 100),
            None,
            k as u32 * 10,
            Instant::now(),
            None,
            Seek::Resume
        )
        .is_none()));

    let now = Instant::now();
    let turn = |s: &mut PetStroke, x: i32, time: u32, terminal| {
        s.motion(
            Point::new(x, 100),
            None,
            time,
            now + ms(time.into()),
            terminal,
            START,
        )
        .map(|(stroke, _)| stroke)
    };
    // One turn, then something breaks it, then the second turn.
    for (broken, name) in [
        (false, "nothing"),
        (true, "outside"),
        (true, "jump"),
        (true, "backwards"),
        (true, "rest"),
        (true, "resting Pet"),
    ] {
        let mut s = PetStroke::new(380);
        for (k, x) in [150, 200, 250, 200].into_iter().enumerate() {
            assert!(turn(&mut s, x, 1000 + 300 * k as u32, None).is_none());
        }
        let mut at = 2200;
        let mut terminal = None;
        match name {
            "outside" => {
                s.leave(2000);
                at = 1900 + 260;
            }
            "jump" => {
                s.leave(1950);
                assert!(turn(&mut s, 500, 1960, None).is_none());
            }
            "backwards" => {
                assert!(turn(&mut s, 200, 900, None).is_none());
            }
            "rest" => at = 1900 + 810,
            "resting Pet" => terminal = Some(now + ms(1000)),
            _ => {}
        }
        let mut found = turn(&mut s, 150, at, terminal);
        found = found.or(turn(&mut s, 200, at + 200, terminal));
        assert_eq!(found.is_some(), !broken, "{name}");
        if name == "nothing" {
            assert_eq!(
                (found, s.recognized()),
                (Some(Stroke::Slow), Some(Stroke::Slow))
            );
            assert!(s.fresh_root().is_some());
            assert!(
                turn(&mut s, 150, at + 400, None).is_none(),
                "recognized once"
            );
            s.rejected(now + ms(3000));
            for (k, x) in [150, 200, 250, 200, 150].into_iter().enumerate() {
                assert!(
                    turn(&mut s, x, 3010 + 100 * k as u32, None).is_none(),
                    "rests after a refusal"
                );
            }
        }
    }
    // Nothing is remembered once a stroke can no longer go on.
    let mut s = PetStroke::new(380);
    turn(&mut s, 150, 1000, None);
    s.expire(now + ms(1800));
    assert!(s.remembers());
    s.expire(now + ms(1801));
    assert!(!s.remembers());
}

#[test]
fn a_declaration_decides_what_may_be_sustained() {
    // The rule says so, the capabilities do not: refused before she moves.
    let mut sim = Sim::new(None, 60);
    let other = table(Some(CROWN));
    let mut resolve =
        move |t, c, s, f: &dyn Fn(ReactionRuleId) -> bool| Ok(other.resolve(t, c, s, f));
    assert!(sim.ask(ActionOrigin::Stroke, false, &mut resolve).is_err());
    assert_eq!(sim.frame().pose, Pose::Idle);
    for (sustain, declared) in [
        (None, [false; 2]),
        (Some(CROWN), [true; 2]),
        (
            Some(Sustain {
                slow_strokes: false,
                ..CROWN
            }),
            [true, false],
        ),
    ] {
        let mut caps = Capabilities::IDLE;
        table(sustain).declare(&mut caps);
        assert_eq!([caps.sustained_pet, caps.slow_stroke_standing], declared);
        assert!(caps.stroke_pet && !caps.slow_stroke_sitting);
    }
    // Limits of the declaration itself.
    for wrong in [
        Sustain {
            loop_end: ms(1500),
            ..CROWN
        },
        Sustain {
            loop_end: ms(1599),
            ..CROWN
        },
        Sustain {
            loop_end: ms(11_501),
            ..CROWN
        },
        Sustain {
            exit: Some(ms(1499)),
            ..CROWN
        },
        Sustain {
            exit: Some(ms(11_500)),
            ..CROWN
        },
        Sustain {
            blend_ms: Some(501),
            ..CROWN
        },
        Sustain {
            away: ms(99),
            ..CROWN
        },
        Sustain {
            away: ms(1501),
            ..CROWN
        },
        Sustain {
            still: ms(600_001),
            ..CROWN
        },
        Sustain {
            max: Some(ms(999)),
            ..CROWN
        },
    ] {
        assert!(!wrong.valid(ms(11_500)), "{wrong:?}");
    }
    assert!(CROWN.valid(ms(11_500)));
}

#[test]
fn each_contact_has_the_whole_maximum() {
    let limit = Sustain {
        max: Some(ms(12_000)),
        ..CROWN
    };
    let mut sim = Sim::new(Some(limit), 60);
    sim.pet(ActionOrigin::Stroke, false);
    sim.run(ms(11_000));
    sim.intent.leave(false).unwrap();
    sim.run(ms(500));
    assert_eq!(sim.intent.resume().unwrap(), Some(limit));
    sim.frame();
    sim.run(ms(11_900));
    assert!(matches!(sim.intent.sustained(), Some((_, Hold::Looping))));
    sim.run(ms(200));
    assert!(matches!(sim.intent.sustained(), Some((_, Hold::Spent))));
}

#[test]
fn an_older_frame_of_the_loop_keeps_repeating_it() {
    let mut sim = Sim::new(Some(CROWN), 60);
    sim.pet(ActionOrigin::Stroke, false);
    sim.frame();
    sim.run(ms(9300));
    // Sampled before the hand was gone and shown after it.
    let old = sim.intent.sample(sim.t + ms(16), ms(16)).unwrap();
    sim.intent.leave(false).unwrap();
    sim.t += ms(16);
    sim.intent.returned(old, sim.t, sim.epoch + sim.t).unwrap();
    for _ in 0..17 {
        let blend = sim.frame().transition.unwrap();
        assert!(blend.base.phase < ms(9500), "{:?}", blend.base);
    }
}

#[test]
fn the_log_leaves_out_what_the_hand_did() {
    let mut sim = Sim::new(Some(CROWN), 60);
    let mut told = vec![];
    let mut see = |sim: &mut Sim, time| {
        let end = sim.t + ms(time);
        while sim.t < end {
            let telling = {
                let shown = sim.frame();
                sim.intent.telling(&shown)
            };
            if told.last() != Some(&telling) {
                told.push(telling);
            }
        }
    };
    see(&mut sim, 100);
    sim.pet(ActionOrigin::Stroke, false);
    see(&mut sim, 5000);
    for _ in 0..3 {
        sim.intent.leave(false).unwrap();
        see(&mut sim, 500);
        sim.intent.resume().unwrap();
        see(&mut sim, 500);
    }
    sim.intent.leave(false).unwrap();
    see(&mut sim, 5000);
    assert_eq!(sim.last.pose, Pose::Idle);
    sim.pet(ActionOrigin::Popup, false);
    see(&mut sim, 13_000);
    use Telling::*;
    assert_eq!(told, [Everything, Begins, Nothing, Brief]);
}

#[test]
fn the_replay_runs_the_same_petting_without_a_desktop() {
    let table = table(Some(CROWN));
    let mut caps = Capabilities {
        transitions: true,
        ..Capabilities::IDLE
    };
    let new =
        |caps: &Capabilities| PettingReplay::new(caps.clone(), Selection::default(), 380, ms(250));
    assert!(new(&caps).is_err(), "nothing to keep going");
    table.declare(&mut caps);
    let resolve = |t, c, s, f: &dyn Fn(ReactionRuleId) -> bool| Ok(table.resolve(t, c, s, f));
    let mut replay = new(&caps).unwrap();
    let mut time = Duration::ZERO;
    let mut run = |replay: &mut PettingReplay, seconds: f64, hand: bool| {
        let (from, mut started) = (time, false);
        let mut seen = vec![];
        while time < from + Duration::from_secs_f64(seconds) {
            time += ms(8);
            if hand {
                let turn = (time - from).as_secs_f64() / 2.5 * std::f64::consts::TAU;
                let x = 190 + (40.0 * turn.sin()).round() as i32;
                started |= replay.hand(Some([x, 100]), time, &resolve).unwrap();
            }
            let shown = replay.frame(time).unwrap();
            if seen.last() != Some(&replay.phase()) {
                seen.push(replay.phase());
            }
            assert!(replay.phase() == "none" || shown.pose == Pose::Reaction(PET));
        }
        (started, seen)
    };
    assert_eq!(run(&mut replay, 60.0, true), (true, vec!["none", "held"]));
    assert_eq!(
        run(&mut replay, 6.0, false),
        (false, vec!["held", "leaving", "none"])
    );
    // From the menu it plays once, and a hand changes nothing.
    assert!(replay.menu(ms(66_100), &resolve).unwrap());
    let (_, seen) = run(&mut replay, 11.0, true);
    assert_eq!(seen, ["none"]);
}

/// The question goes through the same strokes as at runtime, so a sheet finds
/// the middle that she would.
#[test]
fn the_replay_asks_where_once_for_each_new_interaction() {
    use crate::direct::{RegionHandle, RegionSet, ReplayHand, TouchRegion};
    let by = |region: u8, handle, sustain| {
        let ReactionEffect::Performance(play) = rule(ReactionTrigger::Pet, sustain).effect else {
            unreachable!()
        };
        ReactionRule {
            region: Some(RegionSet {
                named: 1 << region,
                elsewhere: false,
            }),
            effect: ReactionEffect::Performance(ReactionPerformance {
                handle: ReactionHandle(handle),
                duration: ms(if sustain.is_some() { 11_500 } else { 900 }),
                ..play
            }),
            ..rule(ReactionTrigger::Pet, sustain)
        }
    };
    for sustain in [Some(CROWN), None] {
        let rules = vec![by(0, 1, sustain), by(1, 2, sustain)];
        let table = ReactionTable::new(rules, None, false, 2).unwrap();
        let mut caps = Capabilities {
            transitions: true,
            ..Capabilities::IDLE
        };
        table.declare(&mut caps);
        let mut replay = PettingReplay::new(caps, Selection::default(), 380, ms(250)).unwrap();
        let resolve = |t, c, s, f: &dyn Fn(ReactionRuleId) -> bool| Ok(table.resolve(t, c, s, f));
        let asked = std::cell::RefCell::new(vec![]);
        let place = |at: [i32; 2]| {
            asked.borrow_mut().push(at);
            TouchRegion::Region(RegionHandle(u8::from(at[0] >= 200)))
        };
        let mut time = Duration::ZERO;
        // The window goes along under the hand, 60 px a second.
        let mut run = |middle: Option<f64>, milliseconds: u64| {
            let end = time + ms(milliseconds);
            let mut seen = vec![];
            while time < end {
                time += ms(8);
                if let Some(middle) = middle {
                    let turn = time.as_secs_f64() / 0.5 * std::f64::consts::TAU;
                    let x = (middle + 27.0 * turn.sin()).round() as i32;
                    let moved = (time.as_millis() * 60 / 1000) as i32;
                    let hand = ReplayHand {
                        desktop: [x + moved, 100],
                        window: [x, 100],
                    };
                    (replay.hand_by_place(Some(hand), time, &resolve, &place)).unwrap();
                }
                if let Pose::Reaction(handle) = replay.frame(time).unwrap().pose {
                    if seen.last() != Some(&handle.0) {
                        seen.push(handle.0);
                    }
                }
            }
            seen
        };
        assert_eq!(run(Some(100.0), 1100), [1]);
        // Over the other region nothing changes, and nobody asks.
        assert_eq!(
            run(Some(300.0), if sustain.is_some() { 4000 } else { 200 }),
            [1]
        );
        assert_eq!(asked.borrow().len(), 1);
        run(None, 9000);
        assert_eq!(run(Some(300.0), 1100), [2]);
        for (at, middle) in asked.borrow().iter().zip([100, 300]) {
            assert!((at[0] - middle).abs() <= 3 && at[1] == 100, "{at:?}");
        }
        assert_eq!(asked.borrow().len(), 2);
    }
}

#[path = "touch_tests.rs"]
pub(crate) mod touch_tests;

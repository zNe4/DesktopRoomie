//! Her answer to a hand, frame by frame. Synthetic hands and clocks only.
use super::*;
use crate::attention::*;
use crate::geometry::{Canvas, Size};
use crate::touch::*;
use std::f64::consts::{FRAC_1_SQRT_2, TAU};

pub(crate) const RESPONSE: TouchResponse = TouchResponse {
    origin: [500_000, 160_000],
    reach: 250_000,
    speed: 700_000,
    fade_in_ms: 400,
    fade_out_ms: 500,
    place_smooth_ms: 120,
    motion_smooth_ms: 120,
    dynamics: [None; TOUCH_DYNAMICS],
};
/// Loose and stiff, with and without a lag, of both inputs. The last one is the
/// first again.
const EXTREMES: [(u16, u16, u16); 7] = [
    (500, 250, 0),
    (500, 1000, 300),
    (2000, 500, 80),
    (6000, 250, 0),
    (6000, 250, 300),
    (6000, 1000, 0),
    (500, 250, 0),
];
/// [`EXTREMES`] of the movement, then of the place. Two slots stay undeclared.
fn with_followers() -> TouchResponse {
    TouchResponse {
        place_smooth_ms: 40,
        motion_smooth_ms: 40,
        dynamics: std::array::from_fn(|k| {
            let (millihertz, damping, lag_ms) = *EXTREMES.get(k % 8)?;
            Some(TouchDynamics {
                input: if k < 8 {
                    TouchInput::Motion
                } else {
                    TouchInput::Place
                },
                millihertz,
                damping,
                lag_ms,
            })
        }),
        ..RESPONSE
    }
}
const FULL: u32 = TOUCH_UNIT;
const CANVAS: Canvas = Canvas {
    origin: Point::new(100, 100),
    size: Size::new(360, 360),
};
/// On her, to the right of the origin and above it.
const ON: Hand = Hand::At(Point::new(330, 150));

fn answering(sustain: Sustain) -> Sustain {
    Sustain {
        response: Some(RESPONSE),
        ..sustain
    }
}

fn length(v: [i32; 2]) -> f64 {
    let [x, y] = v.map(|v| f64::from(v) / 1e6);
    x.hypot(y)
}

/// A petted character with a hand that the test moves by itself.
struct Stage {
    sim: Sim,
    hand: Hand,
    strengths: Vec<u32>,
    last: Option<TouchSample>,
    /// Frames in which a fifth pose dropped the oldest one of the blend. The pose
    /// itself steps there, and her answer with it.
    dropped: Vec<usize>,
    shown: Selection,
}

impl Stage {
    fn new(sustain: Sustain, fps: u32) -> Self {
        Self {
            sim: Sim::new(Some(answering(sustain)), fps),
            hand: Hand::Gone,
            strengths: Vec::new(),
            last: None,
            dropped: Vec::new(),
            shown: Selection::default(),
        }
    }
    /// Petted at the strongest answer.
    fn ready() -> Self {
        let mut s = Self::new(CROWN, 60);
        s.sim.pet(ActionOrigin::Stroke, false);
        s.hand = ON;
        s.run(ms(2000));
        assert_eq!(s.last.unwrap().strength, FULL);
        s
    }
    fn frame(&mut self) -> Selection {
        let delta = Duration::from_nanos(1_000_000_000 / u64::from(self.sim.fps));
        self.sim.t += delta;
        let (t, now) = (self.sim.t, self.sim.epoch + self.sim.t);
        let intent = &mut self.sim.intent;
        let s = intent.sample(t, delta).unwrap();
        // An attempt that never returns leaves no trace.
        let other = Hand::At(Point::new(9, 9));
        intent.touched(s, t, delta, other, CANVAS).unwrap();
        let s = intent.touched(s, t, delta, self.hand, CANVAS).unwrap();
        intent.returned(s, t, now).unwrap();
        if let Some(touch) = s.touch {
            assert!((1..=FULL).contains(&touch.strength));
            assert!(length(touch.place) <= 1.0 && length(touch.motion) <= 1.0);
            assert!(touch.dynamics.iter().all(|v| length(*v) <= 1.0));
            assert_eq!(touch.handle, PET);
            assert!(pets(&s));
        }
        let full = |s: Selection| s.transition.is_some_and(|b| b.stage_count == 3);
        if s.id != self.shown.id && full(s) && full(self.shown) {
            self.dropped.push(self.strengths.len());
        }
        (self.last, self.shown) = (s.touch, s);
        self.strengths.push(s.touch.map_or(0, |t| t.strength));
        s
    }
    fn run(&mut self, time: Duration) {
        for _ in 0..(time.as_secs_f64() * f64::from(self.sim.fps)).round() as u32 {
            self.frame();
        }
    }
    /// The largest step between two frames of the same or a growing blend.
    fn steepest(&self) -> f64 {
        let steps = self.strengths.windows(2).enumerate();
        let steps = steps.filter(|(k, _)| !self.dropped.contains(&(k + 1)));
        f64::from(steps.map(|(_, w)| w[1].abs_diff(w[0])).max().unwrap()) / 1e6
    }
}

/// Whether the pose or its blend shows a reaction.
fn pets(s: &Selection) -> bool {
    let pet = |pose| matches!(pose, Pose::Reaction(_));
    pet(s.pose)
        || s.transition.is_some_and(|blend| {
            pet(blend.base.pose) || (blend.stages.iter().flatten()).any(|stage| pet(stage.to.pose))
        })
}

/// The most that a strength may change in one frame, `C1` §3.
fn bound(fps: u32, fade: f64, blend: f64) -> f64 {
    1.5 / f64::from(fps) * (1.0 / fade + 1.0 / blend) + 2e-6
}

#[test]
fn the_answer_never_jumps_whatever_ends_the_contact() {
    let exits = [
        ("no exit", None),
        ("short exit", Some(ms(11_300))),
        ("exit", Some(ms(9500))),
    ];
    for fps in [24, 60, 144, 240] {
        for ending in ["leaves", "interrupted", "returns", "returns twice"] {
            for (name, exit) in exits {
                for at in [100, 390, 1500, 3000] {
                    let mut s = Stage::new(Sustain { exit, ..CROWN }, fps);
                    s.sim.pet(ActionOrigin::Stroke, false);
                    s.hand = ON;
                    s.run(ms(at));
                    let returns = match ending {
                        "returns" => 1,
                        "returns twice" => 2,
                        _ => 0,
                    };
                    for _ in 0..returns {
                        s.hand = Hand::Gone;
                        s.sim.intent.leave(false).unwrap();
                        s.run(ms(60));
                        if s.sim.intent.resume().unwrap().is_some() {
                            s.hand = ON;
                            s.run(ms(100));
                        }
                    }
                    if ending == "returns" && s.hand == ON {
                        s.run(ms(1000));
                        assert_eq!(s.strengths.last(), Some(&FULL));
                    }
                    s.hand = Hand::Gone;
                    if ending == "interrupted" {
                        s.sim.intent.interrupt("layer changed").unwrap();
                    } else {
                        s.sim.intent.leave(false).unwrap();
                    }
                    s.run(ms(3500));
                    assert_eq!(s.strengths.last(), Some(&0));
                    // Only a hand that is lost and back twice within the first
                    // blend drops a pose of another share.
                    if ending != "returns twice" || at >= 250 {
                        s.dropped.clear();
                    }
                    let (steepest, bound) = (s.steepest(), bound(fps, 0.4, 0.25));
                    assert!(
                        steepest <= bound,
                        "{ending} {name} {fps} {at}: {steepest} > {bound}"
                    );
                }
            }
        }
    }
}

#[test]
fn cuts_and_every_loss_of_the_hand_forget_it() {
    let retained = |s: &Stage| {
        let again = s.sim.intent.sample(s.sim.t, Duration::ZERO).unwrap();
        assert!(again.touch.is_none(), "a repeated frame carries none");
    };
    // At once, and without a trace in the next frame.
    for ending in ["held", "reset", "hidden", "closed"] {
        let mut s = Stage::ready();
        retained(&s);
        assert_eq!(s.sim.intent.touch.remembers(), [true; 2]);
        let intent = &mut s.sim.intent;
        match ending {
            "held" => drop(intent.acquire(crate::held::HeldHandle(0)).unwrap()),
            "reset" => intent.reset_standing("drag").unwrap(),
            "hidden" => intent.reset_touch(),
            _ => intent.close(false),
        }
        assert_eq!(intent.touch.remembers(), [false; 2], "{ending}");
        s.hand = Hand::Gone;
        assert!(s.frame().touch.is_none(), "{ending}");
    }
    // The position at once, and what is left within the declared fade.
    for ending in ["interrupted", "left", "spent"] {
        let mut s = Stage::ready();
        let intent = &mut s.sim.intent;
        match ending {
            "interrupted" => intent.interrupt("layer changed").unwrap(),
            _ => intent.leave(ending == "spent").unwrap(),
        }
        assert_eq!(intent.touch.remembers(), [true, false], "{ending}");
        // A hand that stays cannot keep it up.
        s.run(ms(520));
        assert_eq!(s.sim.intent.touch.remembers(), [false; 2], "{ending}");
        assert_eq!(s.last, None);
    }
    let mut s = Stage::ready();
    let shown = format!("{:?}", s.frame()).to_lowercase();
    assert!(!shown.contains("touch") && !shown.contains("redacted"));
    let touch = format!("{:?}", s.last.unwrap());
    assert_eq!(touch, "TouchSample(<redacted>)");
}

#[test]
fn a_menu_pet_and_a_pet_without_a_response_have_no_answer() {
    let mut s = Stage::new(CROWN, 60);
    s.sim.pet(ActionOrigin::Popup, false);
    s.hand = ON;
    s.run(ms(12_000));
    assert!(s.strengths.iter().all(|strength| *strength == 0));
    let mut sim = Sim::new(Some(CROWN), 60);
    sim.pet(ActionOrigin::Stroke, false);
    for _ in 0..300 {
        let s = sim.frame();
        let t = sim.t;
        assert_eq!(sim.intent.touched(s, t, ms(16), ON, CANVAS).unwrap(), s);
    }
    // Without a response nothing asks where the hand is, so it is not kept.
    let now = Instant::now();
    for (sustain, kept) in [(CROWN, false), (answering(CROWN), true)] {
        let root = Point::new(330, 150);
        let mut contact = Contact::new(sustain, 360, root, now);
        assert!(contact.at.is_some() == kept);
        contact.touch(root, now);
        assert!(contact.at.is_some() == kept);
    }
}

#[test]
fn a_hand_briefly_off_her_holds_the_place_and_stops_moving() {
    let mut s = Stage::ready();
    s.hand = Hand::At(Point::new(300, 150));
    s.frame();
    let moving = s.last.unwrap();
    assert!(moving.motion[0] > 0, "left on the screen is forward");
    s.hand = Hand::Away;
    s.run(ms(650));
    let away = s.last.unwrap();
    assert_eq!((away.place, away.strength), (moving.place, FULL));
    assert!(length(away.motion) < 0.01);
    // Back at another place: she turns to it smoothly, and it is no movement.
    s.hand = Hand::At(Point::new(150, 300));
    s.frame();
    let back = s.last.unwrap();
    let step = length([0, 1].map(|k| back.place[k] - away.place[k]));
    assert!((0.05..0.25).contains(&step), "{step}");
    assert!(length(back.motion) < 0.01);
}

#[test]
fn one_wild_event_moves_her_no_further_than_the_unit_disk() {
    let mut s = Stage::ready();
    for corner in [i32::MIN, i32::MAX, i32::MIN] {
        s.hand = Hand::At(Point::new(corner, corner));
        s.frame();
    }
    assert!(length(s.last.unwrap().motion) > 0.9);
    // It is also forgotten as soon as any other movement.
    for _ in 0..80 {
        s.frame();
    }
    assert!(length(s.last.unwrap().motion) < 0.01);
}

#[test]
fn a_response_outside_its_limits_is_refused() {
    let valid = |change: &dyn Fn(&mut TouchResponse)| {
        let mut response = RESPONSE;
        change(&mut response);
        answering(CROWN).valid(ms(11_500)) && {
            let sustain = Sustain {
                response: Some(response),
                ..CROWN
            };
            sustain.valid(ms(11_500))
        }
    };
    let follower = |millihertz, damping, lag_ms| {
        Some(TouchDynamics {
            input: TouchInput::Place,
            millihertz,
            damping,
            lag_ms,
        })
    };
    assert!(valid(&|_| ()));
    assert!(valid(&|r| *r = with_followers()));
    for change in [
        &(|r: &mut TouchResponse| r.origin[0] = 0) as &dyn Fn(&mut TouchResponse),
        &|r| r.origin[1] = 1_000_000,
        &|r| r.reach = 49_999,
        &|r| r.reach = 2_000_001,
        &|r| r.speed = 99_999,
        &|r| r.speed = 10_000_001,
        &|r| r.fade_in_ms = 49,
        &|r| r.fade_out_ms = 3001,
        &|r| r.place_smooth_ms = 19,
        &|r| r.motion_smooth_ms = 2001,
        &|r| r.dynamics[15] = follower(499, 500, 0),
        &|r| r.dynamics[0] = follower(6001, 500, 0),
        &|r| r.dynamics[0] = follower(2000, 249, 0),
        &|r| r.dynamics[0] = follower(2000, 1001, 0),
        &|r| r.dynamics[0] = follower(2000, 500, 301),
    ] {
        assert!(!valid(change));
    }
}

#[test]
fn place_uses_the_projection_of_attention() {
    // On a canvas that is not square both axes count in the shorter side. The
    // origin lies off the middle and changes side when she turns.
    let mut response = RESPONSE;
    response.origin[0] = 400_000;
    for (size, at, expect) in [
        (Size::new(400, 200), Point::new(350, 132), [-1.0, 0.0]),
        (Size::new(400, 200), Point::new(300, 82), [0.0, 1.0]),
        (Size::new(200, 400), Point::new(250, 164), [-1.0, 0.0]),
        (Size::new(200, 400), Point::new(200, 214), [0.0, -1.0]),
    ] {
        for facing in [Facing::Left, Facing::Right] {
            let selection = Selection {
                pose: Pose::Reaction(PET),
                facing,
                ..Default::default()
            };
            let tenth = size.width as i32 / 10;
            let turned = if facing == Facing::Left {
                -tenth
            } else {
                tenth
            };
            let stroked = Stroked {
                handle: PET,
                response,
                hand: Hand::At(at + (turned, 0)),
            };
            let canvas = Canvas {
                origin: Point::new(100, 100),
                size,
            };
            let times = [ms(16), ms(16)];
            let sample = Touch::default().stage(Some(stroked), &selection, false, canvas, times);
            let sample = sample.unwrap().unwrap();
            // 50 px is a quarter of the edge, which is `reach`: 71 %.
            let side = if facing == Facing::Left { 1.0 } else { -1.0 };
            let want = [side * expect[0], expect[1]].map(|v| v * FRAC_1_SQRT_2);
            for (is, want) in sample.place.into_iter().zip(want) {
                assert!((f64::from(is) / 1e6 - want).abs() < 1e-4, "{size:?} {want}");
            }
            assert_eq!(sample.motion, [0, 0]);
        }
    }
}

/// A turn during a Pet: nothing of the other side may be left.
#[test]
fn a_cut_begins_the_answer_anew() {
    let mut touch = Touch::default();
    let mut selection = Selection {
        pose: Pose::Reaction(PET),
        ..Default::default()
    };
    let mut time = Duration::ZERO;
    let mut frame = |facing, cut| {
        selection.facing = facing;
        time += ms(16);
        let stroked = Stroked {
            handle: PET,
            response: RESPONSE,
            hand: Hand::At(CANVAS.origin + (90, 60)),
        };
        let sample = touch.stage(Some(stroked), &selection, cut, CANVAS, [time, ms(16)]);
        touch.commit(time);
        (sample.unwrap(), touch.remembers())
    };
    let first = frame(Facing::Left, false).0.unwrap();
    let before = (0..200).map(|_| frame(Facing::Left, false).0.unwrap());
    let before = before.last().unwrap();
    assert!(before.strength > 100 * first.strength);
    assert_eq!(frame(Facing::Right, true), (None, [false, false]));
    let after = frame(Facing::Right, false).0.unwrap();
    assert_eq!(after.strength, first.strength);
    assert_eq!(after.place[0].signum(), -before.place[0].signum());
}

/// A hand that rubs sideways, seen as whole pixels by a pointer of `hz`, against
/// one of 1 kHz whose every event is drawn.
#[test]
fn place_and_movement_do_not_depend_on_the_pointer_or_the_frame_rate() {
    const AMPLITUDE: f64 = 60.0;
    // Mean and peak of the movement and of the place over two whole strokes.
    let measure = |period: f64, fps: u32, hz: f64| -> [f64; 4] {
        let mut s = Stage::new(CROWN, fps);
        s.sim.pet(ActionOrigin::Stroke, false);
        let from = s.sim.t.as_secs_f64();
        let (mut sums, mut tops, mut frames) = ([0.0; 2], [0.0_f64; 2], 0);
        let count = (period * 2.0 * f64::from(fps)).round() as u32;
        while frames < count {
            let t = s.sim.t.as_secs_f64() + 1.0 / f64::from(fps) - from;
            let seen = (t * hz).floor() / hz;
            let x = 280.0 + AMPLITUDE * (seen / period * TAU).sin();
            s.hand = Hand::At(Point::new(x.round() as i32, 158));
            s.frame();
            if t > 3.0 {
                let touch = s.last.unwrap();
                for (k, v) in [touch.motion, touch.place].into_iter().enumerate() {
                    sums[k] += length(v);
                    tops[k] = tops[k].max(length(v));
                }
                frames += 1;
            }
        }
        let [motion, place] = sums.map(|sum| sum / f64::from(frames));
        [motion, tops[0], place, tops[1]]
    };
    let mut worst = [0.0_f64; 4];
    for period in [1.0, 2.5] {
        let ideal = measure(period, 1000, 1000.0);
        for fps in [24, 60, 144, 240] {
            for hz in [60.0, 125.0, 1000.0] {
                let seen = measure(period, fps, hz);
                for k in 0..4 {
                    worst[k] = worst[k].max((seen[k] / ideal[k] - 1.0).abs());
                }
            }
        }
    }
    println!("TOUCH worst error of mean and peak movement, mean and peak place: {worst:.4?}");
    assert!(worst[0] <= 0.03 && worst[1] <= 0.05, "{worst:?}");
    assert!(worst[2] <= 0.03 && worst[3] <= 0.05, "{worst:?}");
}

#[test]
fn attention_hands_over_to_the_hand_and_back() {
    let caps = Capabilities {
        attention: Some(AttentionCapabilities {
            engage_radius_edges: 2.5,
            disengage_radius_edges: 3.0,
            response_radius_edges: 0.8,
            engage_delay_ms: 0,
            engage_fade_ms: 300,
            disengage_fade_ms: 600,
            still_timeout_ms: 2500,
            motion_threshold_edges: 0.02,
            fatigue: None,
            eyes: None,
            head: Some(AttentionChannelConfig {
                intensity: ATTENTION_UNIT,
                smooth_ms: 100,
            }),
            poses: AttentionPoses {
                idle: Some(PoseAttention {
                    origin: [500_000; 2],
                    eyes_scale: 0,
                    head_scale: ATTENTION_UNIT,
                }),
                sitting: None,
            },
        }),
        ..Capabilities::IDLE
    };
    for fps in [24, 60, 144] {
        let mut s = Sim::with(Some(answering(CROWN)), fps, caps.clone());
        let (mut both, mut asked, mut frames, mut last) = (0, 0, 0, [0_u32; 2]);
        let mut run = |s: &mut Sim, hand: Hand, time: f64| {
            for _ in 0..(time * f64::from(fps)) as u32 {
                let delta = Duration::from_nanos(1_000_000_000 / u64::from(fps));
                s.t += delta;
                frames += 1;
                let senses = s.intent.senses_cursor();
                let shown = s.intent.sample(s.t, delta).unwrap();
                assert!(!(senses && pets(&shown)), "no query in a Pet or its blends");
                asked += u32::from(senses);
                let cursor = Point::new(280 + 20 * (frames % 2), 150);
                let scene = Scene {
                    origin: CANVAS.origin,
                    size: CANVAS.size,
                    gate: Gate::Open,
                    cursor: senses.then_some(CursorSample::Available(cursor)),
                };
                let shown = s.intent.attend(shown, s.t, delta, &scene).unwrap();
                let shown = (s.intent.touched(shown, s.t, delta, hand, CANVAS)).unwrap();
                s.intent.returned(shown, s.t, s.epoch + s.t).unwrap();
                let now = [
                    shown.attention.map_or(0, |a| a.head.ownership),
                    shown.touch.map_or(0, |t| t.strength),
                ];
                // Each is rounded to a millionth.
                assert!(now[0] + now[1] <= FULL + 1, "{now:?}");
                both += u32::from(now[0] > 0 && now[1] > 0);
                for k in 0..2 {
                    let step = f64::from(now[k].abs_diff(last[k])) / 1e6;
                    assert!(
                        step <= bound(fps, 0.3, 0.25),
                        "{fps} fps: {last:?} to {now:?}"
                    );
                }
                last = now;
            }
            last
        };
        assert_eq!(run(&mut s, Hand::Gone, 2.0), [FULL, 0]);
        for _ in 0..3 {
            let pet = s.pet(ActionOrigin::Stroke, true);
            assert!(matches!(pet, AdmitOutcome::Accepted(_)));
            assert_eq!(run(&mut s, ON, 3.0), [0, FULL]);
            s.intent.leave(false).unwrap();
            assert_eq!(run(&mut s, Hand::Gone, 4.0), [FULL, 0]);
        }
        assert!(asked > 0 && both > 0, "{asked} {both}");
    }
}

#[test]
fn the_replay_shows_the_same_answer_as_the_runtime() {
    let table = table(Some(answering(CROWN)));
    let mut caps = Capabilities {
        transitions: true,
        ..Capabilities::IDLE
    };
    table.declare(&mut caps);
    let resolve = |trigger, ctx, seed, cooling: &dyn Fn(ReactionRuleId) -> bool| {
        Ok(table.resolve(trigger, ctx, seed, cooling))
    };
    let mut replay = PettingReplay::new(caps, Selection::default(), 360, ms(250)).unwrap();
    let mut peak = [0.0_f64; 2];
    for k in 0..=1500_u64 {
        let time = ms(k * 8);
        // Six seconds of rubbing, then it leaves her.
        if k <= 750 {
            let x = 180.0 + 60.0 * (time.as_secs_f64() / 1.0 * TAU).sin();
            replay
                .hand(Some([x.round() as i32, 58]), time, &resolve)
                .unwrap();
        } else if k == 751 {
            replay.hand(None, time, &resolve).unwrap();
        }
        if k % 2 == 0 {
            let touch = replay.frame(time).unwrap().touch;
            if k == 750 {
                assert_eq!(touch.unwrap().strength, FULL);
            }
            if let Some(touch) = touch {
                peak = [
                    peak[0].max(length(touch.place)),
                    peak[1].max(length(touch.motion)),
                ];
            }
            if k == 1500 {
                assert!(touch.is_none());
            }
        }
    }
    assert!(peak[0] > 0.4 && peak[1] > 0.5, "{peak:?}");
}

/// One contact without a character around it.
struct Alone {
    touch: Touch,
    selection: Selection,
    response: TouchResponse,
    time: Duration,
}

impl Alone {
    fn new(response: TouchResponse, facing: Facing) -> Self {
        Self {
            touch: Touch::default(),
            selection: Selection {
                pose: Pose::Reaction(PET),
                facing,
                ..Default::default()
            },
            response,
            time: Duration::ZERO,
        }
    }
    fn frame(&mut self, hand: Hand, delta: Duration) -> Option<TouchSample> {
        self.time += delta;
        let stroked = Stroked {
            handle: PET,
            response: self.response,
            hand,
        };
        let times = [self.time, delta];
        let sample = (self.touch).stage(Some(stroked), &self.selection, false, CANVAS, times);
        self.touch.commit(self.time);
        sample.unwrap()
    }
}

/// A hand that rubs in changing arcs, as whole pixels.
fn rubbing(t: f64) -> Hand {
    let w = TAU * 1.3 * t;
    let [x, y] = [280.0 + 70.0 * w.sin(), 190.0 + 40.0 * (w * 0.7).cos()];
    Hand::At(Point::new(x as i32, y as i32))
}

/// `C2-R-F01`: a frame without time is no movement. It once divided by zero.
#[test]
fn a_frame_without_time_changes_nothing_and_loses_no_movement() {
    let run = |empty: bool| {
        let mut s = Alone::new(with_followers(), Facing::Left);
        let mut all = Vec::new();
        for k in 0..240 {
            let hand = rubbing(f64::from(k) / 60.0);
            if empty {
                // Also as the very first frame, and with the hand elsewhere.
                let before = all.last().copied().flatten();
                let same = s.frame(hand, Duration::ZERO);
                let again = s.frame(hand, Duration::ZERO);
                assert_eq!(same, before, "{k}");
                assert_eq!(again, before, "{k}");
            }
            all.push(s.frame(hand, ms(16)));
        }
        all
    };
    let (plain, with) = (run(false), run(true));
    assert_eq!(plain, with);
    let last = with.last().unwrap().unwrap();
    assert!(length(last.motion) > 0.1);
    let declared = with_followers().dynamics;
    assert!((declared.iter().zip(last.dynamics)).all(|(d, v)| d.is_some() == (v != [0; 2])));
    // A hand that is lost in such a frame is forgotten in it.
    let mut s = Alone::new(with_followers(), Facing::Left);
    s.frame(ON, ms(16));
    s.frame(ON, ms(16));
    s.frame(Hand::Gone, Duration::ZERO);
    assert_eq!(s.touch.remembers(), [true, false]);
    // The same through the replay, which may ask for its first frame at zero.
    let table = table(Some(Sustain {
        response: Some(with_followers()),
        ..CROWN
    }));
    let mut caps = Capabilities {
        transitions: true,
        ..Capabilities::IDLE
    };
    table.declare(&mut caps);
    let resolve = |trigger, ctx, seed, cooling: &dyn Fn(ReactionRuleId) -> bool| {
        Ok(table.resolve(trigger, ctx, seed, cooling))
    };
    let mut replay = PettingReplay::new(caps, Selection::default(), 360, ms(250)).unwrap();
    let mut seen = 0;
    for k in 0..400_u64 {
        let time = ms(k * 16);
        let x = 180.0 + 60.0 * (time.as_secs_f64() * TAU).sin();
        let hand = Some([x.round() as i32, 58]);
        replay.hand(hand, time, &resolve).unwrap();
        let touch = replay.frame(time).unwrap().touch;
        // The second one is a repeated picture and carries none.
        assert!(replay.frame(time).unwrap().touch.is_none());
        seen += touch.map_or(0, |t| u32::from(length(t.dynamics[2]) > 0.05));
    }
    assert!(seen > 200, "{seen}");
}

/// A place that began at zero jumped by 0.8 when the hand came back.
#[test]
fn an_answer_begins_only_with_the_hand_on_her() {
    let mut s = Alone::new(with_followers(), Facing::Left);
    for _ in 0..20 {
        assert_eq!(s.frame(Hand::Away, ms(16)), None);
        assert_eq!(s.touch.remembers(), [false; 2]);
    }
    let shown = |s: Option<TouchSample>, v: fn(&TouchSample) -> [i32; 2]| {
        s.map_or([0.0; 2], |s| {
            v(&s).map(|v| f64::from(v) / 1e6 * f64::from(s.strength) / 1e6)
        })
    };
    let far = Hand::At(Point::new(440, 150));
    let inputs: [fn(&TouchSample) -> [i32; 2]; 3] = [
        |s| s.place,
        // A place follower is where the hand is, a movement at rest.
        |s| s.dynamics[8],
        |s| s.dynamics[0],
    ];
    let (mut last, mut most) = ([[0.0; 2]; 3], [0.0_f64; 3]);
    for _ in 0..60 {
        let now = s.frame(far, ms(16));
        for (k, input) in inputs.into_iter().enumerate() {
            let v = shown(now, input);
            most[k] = most[k].max((v[0] - last[k][0]).hypot(v[1] - last[k][1]));
            last[k] = v;
        }
    }
    assert!(last[0][0] < -0.8 && last[1][0] < -0.7, "{last:?}");
    assert!(most[0] < 0.07 && most[1] < 0.07, "{most:?}");
    assert_eq!(most[2], 0.0);
    // While the hand rests, no part swings to a place from anywhere else.
    let mut s = Alone::new(with_followers(), Facing::Left);
    let all: Vec<_> = (0..60).filter_map(|_| s.frame(far, ms(16))).collect();
    let place = length(all[0].place);
    for (k, first) in (all[0].dynamics.iter().enumerate()).filter(|(k, _)| k / 8 == 1 && k % 8 < 7)
    {
        let first = length(*first);
        assert!((0.75..place).contains(&first), "{k}: {first}");
        assert!((all.iter()).all(|s| (length(s.dynamics[k]) - first).abs() < 1e-5));
    }
}

/// A frame hands its followers a line from the last value to this one, so a slow
/// frame rate does not make a part jump ahead.
#[test]
fn a_long_frame_is_a_movement_and_no_jump() {
    let mut s = Alone::new(with_followers(), Facing::Left);
    let at = |x| Hand::At(Point::new(x, 158));
    s.frame(at(260), ms(16));
    let from = s.frame(at(260), ms(1000)).unwrap();
    let to = s.frame(at(300), ms(1000)).unwrap();
    let moved = f64::from(to.place[0] - from.place[0]) / 1e6;
    // The stiffest one, critically damped, trails by 1 / (6 pi) s.
    let behind = f64::from(to.place[0] - to.dynamics[13][0]) / 1e6;
    let expected = moved / (6.0 * std::f64::consts::PI);
    assert!(moved.abs() > 0.3 && (behind / expected - 1.0).abs() < 0.05);
}

/// `A10` for every follower: mean and peak over whole strokes.
#[test]
fn followers_do_not_depend_on_the_pointer_or_the_frame_rate() {
    // Ten seconds hold whole turns of both arcs of the hand.
    let measure = |facing, fps: u32, hz: f64| {
        let mut s = Alone::new(with_followers(), facing);
        let mut sizes = [[0.0_f64; 2]; TOUCH_DYNAMICS];
        let (first, end) = (4 * fps, 14 * fps);
        for k in 1..=end {
            let t = f64::from(k) / f64::from(fps);
            let hand = rubbing((t * hz + 1e-9).floor() / hz);
            let delta = Duration::from_secs_f64(1.0 / f64::from(fps));
            let Some(sample) = s.frame(hand, delta).filter(|_| k > first) else {
                continue;
            };
            for (size, v) in sizes.iter_mut().zip(sample.dynamics) {
                size[0] += length(v) / f64::from(end - first);
                size[1] = size[1].max(length(v));
            }
        }
        sizes
    };
    let mut worst = [0.0_f64; 2];
    for facing in [Facing::Left, Facing::Right] {
        let ideal = measure(facing, 960, 1000.0);
        for fps in [24, 60, 144, 240] {
            for hz in [60.0, 125.0, 1000.0] {
                let seen = measure(facing, fps, hz);
                for k in (0..TOUCH_DYNAMICS).filter(|k| k % 8 < EXTREMES.len()) {
                    assert!(ideal[k][1] > 0.05, "{k}: {:?}", ideal[k]);
                    for i in 0..2 {
                        worst[i] = worst[i].max((seen[k][i] / ideal[k][i] - 1.0).abs());
                    }
                }
            }
        }
    }
    println!("TOUCH worst error of mean and peak follower: {worst:.4?}");
    assert!(worst[0] <= 0.03 && worst[1] <= 0.05, "{worst:?}");
}

/// What the owner missed: ears, hair and tail no longer share one time.
#[test]
fn every_part_has_its_own_time_and_equal_settings_move_as_one() {
    let part = |millihertz, damping, lag_ms| {
        Some(TouchDynamics {
            input: TouchInput::Motion,
            millihertz,
            damping,
            lag_ms,
        })
    };
    let mut response = with_followers();
    response.dynamics = [None; TOUCH_DYNAMICS];
    let parts = [
        part(4000, 800, 0),
        part(2200, 550, 30),
        part(2200, 550, 80),
        part(2200, 550, 130),
        part(4000, 800, 0),
    ];
    response.dynamics[..5].copy_from_slice(&parts);
    let mut s = Alone::new(response, Facing::Left);
    let across = |t: f64| {
        let x = 280.0 + 70.0 * (TAU * 0.9 * t).sin();
        Hand::At(Point::new(x.round() as i32, 158))
    };
    let mut all = Vec::new();
    for k in 0..4000 {
        let sample = s.frame(across(f64::from(k) / 500.0), ms(2)).unwrap();
        assert_eq!(sample.dynamics[0], sample.dynamics[4]);
        assert!(sample.dynamics[5..].iter().all(|v| *v == [0; 2]));
        all.push(sample);
    }
    // Milliseconds behind the direct answer, by the best match.
    let behind = [0, 1, 2, 3].map(|i| {
        let score = |shift: usize| -> f64 {
            (2000..4000)
                .map(|k| {
                    f64::from(all[k].dynamics[i][0]) * f64::from(all[k - shift].motion[0]) / 1e12
                })
                .sum()
        };
        2 * (0..250)
            .max_by(|&a, &b| score(a).total_cmp(&score(b)))
            .unwrap()
    });
    println!("TOUCH ms behind the direct answer: {behind:?}");
    assert!(behind[0] > 20 && behind.windows(2).all(|w| w[1] >= w[0] + 25));
    // The hand rests: the direct answer is over first, and the parts swing on.
    let rests = across(8.0);
    let mut swings = [0; 4];
    for k in 0..1500 {
        let sample = s.frame(rests, ms(2)).unwrap();
        for (end, v) in swings.iter_mut().zip(sample.dynamics) {
            if length(v) > 0.02 {
                *end = 2 * k;
            }
        }
        if k == 200 {
            assert!(length(sample.motion) < 0.001);
        }
    }
    let hair = &swings[1..];
    assert!(
        hair.iter().all(|end| *end > swings[0] + 100 && *end < 2000),
        "{swings:?}"
    );
}

/// Followers end with the answer: within its fade, and no faster than they move
/// while she is stroked. A cut, or a loss that erases, leaves none of them.
#[test]
fn followers_leave_with_the_answer() {
    let erased = |ending: &str| {
        let mut s = Stage::new(CROWN, 60);
        s.sim = Sim::new(
            Some(Sustain {
                response: Some(with_followers()),
                ..CROWN
            }),
            60,
        );
        s.sim.pet(ActionOrigin::Stroke, false);
        for k in 0..120 {
            s.hand = rubbing(f64::from(k) / 60.0);
            s.frame();
        }
        assert!(s.last.unwrap().dynamics.iter().any(|v| length(*v) > 0.3));
        let intent = &mut s.sim.intent;
        match ending {
            "held" => drop(intent.acquire(crate::held::HeldHandle(0)).unwrap()),
            "reset" => intent.reset_standing("drag").unwrap(),
            "hidden" => intent.reset_touch(),
            _ => intent.close(false),
        }
        assert_eq!(intent.touch.remembers(), [false; 2], "{ending}");
        s.hand = Hand::Gone;
        assert!(s.frame().touch.is_none(), "{ending}");
    };
    for ending in ["held", "reset", "hidden", "closed"] {
        erased(ending);
    }
    for fps in [24, 60, 240] {
        for fade_out_ms in [50, 500, 3000] {
            let mut response = with_followers();
            response.fade_out_ms = fade_out_ms;
            let mut s = Alone::new(response, Facing::Left);
            let delta = Duration::from_secs_f64(1.0 / f64::from(fps));
            let mut before = [[0.0; 2]; TOUCH_DYNAMICS];
            // Fastest change per second while stroked, and while ending.
            let (mut most, mut gone) = ([0.0_f64; 2], 0.0);
            for k in 1..=(7 * fps) {
                let t = f64::from(k) / f64::from(fps);
                let hand = if t < 3.0 { rubbing(t) } else { Hand::Gone };
                let sample = s.frame(hand, delta);
                let now = sample.map_or([[0.0; 2]; TOUCH_DYNAMICS], |s| {
                    (s.dynamics).map(|v| v.map(|v| f64::from(v) * f64::from(s.strength) / 1e12))
                });
                for (a, b) in now.iter().zip(&before) {
                    let step = (a[0] - b[0]).hypot(a[1] - b[1]) * f64::from(fps);
                    let ends = usize::from(t >= 3.0);
                    most[ends] = most[ends].max(step);
                }
                before = now;
                if sample.is_some() {
                    gone = t - 3.0;
                }
            }
            assert_eq!(s.touch.remembers(), [false; 2]);
            let fade = f64::from(fade_out_ms) / 1e3;
            assert!(gone <= fade + 0.05, "{fps} {fade_out_ms}: {gone}");
            // Letting go adds at most the slope of its own smoothstep.
            assert!(most[1] <= most[0] + 1.5 / fade, "{fps} {fade}: {most:?}");
            if fade_out_ms >= 500 {
                assert!(most[1] <= most[0], "{fps} {fade}: {most:?}");
            }
        }
    }
}

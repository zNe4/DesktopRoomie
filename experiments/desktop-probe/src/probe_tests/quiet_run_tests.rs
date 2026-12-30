//! Two runs of a character with rules by place, with the same clock and the
//! same events in points on her, which differ only in the answers of
//! `region_at`: after Ready they write the same bytes.
use super::*;
use crate::diagnostics;
use crate::direct::{
    ChannelMask, OverlayHandle, OverlayTiming, PoseChannels, ReactionEffect, ReactionHandle,
    ReactionOrigin, ReactionPerformance, ReactionRule, ReactionTable, ReactionTrigger,
    RegionHandle, RegionSet, ResolvedOverlay, TouchRegion, MAX_OVERLAY_CHANNELS,
};
use std::cell::Cell;

#[path = "region_runtime_tests.rs"]
mod region_runtime_tests;

const REGIONS: u8 = 5;

/// One monitor at 200,200: some places on it are outside `BOUNDS`.
const SMALLER: ValidOriginBounds = ValidOriginBounds::new(150, 700, 150, 500);

fn rules() -> ReactionTable {
    let play = |handle, duration| {
        ReactionEffect::Performance(ReactionPerformance {
            handle: ReactionHandle(handle),
            duration: ms(duration),
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions::default(),
            sustain: None,
        })
    };
    let overlay = |channel: u8| {
        let mut overlays = [None; MAX_OVERLAY_CHANNELS];
        overlays[0] = Some(ResolvedOverlay {
            handle: OverlayHandle(channel.into()),
            channel,
            timing: OverlayTiming::Full { duration: ms(900) },
        });
        ReactionEffect::Overlays(overlays)
    };
    let by = |trigger, origin, region: u8, cooldown, effect| ReactionRule {
        trigger,
        posture: None,
        ground: None,
        origin: Some(origin),
        region: Some(RegionSet {
            named: 1 << region,
            elsewhere: false,
        }),
        weight: 1,
        cooldown: ms(cooldown),
        effect,
    };
    let rule = |region, cooldown, effect| {
        let (trigger, origin) = (ReactionTrigger::Poke, ReactionOrigin::Click);
        by(trigger, origin, region, cooldown, effect)
    };
    let pet = |region, cooldown, effect| {
        let (trigger, origin) = (ReactionTrigger::Pet, ReactionOrigin::Stroke);
        by(trigger, origin, region, cooldown, effect)
    };
    let lasting = |handle| {
        ReactionEffect::Performance(ReactionPerformance {
            handle: ReactionHandle(handle),
            duration: ms(11_500),
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions::default(),
            sustain: Some(crate::contact::tests::CROWN),
        })
    };
    let rules = vec![
        rule(0, 0, play(1, 30_000)),
        rule(1, 0, play(2, 120)),
        rule(2, 0, overlay(0)),
        // Its second request is refused.
        rule(3, 60_000, play(3, 400)),
        // Needs a channel that she never has free.
        rule(4, 0, overlay(1)),
        // The same five for strokes: petting that lasts, one that does not, an
        // overlay, one that cools down, and one that is always busy.
        pet(0, 0, lasting(4)),
        pet(1, 0, play(5, 150)),
        pet(2, 0, overlay(0)),
        pet(3, 60_000, lasting(6)),
        pet(4, 0, overlay(1)),
    ];
    ReactionTable::new(rules, None, false, REGIONS).unwrap()
}

/// What the presenter may say. The last two choose no performance.
const ANSWERS: [TouchRegion; 7] = [
    TouchRegion::Region(RegionHandle(0)),
    TouchRegion::Region(RegionHandle(1)),
    TouchRegion::Region(RegionHandle(2)),
    TouchRegion::Region(RegionHandle(3)),
    TouchRegion::Region(RegionHandle(4)),
    TouchRegion::Elsewhere,
    TouchRegion::Unavailable,
];

struct Place {
    table: ReactionTable,
    answer: TouchRegion,
    /// Instead of `answer`: left, top, right and bottom of each region.
    boxes: Vec<[i32; 4]>,
    asked: Cell<u32>,
    pixel: Cell<[i32; 2]>,
}
impl direct::Presenter for Place {
    fn prepare(
        &mut self,
        _: direct::NativeTarget<'_>,
        _: direct::Capture,
    ) -> Result<(), HostError> {
        unreachable!()
    }
    fn poll_alpha(&mut self) -> Result<Option<direct::AlphaSample>, HostError> {
        unreachable!()
    }
    fn present(&mut self, _: Option<direct::RenderStep>) -> Result<direct::Present, HostError> {
        unreachable!()
    }
    fn shutdown(&mut self) -> Result<(), HostError> {
        Ok(())
    }
    fn resolve_reaction(
        &self,
        trigger: ReactionTrigger,
        ctx: direct::ReactionContext,
        seed: u64,
        active: &dyn Fn(direct::ReactionRuleId) -> bool,
    ) -> Result<direct::ReactionResolution, HostError> {
        Ok(self.table.resolve(trigger, ctx, seed, active))
    }
    fn region_at(&self, [x, y]: [i32; 2]) -> TouchRegion {
        self.asked.set(self.asked.get() + 1);
        self.pixel.set([x, y]);
        if !self.boxes.is_empty() {
            let inside = |b: &[i32; 4]| (b[0]..b[2]).contains(&x) && (b[1]..b[3]).contains(&y);
            return (self.boxes.iter().position(inside)).map_or(TouchRegion::Elsewhere, |index| {
                TouchRegion::Region(RegionHandle(index as u8))
            });
        }
        self.answer
    }
}

struct Run {
    rig: Rig,
    place: Place,
    walked: u32,
    /// A stroke waited for a step of hers.
    waited: bool,
    /// Her steps are confirmed one turn later.
    late: bool,
    /// She was not where the others are.
    apart: bool,
}

impl Run {
    fn new(answer: TouchRegion) -> Self {
        let table = rules();
        let mut caps = Capabilities {
            overlay_channels: 2,
            pose_channels: PoseChannels {
                idle: ChannelMask(1),
                ..PoseChannels::NONE
            },
            ..caps(FLYING)
        };
        table.declare(&mut caps);
        caps.validate().unwrap();
        direct::quiet_if_by_place(Some(&caps));
        let mut rig = Rig::with(false, caps.clone());
        rig.r.intent = Some(
            intentional::Intentional::new(Some(60.0), PERIOD, caps, 0).with_transitions(ms(250)),
        );
        rig.r.pet_stroke = Some(pet_gesture::PetStroke::new(380));
        Self {
            rig,
            place: Place {
                table,
                answer,
                boxes: Vec::new(),
                asked: Cell::default(),
                pixel: Cell::default(),
            },
            walked: 0,
            waited: false,
            late: false,
            apart: false,
        }
    }

    /// One turn of the owner loop, 32 ms long.
    fn turn(&mut self) {
        let rig = &mut self.rig;
        rig.time += 32;
        let now = rig.now();
        crate::clock::set(Some(now));
        rig.r.expire_click();
        if self.late && !rig.w.in_flight_moves.is_empty() {
            rig.confirm(rig.time);
        }
        rig.r.carry.reopen = false;
        if std::mem::take(&mut rig.r.carry.repair) {
            let size = rig.r.committed_size().unwrap();
            let at = rig.w.confirmed_origin();
            let actual = geometry::Rect::new(at.x, at.y, size.width, size.height);
            (rig.r)
                .placement_with(&mut rig.w, actual, &BOUNDS, send)
                .unwrap();
        }
        let presenter = &self.place as &dyn direct::Presenter;
        rig.r.service_contact(now).unwrap();
        (rig.r)
            .service_pending_pet(&rig.w, BOUNDS, false, now, Some(presenter))
            .unwrap();
        let (accepted, _) = (rig.r)
            .routine_turn(&rig.w, BOUNDS, 0, false, now, Some(presenter))
            .unwrap();
        self.walked += u32::from(accepted);
        if rig.r.flight_due().is_some_and(|due| now >= due) {
            rig.r.flight_step(&mut rig.w, now, send).unwrap();
        } else if rig.r.return_due().is_some() {
            rig.r.return_step(&mut rig.w, now, send).unwrap();
        } else if rig.r.flight.is_none() {
            rig.r
                .service_directed_step_with(&mut rig.w, || now, send)
                .unwrap();
            rig.r.intent.as_mut().unwrap().settle_arrival().unwrap();
        }
        if !self.late && !rig.w.in_flight_moves.is_empty() {
            rig.confirm(rig.time);
        }
        self.frame(now);
    }

    fn frame(&mut self, now: Instant) {
        let r = &mut self.rig.r;
        let (time, delta) = (ms(self.rig.time), ms(32));
        let direct = r.direct.as_mut().unwrap();
        let Some(mut step) = direct.step(time, delta, delta).unwrap() else {
            return;
        };
        let intent = r.intent.as_mut().unwrap();
        let selection = intent.sample(time, delta).unwrap();
        step.pose = step.pose.with_selection(selection);
        direct.tell(intent.telling(&selection));
        let returned = direct::Present::Returned(Some(direct::Submission {
            pose: step.pose,
            alpha_submitted_at: step.sample.then_some(now),
        }));
        (direct.finish_present(returned, Some((step, time)), now, now)).unwrap();
        intent.returned(selection, time, now).unwrap();
        if step.sample {
            let size = r.committed_size().unwrap();
            let [w, h] = [size.width / 2, size.height / 2];
            // Every performance has an outline of its own.
            let short = match selection.pose {
                Pose::Reaction(handle) => handle.0 as usize,
                _ => 0,
            };
            let mut bytes = vec![255; (w * h) as usize];
            bytes[..short * w as usize].fill(0);
            let full = direct::AlphaSample {
                capture: step.pose,
                extent: [w, h],
                stride: w as usize,
                bytes,
            };
            let direct = r.direct.as_mut().unwrap();
            direct.note_poll(Some(full), now).unwrap();
            direct.apply_sample(|| now, |_| Ok(())).unwrap();
        }
        r.retarget_grip();
        self.rig.flush();
    }

    fn turns(&mut self, count: u32) {
        for _ in 0..count {
            self.turn();
        }
    }

    fn press(&mut self, button: u8) {
        self.press_at((80, 80), button);
    }

    fn press_at(&mut self, at: (i32, i32), button: u8) {
        let rig = &mut self.rig;
        rig.time += 1;
        rig.pointer = rig.w.confirmed_origin() + at;
        let (event, now) = (rig.event(button), rig.now());
        crate::clock::set(Some(now));
        rig.r.offer_event(&Event::ButtonPress(event), 1);
        assert!(
            rig.r.accepts_input(),
            "at {}: {:?} correction={:?} returning={} flight={} fence={}/{:?} menu={}",
            rig.time,
            rig.r.body,
            rig.r.correction,
            rig.r.placement_closes_input(),
            rig.r.flight.is_some(),
            rig.r.input_fence.blocked,
            rig.r.input_fence.enabled_after,
            rig.r.menu.is_some()
        );
        (rig.r)
            .body_press_with(
                &mut rig.w,
                &event,
                1,
                false,
                || now,
                |_, w| Ok(w.confirmed_origin()),
                |_, _| Ok((x11rb::protocol::xproto::GrabStatus::SUCCESS, 1)),
                Some(&self.place),
            )
            .unwrap();
        if rig.r.wants_throw() {
            (rig.r).begin_throw(event.time, rig.pointer, rig.now_layout());
        }
    }

    /// Left press and release on her, `hold` ms apart.
    fn tap(&mut self, hold: u64) -> Option<intentional::AdmitOutcome> {
        self.tap_at((80, 80), hold)
    }

    fn tap_at(&mut self, at: (i32, i32), hold: u64) -> Option<intentional::AdmitOutcome> {
        self.press_at(at, 1);
        let rig = &mut self.rig;
        rig.time += hold;
        let (event, now) = (rig.event(1), rig.now());
        crate::clock::set(Some(now));
        rig.r.offer_event(&Event::ButtonRelease(event), 1);
        rig.r.finish_throw(&event);
        let action =
            (rig.r.interaction).handle_left_release_on_body(rig.pointer, true, event.time, &BOUNDS);
        let HostAction::ReleaseGrabAndToggleColor { .. } = action else {
            panic!("a click")
        };
        rig.r.pointer.release_with(|| Ok(())).unwrap();
        rig.r.safety.clear();
        (rig.r)
            .release_click(&rig.w, BOUNDS, false, event.time, Some(&self.place))
            .unwrap()
    }

    /// The hand strokes her for `time` ms, `period` seconds back and forth, in
    /// points on her, with a turn of the owner loop every 32 ms.
    fn stroke(&mut self, period: f64, time: u64) {
        let start = self.rig.time;
        self.late = true;
        while self.rig.time < start + time {
            for k in 0..4 {
                let rig = &mut self.rig;
                let at = (rig.time - start + 8 * k) as f64 / 1000.0;
                let x = 80.0 - 18.0 * (at / period * std::f64::consts::TAU).cos();
                rig.pointer = rig.w.confirmed_origin() + (x.round() as i32, 80);
                let mut event = rig.motion_event();
                event.time += 8 * k as u32;
                let now = rig.now() + ms(8 * k);
                crate::clock::set(Some(now));
                rig.r.offer_event(&Event::MotionNotify(event), 1);
                (rig.r)
                    .stroke_motion(&rig.w, BOUNDS, false, &event, 1, now, Some(&self.place))
                    .unwrap();
                self.waited |= rig.r.pending_pet.is_some();
            }
            self.turn();
        }
        self.late = false;
        self.turn();
    }

    /// The hand leaves her.
    fn away(&mut self) {
        let rig = &mut self.rig;
        let e = rig.motion_event();
        let event = x11rb::protocol::xproto::LeaveNotifyEvent {
            response_type: 8,
            root: 1,
            event: e.event,
            time: e.time,
            same_screen_focus: 2,
            ..Default::default()
        };
        (rig.r).stroke_crossing(&event, 1, false, rig.now());
    }

    fn hold(&self) -> Option<intentional::Hold> {
        self.rig.intent().sustained().map(|(_, hold)| hold)
    }

    /// Drag her by `steps` and let go. The hand moves `step` every 2 ms.
    fn drag(&mut self, step: (i32, i32), steps: u32) {
        self.press(1);
        let start = self.rig.pointer;
        self.rig.motion(start + (12, 0));
        for _ in 0..4 {
            let now = self.rig.now();
            crate::clock::set(Some(now));
            self.rig.time += 32;
            let now = self.rig.now();
            self.frame(now);
        }
        for _ in 0..steps {
            let to = self.rig.pointer + step;
            self.rig.motion(to);
        }
        self.rig.release();
        let (target, time) = (self.rig.w.requested_origin(), self.rig.time);
        if !self.rig.w.in_flight_moves.is_empty() {
            self.rig.notify(target, time);
        }
    }

    /// Her place is read back. `at`: the window manager answers something else.
    fn placed(&mut self, at: Point) {
        let size = self.rig.r.committed_size().unwrap();
        let actual = geometry::Rect::new(at.x, at.y, size.width, size.height);
        (self.rig.r)
            .placement_with(&mut self.rig.w, actual, &SMALLER, send)
            .unwrap();
    }

    fn menu(&mut self, outcome: MenuOutcome) {
        self.rig.r.menu_generation += 1;
        let popup = MenuPopup::test_popup(self.rig.time as u32, self.rig.r.menu_generation);
        let anchor = self.rig.pointer;
        (self.rig.r)
            .acquire_menu_with(popup, anchor, || {
                Ok((x11rb::protocol::xproto::GrabStatus::SUCCESS, 2))
            })
            .unwrap();
        (self.rig.r)
            .complete_menu_with(
                &mut self.rig.w,
                outcome,
                |pointer| pointer.release_with(|| Ok(())).map(|_| ()),
                |_| Ok(()),
                |_, _| Ok(()),
            )
            .unwrap();
    }

    fn display(&mut self) {
        let settled = |r: &mut ProbeRuntime, w: &mut ManagedProbeWindow| -> Result<(), HostError> {
            r.fence_visibility_input_with(w, || Ok(8), |_, _| Ok(()), |_| Ok(()))
        };
        (self.rig.r)
            .interrupt_display(&mut self.rig.w, settled)
            .unwrap();
        // Back on: a new coverage and her input, as after any wake.
        let now = self.rig.now();
        direct::install_test_coverage(&mut self.rig.r, self.rig.w.window, now, false);
        let r = &mut self.rig.r;
        r.input_fence.blocked = false;
        r.input_fence.enabled_after = Some(0);
        r.body = BodyAvailability::Ready;
        r.display = Default::default();
    }
}

/// `index`: which answer this run gets. What follows from it later is scripted
/// to differ as well: a throw flies in one run and not in another, and one
/// place is corrected.
fn run(index: usize) -> (u32, bool) {
    let mut s = Run::new(ANSWERS[index]);
    s.turns(3);
    loud!(Out, "[DIRECT] Startup Ready published");
    diagnostics::ready();
    let mut flew = false;

    // Taps: the first may answer, the second is Busy, cooling or interrupts.
    let first = s.tap(100);
    s.turns(6);
    s.tap(100);
    s.turns(40);
    s.tap(100);
    s.turns(2);
    // Not a tap, and one that is given up.
    s.tap(500);
    s.press(1);
    s.rig.cancel();
    s.turns(20);
    s.tap(80);
    // Long enough for a routine walk. Her place differs from here on.
    s.turns(2800);
    s.apart = s.rig.w.confirmed_origin() != START;
    let walked = s.walked;

    s.drag((3, 0), 20);
    s.turns(30);
    // The server knows no layout for this one, so it is an ordinary placement.
    s.rig.layout = index.is_multiple_of(2).then(whole).flatten();
    s.drag((4, -4), 40);
    for _ in 0..200 {
        flew |= s.rig.r.flight.is_some();
        s.turn();
    }
    s.menu(MenuOutcome::Dismiss);
    s.turns(2);

    // The window manager puts her elsewhere, and a layout corrects her.
    if index % 3 == 1 {
        s.rig.w.requested_origin = Point::new(300, 300);
        s.rig.w.in_flight_moves.push_back(Point::new(300, 300));
        s.rig.r.final_target = Some(Point::new(300, 300));
        s.rig.notify(Point::new(290, 280), s.rig.time);
        s.rig.cancel();
        s.placed(Point::new(20, 20));
        s.menu(MenuOutcome::SetLayer(Layer::Above));
        let (target, deadline) = s.rig.r.correction.unwrap();
        s.rig.confirm(s.rig.time);
        assert!((s.rig.r)
            .check_correction(deadline, target, &SMALLER)
            .unwrap());
    } else {
        s.placed(Point::new(400, 400));
        s.menu(MenuOutcome::SetLayer(Layer::Above));
    }
    s.turns(10);
    s.tap(100);
    s.turns(5);
    // A refused frame and the summary, before the display starts it anew.
    let now = s.rig.now();
    let body = s.rig.r.direct.as_mut().unwrap();
    body.refusal(true, s.rig.base, false).unwrap();
    body.log_summary(now - s.rig.base);
    s.display();
    s.turns(20);

    // The end of the run.
    let place = s.rig.w.confirmed_origin();
    let broken = direct::call("present", || {
        Err::<(), _>(format!("performance {index} at {place}").into())
    });
    let panicking = direct::call("reaction", || -> Result<(), HostError> {
        panic!("rule {index}")
    });
    for result in [broken, panicking, Err(format!("loose {index}").into())] {
        crate::finish_probe_with(result, || Ok(())).unwrap_err();
    }
    diagnostics::panicked(std::panic::Location::caller());
    crate::clock::set(None);
    // It asked, and it told her performances apart.
    assert!(s.place.asked.get() >= 4, "{}", s.place.asked.get());
    use intentional::AdmitOutcome::{Accepted, Expressed};
    let answered = matches!(first, Some(Accepted(_) | Expressed(_)));
    assert_eq!(answered, index < 4, "{first:?}");
    (walked, flew)
}

/// The same for a hand that strokes her. What it starts lasts, ends by itself,
/// is an overlay, is refused or is nothing.
fn petted(index: usize) -> (u32, bool) {
    use intentional::Hold::{Leaving, Looping};
    let mut s = Run::new(ANSWERS[index]);
    s.turns(3);
    loud!(Out, "[DIRECT] Startup Ready published");
    diagnostics::ready();
    // Two of the answers start a petting that lasts.
    let lasting = index == 0 || index == 3;
    let lasts = |s: &Run, hold| assert_eq!(s.hold(), lasting.then_some(hold));

    // One stroke is recognized. The hand goes on, rests, leaves and is back
    // during the exit, where there is one.
    s.stroke(0.6, 1500);
    lasts(&s, Looping);
    let asked = s.place.asked.get();
    assert!(asked >= 1);
    s.stroke(1.5, 3000);
    s.away();
    s.turns(40);
    lasts(&s, Leaving);
    s.stroke(0.6, 800);
    lasts(&s, Looping);
    assert!(!lasting || s.place.asked.get() == asked);
    // A click on it, a menu, and strokes that are only slow.
    s.tap(100);
    s.turns(300);
    s.menu(MenuOutcome::Dismiss);
    s.turns(100);
    s.stroke(2.4, 6000);
    s.away();
    s.turns(400);
    // An unfinished one, given up by a press.
    s.stroke(0.6, 200);
    s.press(1);
    s.rig.cancel();
    s.turns(20);
    s.tap(80);
    // In some runs she walks now, and a stroke waits for her step. After it she
    // is at another place there.
    s.turns(400);
    for k in 0..3 {
        if (index + k).is_multiple_of(2) {
            let host = s.rig.r.settled_semantic_admission(&s.rig.w, BOUNDS, false);
            let to = START + (120 - 60 * k as i32, 0);
            let intent = s.rig.r.intent.as_mut().unwrap();
            let walk = intentional::Command::Walk(to);
            let origin = intentional::ActionOrigin::Routine;
            let mut none = crate::intentional::no_reactions;
            if let Ok(intentional::AdmitOutcome::Accepted(id)) =
                intent.admit(walk, origin, host, &mut none)
            {
                (s.rig.r.brain.routine.as_mut().unwrap()).accepted(id, walk);
                s.walked += 1;
            }
        }
        s.turns(3);
        s.stroke(0.6, 1500);
        s.away();
        s.turns(500);
    }
    let walked = s.walked;
    s.apart = s.rig.w.confirmed_origin() != START;
    // Picked up out of a petting.
    s.stroke(0.6, 1500);
    s.drag((3, 0), 20);
    assert_eq!(s.hold(), None);
    let stroke = s.rig.r.pet_stroke.as_ref().unwrap();
    assert!(stroke.points() == 0 && s.rig.r.pending_pet.is_none());
    s.turns(400);
    s.stroke(0.6, 1500);
    s.display();
    assert!(s.rig.r.contact.is_none() && s.rig.r.pending_pet.is_none());
    s.turns(60);
    s.stroke(0.6, 1500);
    let broken = direct::call("reaction", || {
        Err::<(), _>(format!("stroke {index} after {}", s.waited).into())
    });
    crate::finish_probe_with(broken, || Ok(())).unwrap_err();
    crate::clock::set(None);
    (walked, s.waited)
}

/// What each run wrote after Ready, and what it would write with each line in
/// which `leak` occurs put back.
fn compared(runs: &[Lines], leak: Option<&str>) -> Vec<String> {
    runs.iter()
        .map(|lines| {
            let ready = |(full, _): &(String, _)| full.ends_with("Startup Ready published");
            let ready = lines.iter().position(ready).unwrap();
            (lines[ready + 1..].iter())
                .filter_map(|(full, written)| match leak {
                    Some(leak) if full.contains(leak) => Some(full.as_str()),
                    _ => written.as_deref(),
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

#[test]
fn runs_that_differ_only_in_the_place_write_the_same_bytes() {
    let (facts, runs) = every_answer(run);
    // The runs really were different.
    let flew = |wanted| facts.iter().any(|&(_, flew)| flew == wanted);
    assert!(flew(true) && flew(false));
    let logs = equal(&runs, &facts);
    for word in [
        "[INPUT] Left gesture captured",
        "[Held] generation=2 held=",
        "[MENU] Dismissed",
        "[DIRECT] Display fenced hidden=",
        "[DIRECT] Refusal crossed=false prior=",
        "[ERROR] presenter-present",
        "[ERROR] presenter-panic",
        "[ERROR] other",
    ] {
        assert!(logs[0].contains(word), "{word}");
    }

    // Each line that the closed list leaves out or shortens, put back once.
    noticed(
        &runs,
        &[
            "[INTENT] id=",
            "[INTENT] source=click",
            "[INTENT] coverage",
            "[INTENT] source=routine",
            "[Flight]",
            "[Held] ",
            "[DIRECT] active_elapsed",
            "[WARN] WM adjusted",
            "[PLACEMENT] Changed bounds",
            "rejected: body placement is not ready",
            "[ERROR] Direct presenter present",
            "[ERROR] Direct presenter reaction panicked",
            "[ERROR] loose",
        ],
    );
}

#[test]
fn runs_that_differ_only_in_the_stroked_place_write_the_same_bytes() {
    let (facts, runs) = every_answer(petted);
    // She walked in some, and a stroke waited in one run and not in another.
    let waited = |wanted| facts.iter().any(|&(_, waited)| waited == wanted);
    assert!(waited(true) && waited(false), "{facts:?}");
    let logs = equal(&runs, &facts);
    for word in [
        "[INPUT] Left gesture captured",
        "[Held] generation=1 held=",
        "[MENU] Dismissed",
        "[DIRECT] Display fenced hidden=",
        "[ERROR] presenter-reaction-contract",
    ] {
        assert!(logs[0].contains(word), "{word}");
    }
    noticed(
        &runs,
        &[
            "[INTENT] source=stroke",
            "Accepted Pet",
            "Reaction handle=",
            "Overlay handle=",
            "Rejected ",
            "Cancelled(",
            "Completed",
            "[INTENT] coverage",
            "[INTENT] source=routine",
            "[ERROR] Direct presenter reaction",
        ],
    );
}

type Lines = Vec<(String, Option<String>)>;

/// A run for each answer, on its own thread with its own clock and lines.
fn every_answer(run: fn(usize) -> (u32, bool)) -> (Vec<(u32, bool)>, Vec<Lines>) {
    std::env::set_var("DESKTOPROOMIE_HELD_TRACE", "1");
    std::thread::scope(|scope| {
        let runs: Vec<_> = (0..ANSWERS.len())
            .map(|index| {
                scope.spawn(move || {
                    let mut facts = None;
                    let lines = diagnostics::both(|| facts = Some(run(index)));
                    (facts.unwrap(), lines)
                })
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).unzip()
    })
}

fn equal(runs: &[Lines], facts: &[(u32, bool)]) -> Vec<String> {
    let logs = compared(runs, None);
    println!("{}", logs[0]);
    for (index, log) in logs.iter().enumerate() {
        assert_eq!(log, &logs[0], "answer {index}: {:?}", facts[index]);
    }
    logs
}

fn noticed(runs: &[Lines], leaks: &[&str]) {
    for leak in leaks {
        let logs = compared(runs, Some(leak));
        assert!(
            logs.iter().any(|log| log != &logs[0]),
            "{leak} went unnoticed"
        );
    }
}

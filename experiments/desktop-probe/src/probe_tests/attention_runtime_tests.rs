//! When the runtime asks for the cursor, and what makes it forget the answer.
//! The X server is absent; the order of the native reads is pinned by
//! `admitted_direct_turn_preserves_startup_fencing_yield_and_owner_return`.
use super::*;
use crate::attention::CursorSample;
use crate::direct::{
    AttentionCapabilities, AttentionChannelConfig, AttentionPoses, Capabilities, PoseAttention,
    Present, Selection, Submission,
};

const EDGES: Size = Size {
    width: 380,
    height: 380,
};

fn attentive(attention: bool) -> Capabilities {
    let whole = PoseAttention {
        origin: [500_000; 2],
        eyes_scale: 1_000_000,
        head_scale: 0,
    };
    Capabilities {
        walk_edges_per_second: Some(0.5),
        posture: Some(direct::PostureDurations {
            sit_down: None,
            stand_up: None,
        }),
        pet: Some(PERIOD * 4),
        attention: attention.then_some(AttentionCapabilities {
            engage_radius_edges: 12.0,
            disengage_radius_edges: 16.0,
            response_radius_edges: 1.0,
            engage_delay_ms: 0,
            engage_fade_ms: 50,
            disengage_fade_ms: 1000,
            still_timeout_ms: 30_000,
            motion_threshold_edges: 0.005,
            fatigue: None,
            eyes: Some(AttentionChannelConfig {
                intensity: 1_000_000,
                smooth_ms: 20,
            }),
            head: None,
            poses: AttentionPoses {
                idle: Some(whole),
                sitting: None,
            },
        }),
        ..Capabilities::IDLE
    }
}

/// How a scheduled turn ends.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Returned,
    Refused,
    /// An event or a deadline came first, or the coverage is late.
    Skipped,
}

struct Turns {
    runtime: ProbeRuntime,
    window: ManagedProbeWindow,
    now: Instant,
    shown: u32,
    /// Of each query, in order.
    queries: u32,
    /// The cursor moves on its own with every query.
    x: i32,
    last: Selection,
}

impl Turns {
    fn new(attention: bool) -> Self {
        let now = Instant::now();
        let (mut runtime, window) = semantic(now);
        let caps = attentive(attention);
        caps.validate().unwrap();
        runtime.intent = Some(intentional::Intentional::new(Some(100.0), PERIOD, caps, 0));
        Self {
            runtime,
            window,
            now,
            shown: 0,
            queries: 0,
            x: 0,
            last: Selection::default(),
        }
    }

    /// The runtime's steps for one scheduled turn, in its own order.
    fn turn(&mut self, end: End) -> Selection {
        let (queries, x) = (&mut self.queries, &mut self.x);
        self.runtime
            .sense_cursor(|| {
                *queries += 1;
                *x += 40;
                Ok(CursorSample::Available(Point::new(*x, 0)))
            })
            .unwrap();
        if end == End::Skipped {
            return self.last;
        }
        let scene = self
            .runtime
            .attention_scene(self.window.confirmed_origin(), EDGES);
        let time = PERIOD * (self.shown + 1);
        let intent = self.runtime.intent.as_mut().unwrap();
        let s = intent.sample(time, PERIOD).unwrap();
        let s = intent.attend(s, time, PERIOD, &scene).unwrap();
        let outcome = if end == End::Refused {
            Present::Retry
        } else {
            intent.returned(s, time, self.now).unwrap();
            self.shown += 1;
            let pose = self.runtime.direct.as_ref().unwrap().initial_capture();
            Present::Returned(Some(Submission {
                pose,
                alpha_submitted_at: None,
            }))
        };
        crate::runtime_presentation::note_drawn(&mut self.runtime.cached_cursor, &outcome);
        self.last = s;
        s
    }

    fn engaged() -> Self {
        let mut t = Self::new(true);
        for _ in 0..40 {
            t.turn(End::Returned);
        }
        assert!(t.looks());
        assert_eq!(t.queries, 40, "one for each drawn frame");
        t
    }

    fn looks(&self) -> bool {
        self.last.attention.is_some()
    }

    /// Queries of `turns` further drawn frames.
    fn asked(&mut self, turns: u32) -> u32 {
        let before = self.queries;
        for _ in 0..turns {
            self.turn(End::Returned);
        }
        self.queries - before
    }
}

#[test]
fn a_character_without_attention_never_asks_for_the_cursor() {
    let mut t = Turns::new(false);
    for end in [End::Returned, End::Refused, End::Returned, End::Skipped] {
        for _ in 0..50 {
            assert!(t.turn(end).attention.is_none());
        }
    }
    assert_eq!(t.queries, 0);
    assert!(t.runtime.cached_cursor.is_none());
}

#[test]
fn a_sample_lasts_until_a_frame_has_been_returned() {
    use End::{Refused, Returned, Skipped};
    let mut t = Turns::engaged();
    for ends in [
        vec![Refused, Returned],
        vec![Skipped, Returned],
        vec![Skipped, Skipped, Refused, Skipped, Returned],
    ] {
        let before = t.queries;
        for end in &ends {
            t.turn(*end);
            assert_eq!(t.queries, before + 1, "{ends:?}");
            assert_eq!(t.runtime.cached_cursor.is_none(), *end == Returned);
        }
    }
    // The retry draws what the refused attempt would have drawn.
    let refused = t.turn(Refused);
    assert!(t.turn(Returned) == refused);
    // A redraw returns no submission and is no drawn frame.
    t.turn(Skipped);
    let redraw = Present::Returned(None);
    crate::runtime_presentation::note_drawn(&mut t.runtime.cached_cursor, &redraw);
    assert!(t.runtime.cached_cursor.is_some());
    // A frame that could not use the sample ends it all the same.
    admit(
        &mut t.runtime,
        &t.window,
        Command::Turn(direct::Facing::Right),
        ActionOrigin::Developer,
    );
    let before = t.queries;
    assert!(t.turn(Returned).attention.is_none());
    assert_eq!(t.queries, before);
    assert!(t.runtime.cached_cursor.is_none());
}

#[test]
fn a_failed_query_ends_the_turn_and_leaves_no_sample() {
    let mut t = Turns::engaged();
    assert!(t.runtime.sense_cursor(|| Err("lost".into())).is_err());
    assert!(t.runtime.cached_cursor.is_none());
}

#[test]
fn she_does_not_ask_while_a_pose_or_an_interaction_cannot_use_it() {
    let stdin = ActionOrigin::Developer;
    for (command, asked) in [
        (Command::Pet, false),
        (Command::Walk(Point::new(160, 100)), false),
        (Command::Sit, false),
        (Command::Turn(direct::Facing::Right), true),
    ] {
        let mut t = Turns::engaged();
        admit(&mut t.runtime, &t.window, command, stdin);
        // A cut: the first frame has nothing to look at.
        assert_eq!(t.asked(1), 0, "{command:?}");
        assert!(!t.looks());
        assert_eq!(t.asked(2) > 0, asked, "{command:?}");
    }

    // A press that may still be a click or a stroke changes nothing.
    let mut t = Turns::engaged();
    left_press(&mut t.runtime, &mut t.window, 100, t.now);
    assert_eq!(t.asked(3), 3);
    assert!(t.looks());

    // Once it is a drag, the look ends at once, also for a character that
    // cannot be held.
    let from = Point::new(115, 117);
    let interaction = &mut t.runtime.interaction;
    interaction.handle_motion(from + (30, 0), 110, &BOUNDS);
    assert!(interaction.is_dragging());
    assert_eq!(t.asked(1), 0);
    assert!(t.last.pin.is_none() && !t.looks());

    // A menu lets her look away without asking.
    let mut t = Turns::engaged();
    open_popup(&mut t.runtime, &mut t.window, t.now);
    let first = t.turn(End::Returned).attention.unwrap().eyes;
    let next = t.turn(End::Returned).attention.unwrap().eyes;
    assert!(next.ownership < first.ownership && next.x == first.x);
    assert_eq!(t.queries, 40);
    // Once it is closed she asks again.
    select_open_popup(&mut t.runtime, &mut t.window, MenuItem::Sit);
    assert_eq!(t.asked(3), 3);
    assert!(t.last.attention.unwrap().eyes.x != next.x);
}

#[test]
fn leaving_view_forgets_the_cursor_and_her_attention() {
    type Leave = fn(&mut ProbeRuntime, &mut ManagedProbeWindow, Instant);
    let cases: [(&str, Leave); 3] = [
        ("input fence, as for Hide", |runtime, window, _| {
            runtime
                .fence_visibility_input_with(window, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                .unwrap()
        }),
        ("display unavailable", |runtime, window, now| {
            direct::install_test_coverage(runtime, window.window, now, false);
            runtime
                .interrupt_display(window, |runtime, window| {
                    runtime.fence_visibility_input_with(window, || Ok(8), |_, _| Ok(()), |_| Ok(()))
                })
                .unwrap()
        }),
        ("display unavailable, fenced", |runtime, window, now| {
            direct::install_test_coverage(runtime, window.window, now, false);
            runtime.input_fence.blocked = true;
            runtime.input_fence.empty_confirmed = true;
            runtime
                .interrupt_display(window, |_, _| panic!("already fenced"))
                .unwrap()
        }),
    ];
    for (name, leave) in cases {
        let mut t = Turns::engaged();
        t.turn(End::Skipped);
        assert!(t.runtime.cached_cursor.is_some());
        leave(&mut t.runtime, &mut t.window, t.now);
        assert!(t.runtime.cached_cursor.is_none(), "{name}");
        // Back in view the first position is only a reference.
        let before = t.queries;
        assert!(t.turn(End::Returned).attention.is_none(), "{name}");
        assert_eq!(t.queries, before + 1, "{name}");
    }
}

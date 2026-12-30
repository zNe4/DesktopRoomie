//! A character without bones: a box whose left and right halves are regions.
//! It runs the direct host as a program of its own, for checks on a private
//! X server. Never run it on a display that is in use.
//!
//! boxes_by_place SETTINGS SPLIT: the halves meet at SPLIT, a canvas pixel.
use std::{
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use desktop_probe::{
    diagnostics::{Fault, Kept},
    direct::{
        self, AlphaSample, Capabilities, Capture, ChannelMask, Facing, IntentOptions, NativeTarget,
        PerformanceTransitions, Pose, Present, Presenter, ReactionContext, ReactionEffect,
        ReactionHandle, ReactionOrigin, ReactionPerformance, ReactionResolution, ReactionRule,
        ReactionRuleId, ReactionTable, ReactionTrigger, RegionHandle, RegionSet, RenderStep,
        Submission, Sustain, TouchRegion, View,
    },
    kept,
    presentation::{ClientExtent, Size},
    settings::Preferences,
};
use x11rb::{
    connection::Connection,
    protocol::xproto::{ConnectionExt, CreateGCAux, Gcontext, ImageFormat},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Error = Box<dyn std::error::Error>;

const EDGE: u16 = 380;
/// Left, top, right and bottom of the box, in canvas pixels.
const BODY: [u16; 4] = [90, 60, 290, 370];

struct Native {
    connection: RustConnection,
    window: u32,
    context: Gcontext,
}

struct Boxes {
    split: i32,
    table: ReactionTable,
    native: Option<Native>,
    sample: Option<Capture>,
    /// Regions belong to a picture of the front that was shown.
    front: bool,
}

fn rules() -> Result<ReactionTable, Error> {
    let rule = |trigger, origin, region: u8, milliseconds, sustain| ReactionRule {
        trigger,
        posture: None,
        ground: None,
        origin: Some(origin),
        region: Some(RegionSet {
            named: 1 << region,
            elsewhere: false,
        }),
        weight: 1,
        cooldown: Duration::ZERO,
        effect: ReactionEffect::Performance(ReactionPerformance {
            handle: ReactionHandle(region.into()),
            duration: Duration::from_millis(milliseconds),
            channels: ChannelMask::NONE,
            transitions: PerformanceTransitions::default(),
            sustain,
        }),
    };
    let by = Duration::from_millis;
    // Strokes on the left keep it going, and on the right play once.
    let sustain = Some(Sustain {
        loop_start: by(500),
        loop_end: by(2_500),
        exit: None,
        blend_ms: None,
        slow_strokes: true,
        away: by(700),
        still: by(1_500),
        max: None,
        response: None,
    });
    let (poke, click) = (ReactionTrigger::Poke, ReactionOrigin::Click);
    let (pet, stroke) = (ReactionTrigger::Pet, ReactionOrigin::Stroke);
    let rules = vec![
        rule(poke, click, 0, 4_000, None),
        rule(poke, click, 1, 300, None),
        rule(pet, stroke, 0, 2_500, sustain),
        rule(pet, stroke, 1, 600, None),
    ];
    ReactionTable::new(rules, None, false, 2)
}

impl Boxes {
    fn draw(&mut self, capture: Capture) -> Result<(), Error> {
        let native = self.native.as_ref().ok_or("nothing was prepared")?;
        let selection = capture.selection().ok_or("no selection")?;
        self.front = selection.view == View::Front;
        // Premultiplied, blue first. Each thing she does has a color.
        let color = match (selection.pose, selection.view) {
            (Pose::Reaction(ReactionHandle(0)), _) => [40, 40, 220, 255],
            (Pose::Reaction(_), _) => [40, 200, 40, 255],
            (_, View::Back) => [90, 90, 90, 255],
            _ if selection.facing == Facing::Left => [220, 160, 60, 255],
            _ => [220, 120, 100, 255],
        };
        let mut row = vec![[0u8; 4]; EDGE.into()];
        row[BODY[0].into()..BODY[2].into()].fill(color);
        let empty = vec![0u8; usize::from(EDGE) * 4];
        let row = row.concat();
        const BAND: u16 = 38;
        for top in (0..EDGE).step_by(BAND.into()) {
            let lines = (top..top + BAND).flat_map(|y| {
                let inside = (BODY[1]..BODY[3]).contains(&y);
                if inside { &row } else { &empty }.iter().copied()
            });
            native.connection.put_image(
                ImageFormat::Z_PIXMAP,
                native.window,
                native.context,
                EDGE,
                BAND,
                0,
                top as i16,
                0,
                32,
                &lines.collect::<Vec<_>>(),
            )?;
        }
        native.connection.sync()?;
        Ok(())
    }
}

impl Presenter for Boxes {
    fn capabilities(&self) -> Option<Capabilities> {
        let mut capabilities = Capabilities {
            walk_edges_per_second: Some(0.4),
            ..Capabilities::IDLE
        };
        self.table.declare(&mut capabilities);
        Some(capabilities)
    }

    fn prepare(&mut self, target: NativeTarget<'_>, capture: Capture) -> Result<(), Error> {
        let (connection, _) = RustConnection::connect(Some(target.display))?;
        let context = connection.generate_id()?;
        connection
            .create_gc(context, target.window, &CreateGCAux::new())?
            .check()?;
        self.native = Some(Native {
            connection,
            window: target.window,
            context,
        });
        self.sample = Some(capture);
        Ok(())
    }

    fn poll_alpha(&mut self) -> Result<Option<AlphaSample>, Error> {
        let half = usize::from(EDGE / 2);
        let [left, top, right, bottom] = BODY.map(|v| usize::from(v / 2));
        Ok(self.sample.take().map(|capture| {
            let mut bytes = vec![0; half * half];
            for row in bytes.chunks_mut(half).take(bottom).skip(top) {
                row[left..right].fill(255);
            }
            AlphaSample {
                capture,
                extent: [half as u32; 2],
                stride: half,
                bytes,
            }
        }))
    }

    fn present(&mut self, step: Option<RenderStep>) -> Result<Present, Error> {
        let Some(step) = step else {
            return Ok(Present::Returned(None));
        };
        self.draw(step.pose)?;
        if step.sample {
            self.sample = Some(step.pose);
        }
        Ok(Present::Returned(Some(Submission {
            pose: step.pose,
            alpha_submitted_at: step.sample.then(Instant::now),
        })))
    }

    fn shutdown(&mut self) -> Result<(), Error> {
        self.native = None;
        Ok(())
    }

    fn resolve_reaction(
        &self,
        trigger: ReactionTrigger,
        ctx: ReactionContext,
        seed: u64,
        is_on_cooldown: &dyn Fn(ReactionRuleId) -> bool,
    ) -> Result<ReactionResolution, Error> {
        Ok(self.table.resolve(trigger, ctx, seed, is_on_cooldown))
    }

    fn region_at(&self, [x, y]: [i32; 2]) -> TouchRegion {
        let [left, top, right, bottom] = BODY.map(i32::from);
        if !self.front {
            TouchRegion::Unavailable
        } else if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
            TouchRegion::Elsewhere
        } else {
            TouchRegion::Region(RegionHandle(u8::from(x >= self.split)))
        }
    }
}

fn main() -> ExitCode {
    let Err(error) = run() else {
        return ExitCode::SUCCESS;
    };
    // As every direct program: through the sink, so that a quiet run ends with
    // the class of its error and nothing else.
    let fault = Fault::of(&*error);
    kept!(Err, Kept::Class("[DIRECT]", fault), "[DIRECT] {error}");
    ExitCode::FAILURE
}

fn run() -> Result<(), Error> {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let [settings, split] = arguments.as_slice() else {
        return Err("Usage: boxes_by_place SETTINGS SPLIT".into());
    };
    let mut boxes = Boxes {
        split: split.parse()?,
        table: rules()?,
        native: None,
        sample: None,
        front: false,
    };
    direct::run_with_preferences(
        &std::env::var("DISPLAY")?,
        ClientExtent::new(Size::new(EDGE.into(), EDGE.into()))
            .map_err(|error| format!("{error:?}"))?,
        direct::Settings::default(),
        direct::MovementSettings::default(),
        IntentOptions {
            semantics: true,
            ..IntentOptions::default()
        },
        Some(Preferences::load(PathBuf::from(settings), true)),
        &mut boxes,
    )
}
